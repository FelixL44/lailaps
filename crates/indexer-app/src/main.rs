//! Desktop shell around `ui/` (FEL-231): forwards the window's IPC v2 requests to the local daemon,
//! opens or reveals search hits, and runs `indexer-pur setup | build | daemon` as child processes.
//! The window gets exactly three commands (`ipc`, `open_path`, `reveal_path`); folder choice,
//! re-indexing and the model download live in the native menu, their status in the window title.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use indexer_core::{ArtifactSource, IndexKey, RuntimePaths, PINNED_ARTIFACTS};
use indexer_ipc::{send_request, IpcRequest, IpcResponse};
use indexer_os::{default_keystore, DEFAULT_KEYSTORE_ACCOUNT, DEFAULT_KEYSTORE_SERVICE};
use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_opener::OpenerExt;

const TITLE: &str = "Indexer Pur";
const GEONAMES_GZ: &str = "assets/geonames/cities15000_enriched.tsv.gz";

/// Never opened or revealed, even when the daemon returns them as hits.
const BLOCKED_EXTENSIONS: &[&str] = &[
    "exe", "bat", "cmd", "ps1", "lnk", "msi", "scr", "js", "vbs", // FEL-231 list
    "com", "pif", "cpl", "hta", "jse", "vbe", "wsf", "wsh", "msc", "msp", "reg", "url", "scf", "jar",
    "psm1", "chm", "inf", "application", "appref-ms", "settingcontent-ms", "msix", "msixbundle",
    "appx", "appinstaller",
];

struct AppState {
    paths: RuntimePaths,
    /// `indexer-pur(.exe)` next to this executable (the installer puts it there).
    cli: PathBuf,
    /// `Some` only for a daemon this app started; only that one is ever stopped.
    daemon: Mutex<Option<Child>>,
    /// The running `setup` or `build`; it must not outlive the window.
    job: Mutex<Option<Child>>,
    /// Set on exit; checked under the `daemon`/`job` lock so no child starts after the cleanup.
    closing: AtomicBool,
    /// Every `abs_path` the daemon returned as a hit this session.
    hits: Mutex<HashSet<String>>,
    busy: AtomicBool,
}

#[tauri::command]
async fn ipc(state: State<'_, AppState>, request: IpcRequest) -> Result<IpcResponse, String> {
    // The window may search and read status, never shut the daemon down.
    if !matches!(
        request,
        IpcRequest::Ping | IpcRequest::Status | IpcRequest::Search { .. } | IpcRequest::ListFolders { .. }
    ) {
        return Err("request not allowed from the window".into());
    }
    let resp = send_request(&state.paths.ipc_endpoint, &request).await.map_err(|e| format!("{e:#}"))?;
    if let IpcResponse::SearchResults { hits, .. } = &resp {
        state.hits.lock().unwrap().extend(hits.iter().map(|h| h.abs_path.clone()));
    }
    Ok(resp)
}

