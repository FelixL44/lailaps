#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
#[cfg(any(target_os = "macos", windows))]
use std::time::Duration;

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// How often an idle watcher thread checks whether its receiver was dropped.
#[cfg(any(target_os = "macos", windows))]
const CLOSE_POLL: Duration = Duration::from_secs(1);

#[cfg(any(target_os = "macos", windows))]
const CHANNEL_CAPACITY: usize = 256;

/// First root of every running watcher thread, so tests can see that threads really end.
#[cfg(all(test, any(target_os = "macos", windows)))]
static LIVE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Held by a watcher thread while it runs; declared first there, so it is dropped after the OS handles.
#[cfg(all(test, any(target_os = "macos", windows)))]
struct Live(PathBuf);

#[cfg(all(test, any(target_os = "macos", windows)))]
impl Live {
    fn new(root: &std::path::Path) -> Self {
        LIVE.lock().unwrap().push(root.to_path_buf());
        Live(root.to_path_buf())
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
impl Drop for Live {
    fn drop(&mut self) {
        let mut live = LIVE.lock().unwrap();
        let i = live.iter().position(|root| *root == self.0).unwrap();
        live.swap_remove(i);
    }
}

/// The OS coalesces events, so a kind is a hint: always re-check the path's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FsEventKind {
    Created,
    Modified,
    Removed,
    /// Sent for the old and for the new path, as far as they lie below a root.
    Renamed,
    /// Events for everything below `path` may be missing: walk it again.
    RescanRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsChangeEvent {
    /// For a directory the event covers its whole subtree: a moved directory yields no child events.
    pub path: PathBuf,
    pub kind: FsEventKind,
    /// Opaque checkpoint cursor (macOS: event id + volume UUIDs). `None` on Windows, which keeps no history.
    /// Persist it only once this event (for `RescanRequired`: the rescan) has been processed.
    pub os_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherCheckpoint {
    pub backend: String,
    pub cursor: String,
}

/// Adapter #1: Persistent OS filesystem event watcher (wired in FEL-203).
pub trait FsWatcher: Send + Sync {
    fn backend_name(&self) -> &'static str;

    /// Watches `roots` (existing, canonicalized directories) recursively, without opening any file.
    ///
    /// Continues after `since`, which must come from a subscription to the same roots. Without a usable
    /// checkpoint every root starts with a `RescanRequired`. A full channel blocks the watcher rather than
    /// dropping events; if the OS buffer then overflows, that is reported as `RescanRequired` too.
    /// Dropping the receiver ends the watcher. A channel closed by the watcher means a root can no longer
    /// be watched: subscribe again.
    fn subscribe(
        &self,
        roots: &[PathBuf],
        since: Option<WatcherCheckpoint>,
    ) -> Result<mpsc::Receiver<FsChangeEvent>>;
}

pub struct PlatformFsWatcher;

impl FsWatcher for PlatformFsWatcher {
    fn backend_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "macos-fsevents"
        }
        #[cfg(windows)]
        {
            "windows-readdirectorychangesw"
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            "unsupported"
        }
    }

    fn subscribe(
        &self,
        roots: &[PathBuf],
        since: Option<WatcherCheckpoint>,
    ) -> Result<mpsc::Receiver<FsChangeEvent>> {
        ensure!(!roots.is_empty(), "no roots to watch");
        for root in roots {
            let meta = std::fs::metadata(root).with_context(|| format!("cannot watch {}", root.display()))?;
            ensure!(meta.is_dir(), "cannot watch {}: not a directory", root.display());
        }
        #[cfg(target_os = "macos")]
        {
            let cursor = since.filter(|c| c.backend == self.backend_name()).map(|c| c.cursor);
            macos::subscribe(roots, cursor)
        }
        #[cfg(windows)]
        {
            // ReadDirectoryChangesW has no history, so no checkpoint is ever usable.
            let _ = since;
            windows::subscribe(roots)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = since;
            anyhow::bail!("no filesystem watcher for this OS")
        }
    }
}

pub fn default_fs_watcher() -> Box<dyn FsWatcher> {
    Box::new(PlatformFsWatcher)
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::time::Instant;
    use FsEventKind::*;

    const TIMEOUT: Duration = Duration::from_secs(20);

    fn temp_root() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        (dir, root)
    }

