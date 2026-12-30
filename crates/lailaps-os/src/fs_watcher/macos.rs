use std::ffi::{c_char, c_int, c_void, CStr, OsStr};
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null;

use anyhow::{bail, Context, Result};
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFAllocatorRef, TCFType};
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::uuid::{CFUUIDCreateString, CFUUIDRef, CFUUID};
use tokio::sync::mpsc;

use super::{FsChangeEvent, FsEventKind, CHANNEL_CAPACITY, CLOSE_POLL};

// Values from CoreServices/FSEvents.h.
const SINCE_NOW: u64 = u64::MAX;
const CREATE_WATCH_ROOT: u32 = 0x04;
const CREATE_FILE_EVENTS: u32 = 0x10;
const CREATE_FULL_HISTORY: u32 = 0x80;

const MUST_SCAN_SUBDIRS: u32 = 0x01;
const USER_DROPPED: u32 = 0x02;
const KERNEL_DROPPED: u32 = 0x04;
const IDS_WRAPPED: u32 = 0x08;
const HISTORY_DONE: u32 = 0x10;
const ROOT_CHANGED: u32 = 0x20;
const MOUNT: u32 = 0x40;
const UNMOUNT: u32 = 0x80;
const ITEM_CREATED: u32 = 0x100;
const ITEM_REMOVED: u32 = 0x200;
const ITEM_RENAMED: u32 = 0x800;

// Values from sys/resource.h.
const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: c_int = 3;
const IOPOL_SCOPE_THREAD: c_int = 1;
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: c_int = 1;

type StreamRef = *mut c_void;

#[repr(C)]
struct StreamContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

type StreamCallback = extern "C" fn(StreamRef, *mut c_void, usize, *mut c_void, *const u32, *const u64);

extern "C" {
    fn FSEventStreamCreate(
        allocator: CFAllocatorRef,
        callback: StreamCallback,
        context: *const StreamContext,
        paths: CFArrayRef,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> StreamRef;
    fn FSEventStreamScheduleWithRunLoop(stream: StreamRef, run_loop: CFRunLoopRef, mode: CFStringRef);
    fn FSEventStreamStart(stream: StreamRef) -> u8;
    fn FSEventStreamStop(stream: StreamRef);
    fn FSEventStreamInvalidate(stream: StreamRef);
    fn FSEventStreamRelease(stream: StreamRef);
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventsCopyUUIDForDevice(dev: libc::dev_t) -> CFUUIDRef;
    fn setiopolicy_np(iotype: c_int, scope: c_int, policy: c_int) -> c_int;
}

struct Watch {
    roots: Vec<PathBuf>,
    tx: mpsc::Sender<FsChangeEvent>,
    /// Identifies the event histories the ids belong to; `None` if a volume keeps no history.
    volumes: Option<String>,
    /// Everything up to this event id has been delivered.
    delivered: u64,
    /// Replayed history is not ordered by id, so `delivered` must not advance until it is complete.
    replaying: bool,
}

pub(super) fn subscribe(roots: &[PathBuf], cursor: Option<String>) -> Result<mpsc::Receiver<FsChangeEvent>> {
    let volumes = volume_uuids(roots)?;
    // Read before the stream starts, so that a rescan and the live events overlap instead of leaving a gap.
    // SAFETY: takes no arguments.
    let now = unsafe { FSEventsGetCurrentEventId() };
    let since = cursor.and_then(|c| resume_id(&c, volumes.as_deref()?, now));

    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let watch = Watch {
        roots: roots.to_vec(),
        tx,
        delivered: since.unwrap_or(now),
        replaying: volumes.is_some(),
        volumes,
    };
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("fs-watcher".into())
        .spawn(move || run(watch, since.is_some(), ready_tx))?;
    ready_rx.recv().context("fs-watcher thread died")??;
    Ok(rx)
}

fn run(mut watch: Watch, resumed: bool, ready: std::sync::mpsc::Sender<Result<()>>) {
    #[cfg(test)]
    let _live = super::Live::new(&watch.roots[0]);
    // The `lstat` in `kind_of` must not make iCloud download the listing of an evicted directory.
    // SAFETY: plain integer arguments; affects only this thread.
    unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_THREAD,
            IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
        )
    };

    let watch_ptr: *mut Watch = &mut watch;
    // SAFETY: `watch` outlives the stream, which is torn down below on this same thread.
    let stream = match unsafe { start_stream(watch_ptr, resumed) } {
        Ok(stream) => stream,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    // SAFETY: callbacks run only inside `run_in_mode` on this thread, so these accesses never overlap one.
    unsafe {
        if !resumed {
            let watch = &mut *watch_ptr;
            let rescans = watch.rescan_all();
            watch.send(rescans, watch.delivered);
        }
        while !(*watch_ptr).tx.is_closed() {
            CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, CLOSE_POLL, false);
        }
        FSEventStreamStop(stream);
        FSEventStreamInvalidate(stream);
        FSEventStreamRelease(stream);
    }
}