#[tauri::command]
fn open_path(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<(), String> {
    let p = checked_hit(&state.hits.lock().unwrap(), &path)?;
    app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn reveal_path(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<(), String> {
    let p = checked_hit(&state.hits.lock().unwrap(), &path)?;
    app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
}

/// Hits only, regular files only, no executable types. The extension is read from the resolved
/// path, so links and Windows' trailing-dot/space aliases (`a.exe.` opens `a.exe`) cannot hide one.
fn checked_hit(hits: &HashSet<String>, path: &str) -> Result<PathBuf, String> {
    if !hits.contains(path) {
        return Err("only search hits can be opened".into());
    }
    let real = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
    let ext = real.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !real.is_file() || BLOCKED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("not opened (not a regular file, or an executable type): {path}"));
    }
    Ok(PathBuf::from(path))
}

fn ping(endpoint: &str) -> bool {
    tauri::async_runtime::block_on(send_request(endpoint, &IpcRequest::Ping)).is_ok()
}

/// `indexer-pur --root <root> <args>`: no shell, no console window.
fn cli(st: &AppState, args: &[OsString]) -> Command {
    let mut c = Command::new(&st.cli);
    c.arg("--root").arg(&st.paths.root_dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Starts `cmd` and keeps the child in `slot`, unless the app is closing.
fn spawn_into(st: &AppState, slot: &Mutex<Option<Child>>, cmd: &mut Command) -> Result<(), String> {
    let mut slot = slot.lock().unwrap();
    if st.closing.load(Ordering::SeqCst) {
        return Err("App wird beendet".into());
    }
    *slot = Some(cmd.spawn().map_err(|e| format!("{}: {e}", st.cli.display()))?);
    Ok(())
}

fn start_daemon(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    if ping(&st.paths.ipc_endpoint) {
        return Ok(()); // someone else's daemon (e.g. from a terminal): use it, never stop it
    }
    st.paths.ensure_private_index_dir().map_err(|e| format!("{e:#}"))?;
    let log_path = st.paths.index_dir.join("daemon.log");
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let log_err = log.try_clone().map_err(|e| e.to_string())?;
    spawn_into(&st, &st.daemon, cli(&st, &["daemon".into()]).stdin(Stdio::null()).stdout(log).stderr(log_err))?;
    for _ in 0..300 {
        if ping(&st.paths.ipc_endpoint) {
            return Ok(());
        }
        let exited = st.daemon.lock().unwrap().as_mut().and_then(|c| c.try_wait().ok().flatten());
        if let Some(code) = exited {
            st.daemon.lock().unwrap().take();
            return Err(format!("Daemon beendet ({code}), Log: {}", log_path.display()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("Daemon antwortet nicht, Log: {}", log_path.display()))
}

/// Ends everything this app started. An aborted `build` leaves the old index in place, and an
/// aborted `setup` never leaves an unverified model behind (both swap in their result at the end).
fn shut_down(st: &AppState) {
    st.closing.store(true, Ordering::SeqCst);
    if let Some(mut job) = st.job.lock().unwrap().take() {
        let _ = job.kill();
        let _ = job.wait();
    }
    stop_own_daemon(st);
}

fn stop_own_daemon(st: &AppState) {
    let Some(mut child) = st.daemon.lock().unwrap().take() else { return };
    // Only while our child is alive does it own the endpoint, so the shutdown reaches it and no other.
    if matches!(child.try_wait(), Ok(None)) {
        let _ = tauri::async_runtime::block_on(send_request(&st.paths.ipc_endpoint, &IpcRequest::Shutdown));
        for _ in 0..50 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Runs `indexer-pur <args>` to completion; each output line shows up in the window title.
fn run_job(app: &AppHandle, label: &str, args: &[OsString]) -> Result<(), String> {
    let st = app.state::<AppState>();
    status(app, &format!("{label} …"));
    spawn_into(&st, &st.job, cli(&st, args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    let pipes = st.job.lock().unwrap().as_mut().and_then(|c| c.stdout.take().zip(c.stderr.take()));
    let Some((stdout, mut stderr)) = pipes else { return Err(format!("{label} abgebrochen")) };
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if !line.trim().is_empty() {
            status(app, &format!("{label}: {}", line.trim()));
        }
    }
    let Some(mut child) = st.job.lock().unwrap().take() else { return Err(format!("{label} abgebrochen")) };
    let code = child.wait().map_err(|e| e.to_string())?;
    let err = err_reader.join().unwrap_or_default();
    if code.success() {
        return Ok(());
    }
    let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    Err(format!("{label} fehlgeschlagen ({code}): {last}"))
}

fn status(app: &AppHandle, text: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(&if text.is_empty() { TITLE.to_string() } else { format!("{TITLE} – {text}") });
    }
}

fn ask(app: &AppHandle, text: &str, yes: &str, no: &str) -> bool {
    app.dialog()
        .message(text)
        .title(TITLE)
        .buttons(MessageDialogButtons::OkCancelCustom(yes.into(), no.into()))
        .blocking_show()
}

fn tell(app: &AppHandle, text: &str) {
    app.dialog().message(text).title(TITLE).blocking_show();
}

/// Bytes `setup` still has to download (size check only; `setup` and the daemon verify SHA-256).
fn missing_models(root: &Path) -> (bool, u64) {
    let mut any = false;
    let mut bytes = 0;
    for spec in PINNED_ARTIFACTS {
        let ok = std::fs::metadata(root.join(spec.target_rel_path)).is_ok_and(|m| m.len() == spec.expected_size_bytes);
        if !ok {
            any = true;
            if matches!(spec.source, ArtifactSource::RemoteHttps { .. }) {
                bytes += spec.expected_size_bytes;
            }
        }
    }
    (any, bytes)
}

/// Asks before the one networked step, then runs `indexer-pur setup`. `false` = models still missing.
fn ensure_models(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let (missing, bytes) = missing_models(&st.paths.root_dir);
    if !missing {
        return true;
    }
    let text = format!(
        "Für die Suche fehlen Modelle. Sie werden einmalig von huggingface.co geladen ({:.1} GB) und \
         nach {} gespeichert. Danach arbeitet die App ohne Internet.\n\nJetzt herunterladen?",
        bytes as f64 / 1e9,
        st.paths.root_dir.display()
    );
    if !ask(app, &text, "Herunterladen", "Später") {
        status(app, "Modelle fehlen (Menü Index › Modelle herunterladen)");
        return false;
    }
    // `setup` unpacks the GeoNames table from <root>/assets; the installer ships it as a resource.
    let gz = st.paths.root_dir.join(GEONAMES_GZ);
    if !gz.exists() {
        if let Ok(res) = app.path().resource_dir() {
            let src = res.join("geonames/cities15000_enriched.tsv.gz");
            let _ = std::fs::create_dir_all(gz.parent().unwrap());
            let _ = std::fs::copy(src, &gz);
        }
    }
    match run_job(app, "Modelle laden", &["setup".into()]) {
        Ok(()) => true,
        Err(e) => {
            status(app, "Modelle fehlen");
            tell(app, &e);
            false
        }
    }
}

/// The chosen folders, for "Neu einlesen". Folder names are private, so the file is sealed like the
/// search index (FEL-226).
fn folders_file(paths: &RuntimePaths) -> PathBuf {
    paths.index_dir.join("folders.json")
}

fn index_key() -> anyhow::Result<IndexKey> {
    let master = default_keystore().get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    Ok(IndexKey::derive(&master))
}

/// Empty when nothing was saved or the file does not open; the user then picks the folders again.
fn load_folders(paths: &RuntimePaths) -> Vec<PathBuf> {
    let file = folders_file(paths);
    if !file.is_file() {
        return Vec::new();
    }
    index_key()
        .and_then(|k| k.read_file(&file))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_folders(paths: &RuntimePaths, key: &IndexKey, folders: &[PathBuf]) -> anyhow::Result<()> {
    paths.ensure_private_index_dir()?;
    key.write_file(&folders_file(paths), &serde_json::to_vec(folders)?)
}

fn pick_folders(app: &AppHandle) -> Option<Vec<PathBuf>> {
    let picked = app.dialog().file().set_title("Ordner zum Durchsuchen wählen").blocking_pick_folders()?;
    let folders: Vec<PathBuf> = picked.into_iter().filter_map(|p| p.into_path().ok()).collect();
    (!folders.is_empty()).then_some(folders)
}

fn reindex(app: &AppHandle, folders: &[PathBuf]) {
    let st = app.state::<AppState>();
    if !ensure_models(app) {
        return;
    }
    // A daemon loads the index once at its start, and daemon plus build together need ~2.7 GB RAM,
    // so ours stops for the build. Someone else's would keep answering from the old index.
    if st.daemon.lock().unwrap().is_none() && ping(&st.paths.ipc_endpoint) {
        tell(app, "Ein anderer indexer-pur-Daemon läuft (z. B. aus einem Terminal). Bitte ihn beenden und dann neu einlesen.");
        return;
    }
    stop_own_daemon(&st);
    let mut args: Vec<OsString> = vec!["build".into(), "--roots".into()];
    args.extend(folders.iter().map(|f| f.clone().into_os_string()));
    let built = run_job(app, "Einlesen", &args);
    let started = start_daemon(app);
    match (built, started) {
        (Ok(()), Ok(())) => status(app, "Index aktuell"),
        (Err(e), _) | (_, Err(e)) => {
            status(app, "Fehler");
            tell(app, &e);
        }
    }
}

/// Runs a menu or startup flow off the main thread (dialogs block), one at a time.
fn spawn_flow(app: &AppHandle, flow: fn(&AppHandle)) {
    let st = app.state::<AppState>();
    if st.busy.swap(true, Ordering::SeqCst) {
        tell(app, "Es läuft schon ein Vorgang. Bitte warten, bis er fertig ist.");
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        flow(&app);
        app.state::<AppState>().busy.store(false, Ordering::SeqCst);
    });
}

fn startup_flow(app: &AppHandle) {
    let st = app.state::<AppState>();
    if !ping(&st.paths.ipc_endpoint) && !ensure_models(app) {
        return;
    }
    if let Err(e) = start_daemon(app) {
        status(app, "Daemon nicht gestartet");
        tell(app, &e);
        return;
    }
    status(app, "");
    if load_folders(&st.paths).is_empty()
        && ask(app, "Noch kein Ordner eingelesen. Jetzt einen Ordner wählen?", "Ordner wählen", "Später")
    {
        pick_and_reindex_flow(app);
    }
}

fn pick_and_reindex_flow(app: &AppHandle) {
    if let Some(folders) = pick_folders(app) {
        let saved = index_key().and_then(|k| save_folders(&app.state::<AppState>().paths, &k, &folders));
        if let Err(e) = saved {
            tell(app, &format!("Die Ordnerauswahl konnte nicht gespeichert werden: {e:#}"));
        }
        reindex(app, &folders);
    }
}

fn reindex_flow(app: &AppHandle) {
    let folders = load_folders(&app.state::<AppState>().paths);
    if folders.is_empty() {
        return pick_and_reindex_flow(app);
    }
    reindex(app, &folders);
}

fn setup_flow(app: &AppHandle) {
    if ensure_models(app) {
        status(app, "Modelle vollständig");
    }
}

fn main() {
    let paths = RuntimePaths::discover_default();
    let cli = std::env::current_exe()
        .expect("current exe")
        .with_file_name(format!("indexer-pur{}", std::env::consts::EXE_SUFFIX));
    let state = AppState {
        paths,
        cli,
        daemon: Mutex::new(None),
        job: Mutex::new(None),
        closing: AtomicBool::new(false),
        hits: Mutex::new(HashSet::new()),
        busy: AtomicBool::new(false),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![ipc, open_path, reveal_path])
        .setup(|app| {
            let menu = Menu::with_items(
                app,
                &[&Submenu::with_items(
                    app,
                    "Index",
                    true,
                    &[
                        &MenuItem::with_id(app, "pick", "Ordner wählen und einlesen …", true, None::<&str>)?,
                        &MenuItem::with_id(app, "reindex", "Neu einlesen", true, None::<&str>)?,
                        &MenuItem::with_id(app, "setup", "Modelle herunterladen …", true, None::<&str>)?,
                    ],
                )?],
            )?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, ev| match ev.id().as_ref() {
                "pick" => spawn_flow(app, pick_and_reindex_flow),
                "reindex" => spawn_flow(app, reindex_flow),
                "setup" => spawn_flow(app, setup_flow),
                _ => {}
            });

            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(TITLE)
                .inner_size(760.0, 600.0)
                // Only the bundled UI; any other URL (a link, a redirect) is refused.
                .on_navigation(|url| url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost"))
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;

            let handle = app.handle().clone();
            spawn_flow(&handle, startup_flow);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the Tauri app")
        .run(|app, ev| {
            if let RunEvent::Exit = ev {
                shut_down(&app.state::<AppState>());
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hits_that_are_not_executables_open() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("Rechnung.pdf");
        let exe = dir.path().join("setup.EXE");
        let other = dir.path().join("other.pdf");
        for p in [&doc, &exe, &other] {
            std::fs::write(p, b"x").unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let hits: HashSet<String> = [s(&doc), s(&exe), s(dir.path())].into_iter().collect();

        assert_eq!(checked_hit(&hits, &s(&doc)).unwrap(), doc);
        assert!(checked_hit(&hits, &s(&exe)).is_err(), "executable type");
        assert!(checked_hit(&hits, &s(&other)).is_err(), "not a hit");
        assert!(checked_hit(&hits, &s(dir.path())).is_err(), "not a regular file");
    }

    #[test]
    fn chosen_folders_are_not_readable_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let paths = RuntimePaths::from_root(dir.path());
        let key = IndexKey::ephemeral().unwrap();
        let folders = vec![PathBuf::from("/x/Geheimordner")];
        save_folders(&paths, &key, &folders).unwrap();
        let disk = std::fs::read(folders_file(&paths)).unwrap();
        assert!(!disk.windows(12).any(|w| w == b"Geheimordner"));
        let back: Vec<PathBuf> = serde_json::from_slice(&key.read_file(&folders_file(&paths)).unwrap()).unwrap();
        assert_eq!(back, folders);
    }

    #[cfg(windows)]
    #[test]
    fn trailing_dot_alias_of_an_executable_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("tool.exe");
        std::fs::write(&exe, b"x").unwrap();
        let alias = format!("{}.", exe.display());
        let hits: HashSet<String> = [alias.clone()].into_iter().collect();
        assert!(checked_hit(&hits, &alias).is_err());
    }

    /// Fails instead of hanging when Windows answers with a message box.
    #[cfg(windows)]
    fn within_30s<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(f()));
        rx.recv_timeout(Duration::from_secs(30)).expect("Windows did not answer within 30 s (a message box?)")
    }

    /// A file in a folder with an umlaut and spaces, as (plain path, canonicalized `\\?\` path).
    /// The daemon's hits carry the second form (FEL-239).
    #[cfg(windows)]
    fn hit_paths(root: &Path, name: &str) -> [PathBuf; 2] {
        let dir = root.join("Fotos Größe Übersicht");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(name), b"x").unwrap();
        let real = std::fs::canonicalize(dir.join(name)).unwrap();
        let plain = real.to_string_lossy().strip_prefix(r"\\?\").expect("test premise").to_owned();
        [plain.into(), real]
    }

    /// Opens through a throwaway file type (HKCU, removed again) whose program notes the path it got.
    #[cfg(windows)]
    #[test]
    fn canonicalized_hit_opens() {
        const KEYS: [&str; 2] = [r"HKCU\Software\Classes\.indexerpurtest", r"HKCU\Software\Classes\indexerpurtest"];
        struct Cleanup;
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for key in KEYS {
                    let _ = Command::new("reg").args(["delete", key, "/f"]).output();
                }
            }
        }
        let _cleanup = Cleanup;
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("opened.log");
        let set = |key: &str, value: &str| {
            let out = Command::new("reg").args(["add", key, "/ve", "/d", value, "/f"]).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        };
        set(KEYS[0], "indexerpurtest");
        set(
            &format!(r"{}\shell\open\command", KEYS[1]),
            &format!(r#"cmd.exe /d /c echo "%1">"{}""#, marker.display()),
        );
        let opened = hit_paths(dir.path(), "scan 1.indexerpurtest").map(|path| {
            let _ = std::fs::remove_file(&marker);
            let p = path.to_string_lossy().into_owned();
            let result = within_30s(move || tauri_plugin_opener::open_path(p, None::<&str>).map_err(|e| e.to_string()));
            for _ in 0..100 {
                if std::fs::metadata(&marker).is_ok_and(|m| m.len() > 0) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let got = std::fs::read(&marker).map(|b| String::from_utf8_lossy(&b).trim().to_owned());
            println!("open {}: {result:?}, program got: {got:?}", path.display());
            result.is_ok() && got.is_ok_and(|g| g.contains("scan 1.indexerpurtest"))
        });
        assert_eq!(opened, [true, true], "[plain path, canonicalized path]");
    }

    #[cfg(windows)]
    #[test]
    fn canonicalized_hit_is_revealed() {
        let dir = tempfile::tempdir().unwrap();
        let [plain, real] = hit_paths(dir.path(), "scan 1.txt");
        // Network drive form, via the C$ admin share (needs an administrator, which the CI runner is).
        let share = PathBuf::from(format!(r"\\localhost\{}", plain.to_string_lossy().replacen(':', "$", 1)));
        let real_share = std::fs::canonicalize(&share).expect("admin share C$ reachable");
        let revealed = [plain, real, share, real_share].map(|path| {
            let p = path.clone();
            let result = within_30s(move || tauri_plugin_opener::reveal_item_in_dir(p).map_err(|e| e.to_string()));
            println!("reveal {}: {result:?}", path.display());
            result.is_ok()
        });
        assert_eq!(revealed, [true; 4], "[plain, canonicalized, network, canonicalized network]");
    }
}
