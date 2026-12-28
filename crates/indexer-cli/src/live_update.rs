//! Keeps the index current while the daemon runs (FEL-240): watches the indexed folders, runs
//! `indexer-pur build --refresh` after changes and tells the search worker to load the result.
//!
//! The update is its own process: it needs the image model and up to 2 GB for a moment, which the
//! daemon gives back to the system that way, and a crash in a file parser cannot take the search down.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use indexer_core::{IndexKey, RuntimePaths};
use indexer_ingest::{should_prune_directory, HybridIndex};
use indexer_os::{default_fs_watcher, is_network_path, FsChangeEvent, FsEventKind};

use crate::daemon_search::Job;

const POLL: Duration = Duration::from_secs(2);
/// Changes come in bursts (copying a folder, saving a file twice): wait for this much silence …
const QUIET: Duration = Duration::from_secs(5);
/// … but not forever, and leave this much time between two updates.
const MAX_WAIT: Duration = Duration::from_secs(120);
const MIN_GAP: Duration = Duration::from_secs(30);
/// How often to check whether drives came or went, and to re-read network folders.
const DRIVE_CHECK: Duration = Duration::from_secs(15);
const NETWORK_REREAD: Duration = Duration::from_secs(15 * 60);

/// The update that is running right now, if any.
#[derive(Clone, Default)]
pub struct Update(Arc<Mutex<Option<Child>>>);

impl Update {
    /// Ends a running update and lets no new one start, for a daemon that is about to exit: left
    /// alone, it would block the next `build`. The old index stays in place.
    pub fn stop_for_good(&self) {
        let Ok(mut running) = self.0.lock() else { return };
        if let Some(child) = running.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        std::mem::forget(running); // still locked, so `run` waits until the process is gone
    }

    /// Runs `cmd` to its end; `true` if it succeeded.
    fn run(&self, cmd: &mut Command) -> anyhow::Result<bool> {
        let mut running = self.0.lock().expect("update lock");
        *running = Some(cmd.spawn()?);
        loop {
            let status = running.as_mut().expect("set above").try_wait()?;
            if let Some(status) = status {
                *running = None;
                return Ok(status.success());
            }
            drop(running);
            std::thread::sleep(Duration::from_millis(200));
            running = self.0.lock().expect("update lock");
        }
    }
}

pub fn spawn(paths: &RuntimePaths, index_name: &str, key: IndexKey, jobs: mpsc::Sender<Job>) -> Update {
    let update = Update::default();
    let for_thread = update.clone();
    let root_dir = paths.root_dir.clone();
    let private_dir = paths.index_dir.clone();
    let index_dir = paths.index_dir.join(index_name);
    std::thread::spawn(move || watch(&root_dir, &private_dir, &index_dir, &key, &jobs, &for_thread));
    update
}

fn watch(root_dir: &Path, private_dir: &Path, index_dir: &Path, key: &IndexKey, jobs: &mpsc::Sender<Job>, update: &Update) {
    let mut version = index_version(index_dir);
    let mut watched: Option<(Vec<PathBuf>, Option<Events>)> = None;
    let mut pending = Pending::default();
    let mut last_update: Option<Instant> = None;
    let mut offline: Vec<PathBuf> = Vec::new();
    let mut drives_checked = Instant::now();
    loop {
        // A build from the terminal or the app also lands here.
        let now = index_version(index_dir);
        if now != version {
            version = now;
            if jobs.send(Job::Reload).is_err() {
                return; // the daemon is shutting down
            }
            watched = None; // the folders may be others now
        }
        if watched.is_none() && version.is_some() {
            match subscribe(index_dir, key) {
                Ok((roots, events, gone)) => {
                    if gone != offline && jobs.send(Job::Offline(gone.clone())).is_err() {
                        return;
                    }
                    offline = gone;
                    drives_checked = Instant::now();
                    watched = Some((roots, events));
                    // Whatever happened before the subscription is caught by one update. It reads
                    // only names and dates of unchanged files, so no event history is needed.
                    pending.note(Instant::now());
                }
                Err(e) => {
                    tracing::warn!("folders are not watched, trying again: {e:#}");
                    std::thread::sleep(DRIVE_CHECK);
                }
            }
        }
        if let Some((roots, Some(events))) = &mut watched {
            loop {
                match events.try_recv() {
                    Ok(e) if concerns_index(&e, roots, private_dir) => pending.note(Instant::now()),
                    Ok(_) => {}
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        watched = None; // e.g. an unplugged drive; subscribe again next round
                        break;
                    }
                }
            }
        }
        if drives_checked.elapsed() >= DRIVE_CHECK {
            drives_checked = Instant::now();
            if let Some((roots, _)) = &watched {
                if unreachable(roots) != offline {
                    watched = None; // subscribes to what is there now, and updates once
                } else if last_update.is_none_or(|t| t.elapsed() >= NETWORK_REREAD) && roots.iter().any(|r| is_network_path(r)) {
                    pending.note(Instant::now());
                }
            }
        }
        if pending.is_due(Instant::now(), last_update) {
            pending = Pending::default();
            let t = Instant::now();
            match refresh(root_dir, update) {
                Ok(true) => tracing::info!("index update took {} s", t.elapsed().as_secs()),
                Ok(false) => tracing::warn!("index update failed; the next change tries again"),
                Err(e) => tracing::warn!("index update could not start: {e:#}"),
            }
            last_update = Some(Instant::now());
            continue; // picks up the new version at once
        }
        std::thread::sleep(POLL);
    }
}