    /// Next event within `TIMEOUT`; `None` once the channel is closed.
    fn next(rx: &mut mpsc::Receiver<FsChangeEvent>) -> Option<FsChangeEvent> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match rx.try_recv() {
                Ok(event) => return Some(event),
                Err(mpsc::error::TryRecvError::Disconnected) => return None,
                Err(mpsc::error::TryRecvError::Empty) => {
                    assert!(Instant::now() < deadline, "timed out waiting for an event");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn wait_for(rx: &mut mpsc::Receiver<FsChangeEvent>, path: &Path, kinds: &[FsEventKind]) -> FsChangeEvent {
        loop {
            let event = next(rx).expect("watcher closed the channel");
            assert_eq!(event.os_cursor.is_some(), cfg!(target_os = "macos"));
            if event.path == path && kinds.contains(&event.kind) {
                return event;
            }
        }
    }

    #[test]
    fn reports_create_modify_rename_and_remove_in_subdirectories() {
        let (_dir, root) = temp_root();
        let old = root.join("old.txt");
        fs::write(&old, "1").unwrap();

        let mut rx = default_fs_watcher().subscribe(std::slice::from_ref(&root), None).unwrap();
        let first = next(&mut rx).unwrap();
        assert_eq!((first.path.as_path(), first.kind), (root.as_path(), RescanRequired));

        fs::write(&old, "22").unwrap();
        // macOS keeps a recent `Created` flag on the path, so the write may still be labelled that way.
        wait_for(&mut rx, &old, if cfg!(windows) { &[Modified] } else { &[Modified, Created] });

        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        wait_for(&mut rx, &sub, &[Created]);
        let file = sub.join("ä file.txt");
        fs::write(&file, "1").unwrap();
        wait_for(&mut rx, &file, &[Created]);

        let moved = root.join("moved.txt");
        fs::rename(&old, &moved).unwrap();
        wait_for(&mut rx, &old, &[Renamed]);
        wait_for(&mut rx, &moved, &[Renamed]);

        fs::remove_file(&file).unwrap();
        wait_for(&mut rx, &file, &[Removed]);
    }

    #[test]
    fn full_channel_loses_nothing_silently() {
        let (_dir, root) = temp_root();
        let mut rx = default_fs_watcher().subscribe(std::slice::from_ref(&root), None).unwrap();
        next(&mut rx).unwrap();

        let mut missing: std::collections::HashSet<_> =
            (0..CHANNEL_CAPACITY * 4).map(|i| root.join(format!("{i}.txt"))).collect();
        for path in &missing {
            fs::write(path, "x").unwrap();
        }
        while !missing.is_empty() {
            let event = next(&mut rx).unwrap();
            if event.kind == RescanRequired {
                break;
            }
            missing.remove(&event.path);
        }
    }

    #[test]
    fn dropping_the_receiver_ends_the_watcher() {
        // Idle, and blocked while sending because more events arrived than the channel holds.
        for files in [0, CHANNEL_CAPACITY * 2] {
            let (_dir, root) = temp_root();
            let rx = default_fs_watcher().subscribe(std::slice::from_ref(&root), None).unwrap();
            for i in 0..files {
                fs::write(root.join(format!("{i}.txt")), "x").unwrap();
            }
            let deadline = Instant::now() + TIMEOUT;
            while files > 0 && rx.len() < CHANNEL_CAPACITY {
                assert!(Instant::now() < deadline, "channel did not fill up");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(live_watchers(&root), 1);

            drop(rx);
            let deadline = Instant::now() + TIMEOUT;
            while live_watchers(&root) > 0 {
                assert!(Instant::now() < deadline, "watcher still running after its receiver was dropped");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn live_watchers(root: &Path) -> usize {
        LIVE.lock().unwrap().iter().filter(|r| *r == root).count()
    }

    #[test]
    fn rejects_roots_that_are_not_directories() {
        let (_dir, root) = temp_root();
        let file = root.join("file.txt");
        fs::write(&file, "x").unwrap();
        for bad in [vec![], vec![file], vec![root.join("missing")]] {
            assert!(default_fs_watcher().subscribe(&bad, None).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn unwatchable_root_requests_rescan_and_closes_the_channel() {
        let (dir, root) = temp_root();
        let mut rx = default_fs_watcher().subscribe(std::slice::from_ref(&root), None).unwrap();
        next(&mut rx).unwrap();
        dir.close().unwrap();
        wait_for(&mut rx, &root, &[RescanRequired]);
        while next(&mut rx).is_some() {}
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;

        fn checkpoint(cursor: Option<String>) -> Option<WatcherCheckpoint> {
            Some(WatcherCheckpoint { backend: "macos-fsevents".into(), cursor: cursor.unwrap() })
        }

        #[test]
        fn catches_up_from_checkpoint() {
            let (_dir, root) = temp_root();
            let watcher = default_fs_watcher();
            let mut rx = watcher.subscribe(std::slice::from_ref(&root), None).unwrap();
            let seen = root.join("seen.txt");
            fs::write(&seen, "x").unwrap();
            let cursor = wait_for(&mut rx, &seen, &[Created]).os_cursor;
            drop(rx);

            let missed = root.join("missed.txt");
            fs::write(&missed, "x").unwrap();
            fs::remove_file(&seen).unwrap();

            let mut rx = watcher.subscribe(std::slice::from_ref(&root), checkpoint(cursor)).unwrap();
            let mut waiting = vec![(missed, Created), (seen, Removed)];
            while !waiting.is_empty() {
                let event = next(&mut rx).unwrap();
                assert_ne!(event.kind, RescanRequired, "a valid checkpoint must not force a rescan");
                waiting.retain(|(path, kind)| (path, kind) != (&event.path, &event.kind));
            }
        }

        #[test]
        fn unusable_checkpoints_request_a_rescan() {
            let (_dir, root) = temp_root();
            let watcher = default_fs_watcher();
            let mut rx = watcher.subscribe(std::slice::from_ref(&root), None).unwrap();
            let valid = next(&mut rx).unwrap().os_cursor.unwrap();
            let (id, volume) = valid.split_once('@').unwrap();
            let foreign = WatcherCheckpoint { backend: "windows-usn".into(), cursor: valid.clone() };
            for since in [
                Some(foreign),
                checkpoint(Some("garbage".into())),
                checkpoint(Some(format!("0@{volume}"))),
                checkpoint(Some(format!("{}@{volume}", u64::MAX - 1))),
                checkpoint(Some(format!("{id}@00000000-0000-0000-0000-000000000000"))),
            ] {
                let mut rx = watcher.subscribe(std::slice::from_ref(&root), since).unwrap();
                let first = next(&mut rx).unwrap();
                assert_eq!((first.path.as_path(), first.kind), (root.as_path(), RescanRequired));
            }
        }

        #[test]
        fn moved_root_requests_a_rescan() {
            let (_dir, parent) = temp_root();
            let root = parent.join("root");
            fs::create_dir(&root).unwrap();
            let mut rx = default_fs_watcher().subscribe(std::slice::from_ref(&root), None).unwrap();
            next(&mut rx).unwrap();
            fs::rename(&root, parent.join("elsewhere")).unwrap();
            wait_for(&mut rx, &root, &[RescanRequired]);
        }
    }
}