/// # Safety
/// `watch` must stay valid, and be used on this thread only, until the stream is released.
unsafe fn start_stream(watch: *mut Watch, resumed: bool) -> Result<StreamRef> {
    // SAFETY: valid per the function contract; no stream exists yet.
    let w = unsafe { &*watch };
    let paths = w
        .roots
        .iter()
        .map(|r| r.to_str().map(CFString::new).with_context(|| format!("root is not UTF-8: {}", r.display())))
        .collect::<Result<Vec<_>>>()?;
    let paths = CFArray::from_CFTypes(&paths);
    let context =
        StreamContext { version: 0, info: watch.cast(), retain: null(), release: null(), copy_description: null() };
    let since = if w.volumes.is_some() { w.delivered } else { SINCE_NOW };
    let mut flags = CREATE_WATCH_ROOT | CREATE_FILE_EVENTS;
    if resumed {
        // Repeats some older events, but without it the OS may skip events close to `since`.
        flags |= CREATE_FULL_HISTORY;
    }
    // SAFETY: the context is copied and the paths are retained by the call; a stream that does not start is freed.
    unsafe {
        let stream = FSEventStreamCreate(null(), on_events, &context, paths.as_concrete_TypeRef(), since, 0.2, flags);
        if stream.is_null() {
            bail!("FSEventStreamCreate failed");
        }
        FSEventStreamScheduleWithRunLoop(
            stream,
            CFRunLoop::get_current().as_concrete_TypeRef(),
            kCFRunLoopDefaultMode,
        );
        if FSEventStreamStart(stream) == 0 {
            FSEventStreamInvalidate(stream);
            FSEventStreamRelease(stream);
            bail!("FSEventStreamStart failed");
        }
        Ok(stream)
    }
}

extern "C" fn on_events(
    _stream: StreamRef,
    info: *mut c_void,
    count: usize,
    paths: *mut c_void,
    flags: *const u32,
    ids: *const u64,
) {
    if count == 0 {
        return;
    }
    // SAFETY: `info` is the `Watch` of `run`; FSEvents passes three arrays of `count` elements, and without
    // kFSEventStreamCreateFlagUseCFTypes the paths are C strings.
    let (watch, paths, flags, ids) = unsafe {
        (
            &mut *info.cast::<Watch>(),
            std::slice::from_raw_parts(paths.cast::<*const c_char>(), count),
            std::slice::from_raw_parts(flags, count),
            std::slice::from_raw_parts(ids, count),
        )
    };

    let mut changes = Vec::with_capacity(count);
    for (&path, &flags) in paths.iter().zip(flags) {
        // SAFETY: NUL-terminated string owned by FSEvents for the duration of the callback.
        let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
        if flags & HISTORY_DONE != 0 {
            watch.replaying = false;
        } else if flags & (USER_DROPPED | KERNEL_DROPPED | IDS_WRAPPED) != 0 {
            changes.extend(watch.rescan_all());
        } else if flags == 0 || flags & (MUST_SCAN_SUBDIRS | ROOT_CHANGED | MOUNT | UNMOUNT) != 0 {
            if watch.roots.iter().any(|root| path.starts_with(root)) {
                changes.push((path.to_path_buf(), FsEventKind::RescanRequired));
            } else {
                // Coalesced into a parent of the roots, e.g. "/".
                changes.extend(watch.rescan_all());
            }
        } else {
            changes.push((path.to_path_buf(), kind_of(path, flags)));
        }
    }
    // Special events such as RootChanged carry id 0.
    let newest = ids.iter().copied().max().filter(|&id| id != 0);
    let delivered = if watch.replaying { watch.delivered } else { newest.unwrap_or(watch.delivered) };
    watch.send(changes, delivered);
}

impl Watch {
    fn rescan_all(&self) -> Vec<(PathBuf, FsEventKind)> {
        self.roots.iter().map(|root| (root.clone(), FsEventKind::RescanRequired)).collect()
    }

    /// Only the last event of a batch carries the new cursor, since ids within a batch may be unordered.
    fn send(&mut self, changes: Vec<(PathBuf, FsEventKind)>, delivered: u64) {
        let last = changes.len().saturating_sub(1);
        for (i, (path, kind)) in changes.into_iter().enumerate() {
            let id = if i == last { delivered } else { self.delivered };
            let os_cursor = Some(format!("{id}@{}", self.volumes.as_deref().unwrap_or("none")));
            // An error means the receiver is gone; `run` then ends the stream.
            if self.tx.blocking_send(FsChangeEvent { path, kind, os_cursor }).is_err() {
                return;
            }
        }
        self.delivered = delivered;
    }
}

/// Flags of quickly repeated changes are merged into one event, so what exists now decides.
fn kind_of(path: &Path, flags: u32) -> FsEventKind {
    let gone = matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound);
    if gone && flags & ITEM_REMOVED != 0 {
        FsEventKind::Removed
    } else if flags & ITEM_RENAMED != 0 {
        FsEventKind::Renamed
    } else if gone {
        FsEventKind::Removed
    } else if flags & ITEM_CREATED != 0 {
        FsEventKind::Created
    } else {
        FsEventKind::Modified
    }
}

/// Event id of a cursor written by [`Watch::send`], if it belongs to the current event history.
fn resume_id(cursor: &str, volumes: &str, now: u64) -> Option<u64> {
    let (id, cursor_volumes) = cursor.split_once('@')?;
    let id: u64 = id.parse().ok()?;
    (cursor_volumes == volumes && id != 0 && id <= now).then_some(id)
}

/// UUIDs of the event histories of all volumes below `roots`. They change when a history is purged.
fn volume_uuids(roots: &[PathBuf]) -> Result<Option<String>> {
    let mut devices = roots.iter().map(|r| Ok(std::fs::metadata(r)?.dev())).collect::<Result<Vec<_>>>()?;
    devices.sort_unstable();
    devices.dedup();
    let mut uuids = Vec::new();
    for device in devices {
        // SAFETY: both calls follow the create rule; null is handled before wrapping.
        let uuid = unsafe {
            let uuid = FSEventsCopyUUIDForDevice(device as libc::dev_t);
            if uuid.is_null() {
                return Ok(None);
            }
            let uuid = CFUUID::wrap_under_create_rule(uuid);
            CFString::wrap_under_create_rule(CFUUIDCreateString(null(), uuid.as_concrete_TypeRef())).to_string()
        };
        uuids.push(uuid);
    }
    uuids.sort_unstable();
    Ok(Some(uuids.join(",")))
}