type Events = tokio::sync::mpsc::Receiver<FsChangeEvent>;
type Subscription = (Vec<PathBuf>, Option<Events>, Vec<PathBuf>);

/// All indexed folders, the events of the reachable ones (if any), and the unreachable ones.
fn subscribe(index_dir: &Path, key: &IndexKey) -> anyhow::Result<Subscription> {
    let roots = HybridIndex::read_roots(index_dir, key)?;
    let gone = unreachable(&roots);
    let there: Vec<PathBuf> = roots.iter().filter(|r| !gone.contains(r)).cloned().collect();
    let events = if there.is_empty() { None } else { Some(default_fs_watcher().subscribe(&there, None)?) };
    Ok((roots, events, gone))
}

fn unreachable(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots.iter().filter(|r| !r.is_dir()).cloned().collect()
}

/// Changes that wait for an update: first and latest time.
#[derive(Default)]
struct Pending(Option<(Instant, Instant)>);

impl Pending {
    fn note(&mut self, now: Instant) {
        self.0 = Some((self.0.map_or(now, |(first, _)| first), now));
    }

    fn is_due(&self, now: Instant, last_update: Option<Instant>) -> bool {
        let Some((first, latest)) = self.0 else { return false };
        let settled = now - latest >= QUIET || now - first >= MAX_WAIT;
        settled && last_update.is_none_or(|t| now - t >= MIN_GAP)
    }
}

/// Changes only when a build swaps in another index.
fn index_version(index_dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(index_dir.join("hybrid.json")).and_then(|m| m.modified()).ok()
}

/// Our own files and folders the crawler skips (`node_modules`, build output) must not cause updates.
fn concerns_index(e: &FsChangeEvent, roots: &[PathBuf], private_dir: &Path) -> bool {
    if e.kind == FsEventKind::RescanRequired {
        return true;
    }
    if e.path.starts_with(private_dir) || e.path.file_name().is_some_and(|n| n == ".DS_Store" || n == "Thumbs.db") {
        return false;
    }
    let Some(root) = roots.iter().find(|r| e.path.starts_with(r)) else { return false };
    !e.path.ancestors().skip(1).take_while(|a| *a != root).any(should_prune_directory)
}

fn refresh(root_dir: &Path, update: &Update) -> anyhow::Result<bool> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("--root").arg(root_dir).args(["build", "--refresh"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    update.run(&mut cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_stopping_daemon_ends_its_running_update() {
        let update = Update::default();
        assert!(update.run(&mut Command::new("true")).unwrap());
        assert!(!update.run(&mut Command::new("false")).unwrap());

        let worker = update.clone();
        std::thread::spawn(move || worker.run(Command::new("sleep").arg("60")));
        let pid = loop {
            if let Some(child) = update.0.lock().unwrap().as_ref() {
                break child.id();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        update.stop_for_good();
        assert!(!Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success());
        assert!(update.0.try_lock().is_err(), "no new update can start");
    }

    #[test]
    fn only_changes_the_crawler_would_see_count() {
        let root = PathBuf::from("/x/Dokumente");
        let counts = |path: &str, kind| {
            let e = FsChangeEvent { path: path.into(), kind, os_cursor: None };
            concerns_index(&e, std::slice::from_ref(&root), Path::new("/x/Dokumente/app/.indexer"))
        };
        assert!(counts("/x/Dokumente/brief.pdf", FsEventKind::Modified));
        assert!(counts("/x/Dokumente/2026/neu.txt", FsEventKind::Created));
        assert!(!counts("/x/Dokumente/app/node_modules/a/b.js", FsEventKind::Modified));
        assert!(!counts("/x/Dokumente/app/.indexer/search-v0/hybrid.json", FsEventKind::Modified));
        assert!(!counts("/x/Dokumente/.DS_Store", FsEventKind::Modified));
        assert!(!counts("/x/Anderswo/a.txt", FsEventKind::Modified));
        assert!(counts("/", FsEventKind::RescanRequired));
    }

    #[test]
    fn updates_wait_for_silence_but_not_forever() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut p = Pending::default();
        assert!(!p.is_due(at(999), None), "no change, no update");
        p.note(at(0));
        p.note(at(4));
        assert!(!p.is_due(at(6), None), "still changing");
        assert!(p.is_due(at(9), None));
        assert!(!p.is_due(at(9), Some(at(1))), "too soon after the last one");
        for s in 5..=120 {
            p.note(at(s));
        }
        assert!(p.is_due(at(120), None), "constant changes do not block updates");
    }
}
