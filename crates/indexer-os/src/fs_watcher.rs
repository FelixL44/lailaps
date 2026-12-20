use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FsEventKind {
    Created,
    Modified,
    Removed,
    Renamed,
    RescanRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsChangeEvent {
    pub path: PathBuf,
    pub kind: FsEventKind,
    /// Opaque OS checkpoint cursor (e.g. macOS `FSEventStreamEventId` or Windows USN).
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
        #[cfg(target_os = "windows")]
        {
            "windows-readdirectorychangesw-usn"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            "fallback-poll"
        }
    }

    fn subscribe(
        &self,
        _roots: &[PathBuf],
        _since: Option<WatcherCheckpoint>,
    ) -> Result<mpsc::Receiver<FsChangeEvent>> {
        let (_tx, rx) = mpsc::channel(256);
        Ok(rx)
    }
}

pub fn default_fs_watcher() -> Box<dyn FsWatcher> {
    Box::new(PlatformFsWatcher)
}
