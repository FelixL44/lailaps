use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Error;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::mpsc;
use windows_sys::Win32::Foundation::{ERROR_NOTIFY_ENUM_DIR, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{
    ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME,
    FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};

use super::{FsChangeEvent, FsEventKind, CHANNEL_CAPACITY, CLOSE_POLL};

/// 64 KiB, the most that network shares accept.
const BUFFER_BYTES: usize = 64 * 1024;
/// Attributes are included because OneDrive only changes those when it downloads or evicts a file.
const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_ATTRIBUTES
    | FILE_NOTIFY_CHANGE_SIZE
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    | FILE_NOTIFY_CHANGE_CREATION;

struct RootWatch {
    root: PathBuf,
    dir: File,
    tx: mpsc::Sender<FsChangeEvent>,
    /// Set when any root fails: all threads end, so the channel closes and the caller notices.
    failed: Arc<AtomicBool>,
}

pub(super) fn subscribe(roots: &[PathBuf]) -> Result<mpsc::Receiver<FsChangeEvent>> {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let failed = Arc::new(AtomicBool::new(false));
    for root in roots {
        let dir = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(root)
            .with_context(|| format!("cannot watch {}", root.display()))?;
        let watch = RootWatch { root: root.clone(), dir, tx: tx.clone(), failed: failed.clone() };
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("fs-watcher".into()).spawn(move || run(watch, ready_tx))?;
        ready_rx
            .recv()
            .context("fs-watcher thread died")?
            .with_context(|| format!("cannot watch {}", root.display()))?;
    }
    Ok(rx)
}

// shortcut: a root that is itself renamed keeps reporting under its old path; compare
// GetFinalPathNameByHandleW with the root once users move watched folders.
fn run(watch: RootWatch, ready: std::sync::mpsc::Sender<std::io::Result<()>>) {
    #[cfg(test)]
    let _live = super::Live::new(&watch.root);
    let watch = watch; // Parameters drop after locals; the directory handle has to close before `_live`.
    // `u32` keeps the buffer aligned as ReadDirectoryChangesW requires.
    let mut buffer = vec![0u32; BUFFER_BYTES / 4];
    let mut ready = Some(ready);
    while !watch.is_closed() {
        let result = watch.read_changes(&mut buffer, || {
            if let Some(ready) = ready.take() {
                let _ = ready.send(Ok(()));
                // Sent once changes are being recorded, so that nothing falls between rescan and events.
                watch.send(watch.root.clone(), FsEventKind::RescanRequired);
            }
        });
        match result {
            Ok(None) => return,
            // Zero bytes: more changes than the OS buffer could hold.
            Ok(Some(0)) => watch.send(watch.root.clone(), FsEventKind::RescanRequired),
            Ok(Some(bytes)) => {
                for (name, kind) in parse(&buffer, bytes as usize) {
                    watch.send(watch.root.join(name), kind);
                }
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOTIFY_ENUM_DIR as i32) => {
                watch.send(watch.root.clone(), FsEventKind::RescanRequired);
            }
            Err(e) => {
                if let Some(ready) = ready.take() {
                    let _ = ready.send(Err(e));
                } else {
                    tracing::warn!("filesystem watcher for one root ended: {e}");
                    watch.send(watch.root.clone(), FsEventKind::RescanRequired);
                }
                watch.failed.store(true, Ordering::Relaxed);
                return;
            }
        }
    }
}

impl RootWatch {
    fn is_closed(&self) -> bool {
        self.tx.is_closed() || self.failed.load(Ordering::Relaxed)
    }

    fn send(&self, path: PathBuf, kind: FsEventKind) {
        // An error means the receiver is gone; `run` then sees `is_closed`.
        let _ = self.tx.blocking_send(FsChangeEvent { path, kind, os_cursor: None });
    }

    /// Waits for the next batch and returns its size in bytes, or `None` once the watcher is closed.
    /// `armed` runs as soon as the OS records changes. No I/O is pending any more on return.
    fn read_changes(&self, buffer: &mut [u32], armed: impl FnOnce()) -> std::io::Result<Option<u32>> {
        let handle = self.dir.as_raw_handle() as HANDLE;
        let mut bytes = 0u32;
        // SAFETY: OVERLAPPED is plain data and all-zero is its documented initial state. `buffer` and
        // `overlapped` stay in place until the request has completed or its cancellation was awaited. With
        // `hEvent` null the wait uses the handle itself, which only ever has this one request.
        unsafe {
            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            if ReadDirectoryChangesW(
                handle,
                buffer.as_mut_ptr().cast(),
                std::mem::size_of_val(buffer) as u32,
                1,
                FILTER,
                null_mut(),
                &mut overlapped,
                None,
            ) == 0
            {
                return Err(Error::last_os_error());
            }
            armed();
            while GetOverlappedResultEx(handle, &overlapped, &mut bytes, CLOSE_POLL.as_millis() as u32, 0) == 0 {
                let error = Error::last_os_error();
                if error.raw_os_error() != Some(WAIT_TIMEOUT as i32) {
                    return Err(error);
                }
                if self.is_closed() {
                    CancelIoEx(handle, &overlapped);
                    GetOverlappedResult(handle, &overlapped, &mut bytes, 1);
                    return Ok(None);
                }
            }
        }
        Ok(Some(bytes))
    }
}

/// Reads the chain of `FILE_NOTIFY_INFORMATION` records in the first `bytes` bytes of `buffer`.
fn parse(buffer: &[u32], bytes: usize) -> Vec<(PathBuf, FsEventKind)> {
    let mut changes = Vec::new();
    let mut offset = 0;
    while offset + std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName) <= bytes {
        // SAFETY: the OS wrote a DWORD-aligned chain of complete records into the first `bytes` bytes.
        let (next, action, name) = unsafe {
            let record = buffer.as_ptr().cast::<u8>().add(offset).cast::<FILE_NOTIFY_INFORMATION>();
            let name = std::ptr::addr_of!((*record).FileName).cast::<u16>();
            let name = std::slice::from_raw_parts(name, (*record).FileNameLength as usize / 2);
            ((*record).NextEntryOffset as usize, (*record).Action, OsString::from_wide(name))
        };
        let kind = match action {
            FILE_ACTION_ADDED => FsEventKind::Created,
            FILE_ACTION_REMOVED => FsEventKind::Removed,
            FILE_ACTION_RENAMED_OLD_NAME | FILE_ACTION_RENAMED_NEW_NAME => FsEventKind::Renamed,
            _ => FsEventKind::Modified,
        };
        changes.push((PathBuf::from(name), kind));
        if next == 0 {
            break;
        }
        offset += next;
    }
    changes
}
