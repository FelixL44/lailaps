//! Desktop shell around `ui/` (FEL-231): forwards the window's IPC v2 requests to the local daemon,
//! opens, previews, reveals or drags out search hits, and runs `lailaps setup | build | daemon` as child
//! processes. The window gets exactly the commands in `build.rs`; while no search is possible it shows
//! why and offers the next step (`Status`). The same steps are in the tray menu.
//! The window has no frame and floats like Spotlight: a hotkey shows it, losing the focus hides it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod drag;

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use lailaps_core::{ArtifactSource, IndexKey, RuntimePaths, OCR_FAILED_PREFIX, PINNED_ARTIFACTS};
use lailaps_ipc::{send_request, IpcRequest, IpcResponse, SearchHitDto};
use lailaps_os::{
    default_keystore, default_provenance_reader, render_pdf_first_page, strip_verbatim_prefix, DEFAULT_KEYSTORE_ACCOUNT,
    DEFAULT_KEYSTORE_SERVICE,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, RunEvent, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

const TITLE: &str = "Lailaps";
/// Offered in the tray menu; the first is the default. Each brings the window up from any program,
/// and away again.
const HOTKEYS: [(&str, &str); 4] = if cfg!(target_os = "macos") {
    [
        ("Alt+Space", "⌥ Leertaste"),
        ("Alt+Shift+Space", "⌥⇧ Leertaste"),
        ("Ctrl+Alt+Space", "⌃⌥ Leertaste"),
        ("Super+Shift+Space", "⇧⌘ Leertaste"),
    ]
} else {
    [
        ("Alt+Space", "Alt+Leertaste"),
        ("Alt+Shift+Space", "Alt+Umschalt+Leertaste"),
        ("Ctrl+Alt+Space", "Strg+Alt+Leertaste"),
        ("Ctrl+Shift+Space", "Strg+Umschalt+Leertaste"),
    ]
};
/// Where the icon with the menu is, for texts.
const TRAY: &str = if cfg!(target_os = "macos") { "in der Menüleiste" } else { "im Infobereich" };
const WIDTH: f64 = 720.0;
/// Height of the bare search field; the page asks for more once it has something to show.
const MIN_HEIGHT: f64 = 62.0;
const MAX_HEIGHT: f64 = 640.0;
const RADIUS: f64 = 18.0; // same as in style.css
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
    /// `lailaps(.exe)` next to this executable (the installer puts it there).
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
    /// The open Quick Look window (macOS).
    preview: Mutex<Option<Child>>,
    /// A native dialog is open. It takes the focus, but the window must not hide then.
    dialog: AtomicBool,
    /// A file is being dragged out. Hiding the window could end that.
    dragging: AtomicBool,
    /// The last status, for a page that finishes loading after it was set.
    status: Mutex<Status>,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    #[default]
    Starting,
    Ready,
    /// The user has to do something before the first search.
    Todo,
    /// Downloading or reading files; the search is off until then.
    Working,
    /// Something went wrong; searching may still work.
    Failed,
}

/// What the window says besides results (`showStatus` in `ui/app.js`).
#[derive(Clone, Default, Serialize)]
struct Status {
    state: Phase,
    title: String,
    text: String,
    percent: Option<u8>,
    /// Buttons: what a click starts, and its label.
    actions: Vec<(Flow, &'static str)>,
    /// Technical output, behind "Log anzeigen".
    log: String,
    /// One line that goes away by itself.
    notice: String,
    /// Label of the hotkey that works right now; `status` fills it in.
    hotkey: Option<&'static str>,
    /// The folders that are searched, shown when nothing was found. Only `ready` fills them in.
    folders: Vec<String>,
}

/// What the buttons in the window can start.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Flow {
    Download,
    Folders,
    AddFolders,
    Reindex,
    Restart,
}

#[tauri::command]
fn run_flow(app: AppHandle, flow: Flow) {
    let run = match flow {
        Flow::Download => download_flow,
        Flow::Folders => pick_and_reindex_flow,
        Flow::AddFolders => add_folders_flow,
        Flow::Reindex => reindex_flow,
        Flow::Restart => restart_flow,
    };
    spawn_flow(&app, run);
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
    app.opener().open_path(strip_verbatim_prefix(&p).to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Shows a hit in Finder/Explorer, or in the Photos app when it lives in a Photos library.
#[tauri::command]
async fn reveal_path(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<(), String> {
    let p = checked_hit(&state.hits.lock().unwrap(), &path)?;
    #[cfg(target_os = "macos")]
    if let Some(uuid) = photos_uuid(&p) {
        if show_in_photos(uuid)? {
            return Ok(());
        }
    }
    app.opener().reveal_item_in_dir(strip_verbatim_prefix(&p)).map_err(|e| e.to_string())
}

/// The id of a photo inside an Apple Photos library: `….photoslibrary/originals/C/<UUID>[_n].heic`.
#[cfg(target_os = "macos")]
fn photos_uuid(path: &Path) -> Option<&str> {
    let in_library = path.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".photoslibrary"));
    let (uuid, rest) = path.file_stem()?.to_str()?.split_at_checked(36)?;
    let valid = uuid.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && uuid.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
    (in_library && valid && (rest.is_empty() || rest.starts_with('_'))).then_some(uuid)
}

/// `false` when Photos does not know the picture (another library is open); Finder then shows it.
#[cfg(target_os = "macos")]
fn show_in_photos(uuid: &str) -> Result<bool, String> {
    let mut cmd = Command::new("/usr/bin/osascript");
    for line in [
        "on run argv",
        "tell application \"Photos\"",
        "activate",
        "spotlight media item id (item 1 of argv)",
        "end tell",
        "end run",
    ] {
        cmd.arg("-e").arg(line);
    }
    let out = cmd.arg(format!("{uuid}/L0/001")).output().map_err(|e| e.to_string())?;
    if String::from_utf8_lossy(&out.stderr).contains("-1743") {
        return Err("photos".into());
    }
    Ok(out.status.success())
}

/// macOS: opens Quick Look, or closes it when it is open. Elsewhere: the picture as a `data:` URL
/// for the window's own preview, `None` for anything the window cannot draw itself.
#[tauri::command]
async fn preview_path(state: State<'_, AppState>, path: String) -> Result<Option<String>, String> {
    let p = checked_local_hit(&state, &path)?;
    if cfg!(target_os = "macos") {
        let mut open = state.preview.lock().unwrap();
        if !close_preview(&mut open) {
            let mut cmd = Command::new("/usr/bin/qlmanage");
            cmd.arg("-p").arg(&p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            *open = Some(cmd.spawn().map_err(|e| e.to_string())?);
        }
        return Ok(None);
    }
    picture_url(&p).map_err(|e| e.to_string())
}

/// Pulls the file of a hit out of the window, as the system's own file drag.
#[tauri::command]
async fn drag_path(window: WebviewWindow, state: State<'_, AppState>, path: String) -> Result<(), String> {
    let p = strip_verbatim_prefix(&checked_local_hit(&state, &path)?);
    let (tx, rx) = mpsc::channel();
    let w = window.clone();
    window.run_on_main_thread(move || drop(tx.send(drag::start(&w, &p)))).map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

/// Catches up on the hiding that was put off if the focus went elsewhere during the drag.
fn drag_ended(app: &AppHandle) {
    app.state::<AppState>().dragging.store(false, Ordering::SeqCst);
    if app.get_webview_window("main").is_some_and(|w| !w.is_focused().unwrap_or(true)) {
        on_focus_lost(app);
    }
}

/// `true` when a preview was still open.
fn close_preview(preview: &mut Option<Child>) -> bool {
    let Some(mut child) = preview.take() else { return false };
    let was_open = matches!(child.try_wait(), Ok(None));
    let _ = child.kill();
    let _ = child.wait();
    was_open
}

fn picture_url(path: &Path) -> std::io::Result<Option<String>> {
    const MAX_BYTES: u64 = 40 * 1024 * 1024;
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "jpeg",
        "png" | "webp" | "bmp" => &ext,
        // Drawn by Windows in a child process, so the window only ever gets a picture. A protected or
        // broken file has none; the window then shows the text it found.
        "pdf" => return Ok(render_pdf_first_page(path).ok().map(|png| data_url("png", &png))),
        _ => return Ok(None),
    };
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Ok(None);
    }
    Ok(Some(data_url(mime, &std::fs::read(path)?)))
}

fn data_url(mime: &str, picture: &[u8]) -> String {
    format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(picture))
}

/// What the empty search field shows. File names are private, so it is sealed like the index.
#[derive(Default, Serialize, Deserialize)]
struct Home {
    pins: Vec<SearchHitDto>,
    recent: Vec<SearchHitDto>,
}

fn home_file(paths: &RuntimePaths) -> PathBuf {
    paths.index_dir.join("home.json")
}

/// An error, not an empty list, when the file exists but does not open: the window then never
/// overwrites the pins in it.
#[tauri::command]
async fn load_home(state: State<'_, AppState>) -> Result<Home, String> {
    let file = home_file(&state.paths);
    if !file.is_file() {
        return Ok(Home::default());
    }
    let read = || -> anyhow::Result<Home> { Ok(serde_json::from_slice(&index_key()?.read_file(&file)?)?) };
    let home = read().map_err(|e| format!("{e:#}"))?;
    state.hits.lock().unwrap().extend(home.pins.iter().chain(&home.recent).map(|h| h.abs_path.clone()));
    Ok(home)
}

#[tauri::command]
async fn save_home(state: State<'_, AppState>, home: Home) -> Result<(), String> {
    index_key().and_then(|key| write_home(&state.paths, &key, &state.hits.lock().unwrap(), home)).map_err(|e| format!("{e:#}"))
}

/// Keeps only real hits: whatever is in the file may be opened after the next start.
fn write_home(paths: &RuntimePaths, key: &IndexKey, hits: &HashSet<String>, mut home: Home) -> anyhow::Result<()> {
    home.pins.retain(|h| hits.contains(&h.abs_path));
    home.recent.retain(|h| hits.contains(&h.abs_path));
    paths.ensure_private_index_dir()?;
    key.write_file(&home_file(paths), &serde_json::to_vec(&home)?)
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    // macOS gives the focus back to the previous program only when the whole app hides.
    #[cfg(target_os = "macos")]
    let _ = app.hide();
    #[cfg(not(target_os = "macos"))]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

/// The page reports the height of its content; the window is exactly as tall as the panel.
#[tauri::command]
fn fit_window(app: AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_size(LogicalSize::new(WIDTH, height.clamp(MIN_HEIGHT, MAX_HEIGHT)));
    }
}

fn toggle_window(app: &AppHandle) {
    match app.get_webview_window("main") {
        Some(w) if w.is_focused().unwrap_or(false) => hide_window(app.clone()),
        _ => show_window(app),
    }
}

/// Cuts the window content to the round shape. The active Liquid Glass draws its own shadow into the
/// corners, and macOS would then give the whole window a square edge.
#[cfg(target_os = "macos")]
fn round_corners(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use objc2::{msg_send, runtime::AnyObject};
    let window = window.ns_window()? as *mut AnyObject;
    // SAFETY: a live NSWindow, called on the main thread (from `setup`); messages to nil do nothing.
    unsafe {
        let view: *mut AnyObject = msg_send![window, contentView];
        let () = msg_send![view, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![view, layer];
        let () = msg_send![layer, setCornerRadius: RADIUS];
        let () = msg_send![layer, setMasksToBounds: true];
    }
    Ok(())
}

/// Centred in the upper third of the screen that has the mouse pointer.
fn show_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let screen = w.cursor_position().ok().and_then(|c| w.monitor_from_point(c.x, c.y).ok().flatten());
    if let Some(m) = screen {
        let (pos, size) = (m.position(), m.size());
        let x = pos.x + (size.width as i32 - (WIDTH * m.scale_factor()) as i32) / 2;
        let _ = w.set_position(PhysicalPosition::new(x, pos.y + size.height as i32 / 5));
    }
    #[cfg(target_os = "macos")]
    let _ = app.show();
    let _ = w.show();
    let _ = w.set_focus();
}

/// Like Spotlight, a click elsewhere puts the window away. Not while a dialog or the preview has the
/// focus, or a file is being dragged out.
fn on_focus_lost(app: &AppHandle) {
    let st = app.state::<AppState>();
    let previewing = matches!(st.preview.lock().unwrap().as_mut().map(Child::try_wait), Some(Ok(None)));
    if !st.dialog.load(Ordering::SeqCst) && !st.dragging.load(Ordering::SeqCst) && !previewing {
        hide_window(app.clone());
    }
}

/// Not private, so a plain file: the position in `HOTKEYS`.
fn hotkey_file(paths: &RuntimePaths) -> PathBuf {
    paths.index_dir.join("hotkey")
}

fn load_hotkey(paths: &RuntimePaths) -> usize {
    let saved = std::fs::read_to_string(hotkey_file(paths)).unwrap_or_default();
    HOTKEYS.iter().position(|(keys, _)| *keys == saved.trim()).unwrap_or(0)
}

fn save_hotkey(paths: &RuntimePaths, n: usize) {
    let _ = paths.ensure_private_index_dir();
    let _ = std::fs::write(hotkey_file(paths), HOTKEYS[n].0);
}

/// Switches to hotkey `n`. `false` when another program already owns it; the old one is gone then too,
/// so the menu never shows a key that does something else.
fn set_hotkey(app: &AppHandle, n: usize) -> bool {
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    let free = keys.register(HOTKEYS[n].0).is_ok();
    app.state::<AppState>().status.lock().unwrap().hotkey = free.then_some(HOTKEYS[n].1);
    push_status(app);
    free
}

/// The saved hotkey, or the first free one when another program has taken it. The user learns about
/// that at once: without the key the window would seem to be gone.
fn start_hotkey(app: &AppHandle) -> Option<usize> {
    let paths = &app.state::<AppState>().paths;
    let wanted = load_hotkey(paths);
    if set_hotkey(app, wanted) {
        return Some(wanted);
    }
    let other = (0..HOTKEYS.len()).filter(|n| *n != wanted).find(|n| set_hotkey(app, *n));
    let taken = HOTKEYS[wanted].1;
    let text = match other {
        Some(n) => {
            save_hotkey(paths, n);
            format!(
                "{taken} gehört schon einem anderen Programm. Lailaps öffnest du deshalb mit {}.\n\n\
                 Ändern kannst du das über das Symbol {TRAY} unter „Tastenkürzel“.",
                HOTKEYS[n].1
            )
        }
        None => format!("{taken} gehört schon einem anderen Programm. Lailaps öffnest du über das Symbol {TRAY}."),
    };
    let app = app.clone();
    std::thread::spawn(move || tell(&app, &text));
    other
}

/// Hits only, regular files only, no executable types. The extension is read from the resolved
/// path, so links and Windows' trailing-dot/space aliases (`a.exe.` opens `a.exe`) cannot hide one.
fn checked_hit(hits: &HashSet<String>, path: &str) -> Result<PathBuf, String> {
    if !hits.contains(path) {
        return Err("only search hits can be opened".into());
    }
    let real = std::fs::canonicalize(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => "moved".into(),
        ErrorKind::PermissionDenied => "denied".into(),
        _ => format!("{path}: {e}"),
    })?;
    let ext = real.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if BLOCKED_EXTENSIONS.contains(&ext.as_str()) {
        return Err("blocked".into());
    }
    if !real.is_file() {
        return Err("moved".into()); // something else has its place now
    }
    Ok(PathBuf::from(path))
}

/// A `checked_hit` whose content is on this computer. Unlike opening, a look or a drag must not
/// download the file from iCloud or OneDrive.
fn checked_local_hit(state: &AppState, path: &str) -> Result<PathBuf, String> {
    let p = checked_hit(&state.hits.lock().unwrap(), path)?;
    let source = default_provenance_reader().inspect(&p).map_err(|e| format!("{e:#}"))?;
    if source.cloud_state.is_cloud_stub() {
        return Err("cloud".into());
    }
    Ok(p)
}

fn ping(endpoint: &str) -> bool {
    tauri::async_runtime::block_on(send_request(endpoint, &IpcRequest::Ping)).is_ok()
}

/// `lailaps --root <root> <args>`: no shell, no console window.
fn cli(st: &AppState, args: &[OsString]) -> Command {
    let mut c = Command::new(&st.cli);
    c.arg("--root").arg(&st.paths.root_dir).args(args).env("NO_COLOR", "1"); // its output is read here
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

/// The error is the end of the log, for "Log anzeigen".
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
            return Err(format!("{}\n{code}", log_end(&std::fs::read_to_string(&log_path).unwrap_or_default())));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(log_end(&std::fs::read_to_string(&log_path).unwrap_or_default()))
}

fn log_end(log: &str) -> String {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}

/// Waits until the daemon has loaded its index; `false` when there is none it can use.
fn has_index(st: &AppState) -> bool {
    let request = IpcRequest::ListFolders { prefix: String::new(), limit: 1 };
    let answer = tauri::async_runtime::block_on(send_request(&st.paths.ipc_endpoint, &request));
    matches!(answer, Ok(IpcResponse::Folders { .. }))
}

/// Ends everything this app started. An aborted `build` leaves the old index in place, and an
/// aborted `setup` never leaves an unverified model behind (both swap in their result at the end).
fn shut_down(st: &AppState) {
    st.closing.store(true, Ordering::SeqCst);
    close_preview(&mut st.preview.lock().unwrap());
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

const READING: &str = "Schritt 1 von 3: Dateien lesen. Beim ersten Mal kann das bei vielen Dateien lange dauern.";
const DOWNLOADING: &str = "Einmaliger Download von huggingface.co";

/// The step and percentage an output line of `lailaps setup` or `build` stands for, `None` if it says
/// nothing new. `file` is the number of the file being downloaded.
fn progress(line: &str, file: &mut usize) -> Option<(&'static str, Option<u8>)> {
    // "250/1200 …"; no number before the first ones are done.
    let share = |rest: &str| {
        let (done, all) = rest.split(' ').next()?.split_once('/')?;
        let (done, all): (u64, u64) = (done.parse().ok()?, all.parse().ok()?);
        (done > 0).then(|| (done * 100 / all.max(1)).min(100) as u8)
    };
    if let Some((_, rest)) = line.split_once("text embeddings: ") {
        return Some(("Schritt 2 von 3: Texte auswerten", share(rest)));
    }
    if let Some((_, rest)) = line.split_once("photo embeddings: ") {
        return Some(("Schritt 3 von 3: Fotos auswerten", share(rest)));
    }
    let line = line.trim_start();
    let number = |s: &str| s.trim().parse::<usize>().ok();
    // "[ 3/9] [FETCH ] …", then "... 25% (…)"
    let part = match line.strip_prefix('[').and_then(|l| number(l.split_once('/')?.0)) {
        Some(n) => {
            *file = n;
            0
        }
        None => number(line.strip_prefix("... ")?.split_once('%')?.0)?,
    };
    let sizes: Vec<u64> = PINNED_ARTIFACTS.iter().map(|a| a.expected_size_bytes).collect();
    let before: u64 = sizes.iter().take(file.checked_sub(1)?).sum();
    let done = before + sizes.get(*file - 1)? * part as u64 / 100;
    Some((DOWNLOADING, Some((done * 100 / sizes.iter().sum::<u64>()) as u8)))
}

/// Runs `lailaps <args>` to completion and shows how far it is. Returns its last output line, or the
/// end of its output if it failed.
fn run_job(app: &AppHandle, title: &str, first_step: &str, args: &[OsString]) -> Result<String, String> {
    let st = app.state::<AppState>();
    let show = |text: &str, percent| {
        status(app, Status { state: Phase::Working, title: title.into(), text: text.into(), percent, ..Status::default() })
    };
    show(first_step, None);
    spawn_into(&st, &st.job, cli(&st, args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    let pipes = st.job.lock().unwrap().as_mut().and_then(|c| c.stdout.take().zip(c.stderr.take()));
    let Some((stdout, mut stderr)) = pipes else { return Err(String::new()) };
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let (mut out, mut file) = (Vec::new(), 0);
    for line in BufReader::new(stdout).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
        if let Some((text, percent)) = progress(&line, &mut file) {
            show(text, percent);
        }
        out.push(line);
    }
    let Some(mut child) = st.job.lock().unwrap().take() else { return Err(String::new()) };
    let code = child.wait().map_err(|e| e.to_string())?;
    let err = err_reader.join().unwrap_or_default();
    if code.success() {
        return Ok(out.pop().unwrap_or_default());
    }
    Err(log_end(&format!("{}\n{err}\n{code}", out.join("\n"))))
}

/// Shows `new` in the window until the next status.
fn status(app: &AppHandle, new: Status) {
    {
        let st = app.state::<AppState>();
        let mut now = st.status.lock().unwrap();
        *now = Status { hotkey: now.hotkey, ..new };
    }
    push_status(app);
}

fn ready(app: &AppHandle, notice: String) {
    let folders = load_folders(&app.state::<AppState>().paths);
    let folders = folders.iter().map(|f| f.to_string_lossy().into_owned()).collect();
    status(app, Status { state: Phase::Ready, notice, folders, ..Status::default() });
}

fn failed(app: &AppHandle, title: &str, text: &str, log: String, actions: Vec<(Flow, &'static str)>) {
    status(app, Status { state: Phase::Failed, title: title.into(), text: text.into(), log, actions, ..Status::default() });
}

fn push_status(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let status = serde_json::json!(*app.state::<AppState>().status.lock().unwrap());
        let _ = w.eval(format!("window.showStatus?.({status})"));
    }
}

/// Runs a blocking native dialog without the window hiding behind it.
fn dialog<T>(app: &AppHandle, show: impl FnOnce() -> T) -> T {
    let open = &app.state::<AppState>().dialog;
    open.store(true, Ordering::SeqCst);
    let answer = show();
    open.store(false, Ordering::SeqCst);
    answer
}

fn tell(app: &AppHandle, text: &str) {
    dialog(app, || app.dialog().message(text).title(TITLE).blocking_show());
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

/// `false` while files for the search are missing; the window then offers the download. That is the one
/// networked step, so it never starts without a click.
fn models_ready(app: &AppHandle) -> bool {
    let root = &app.state::<AppState>().paths.root_dir;
    let (missing, bytes) = missing_models(root);
    if bytes == 0 {
        return !missing || download(app); // at most the place names from the installer, no internet needed
    }
    status(
        app,
        Status {
            state: Phase::Todo,
            title: format!("Einmalig {} herunterladen", download_size(bytes)),
            text: format!(
                "Damit die Suche Texte und Fotos versteht, lädt Lailaps Dateien von huggingface.co nach {}. \
                 Danach arbeitet alles ohne Internet, und deine Dateien verlassen diesen Computer nie.",
                root.display()
            ),
            actions: vec![(Flow::Download, "Jetzt herunterladen")],
            ..Status::default()
        },
    );
    false
}

fn download_size(bytes: u64) -> String {
    if bytes < 100_000_000 {
        return format!("{} MB", bytes.div_ceil(1_000_000));
    }
    format!("{:.1} GB", bytes as f64 / 1e9).replace('.', ",")
}

fn download(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    // `setup` unpacks the GeoNames table from <root>/assets; the installer ships it as a resource.
    let gz = st.paths.root_dir.join(GEONAMES_GZ);
    if !gz.exists() {
        if let Ok(res) = app.path().resource_dir() {
            let src = res.join("geonames/cities15000_enriched.tsv.gz");
            let _ = std::fs::create_dir_all(gz.parent().unwrap());
            let _ = std::fs::copy(src, &gz);
        }
    }
    let Err(log) = run_job(app, "Lailaps macht sich startklar", DOWNLOADING, &["setup".into()]) else { return true };
    failed(
        app,
        "Der Download hat nicht geklappt",
        "Prüfe die Internetverbindung und den freien Speicherplatz. Fertig geladene Dateien bleiben erhalten.",
        log,
        vec![(Flow::Download, "Erneut versuchen")],
    );
    false
}

/// The chosen folders, for "Ordner neu lesen". Folder names are private, so the file is sealed like the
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

/// Both lists as one, without a folder that already lies inside another one.
fn merge_folders(mut all: Vec<PathBuf>, picked: Vec<PathBuf>) -> Vec<PathBuf> {
    all.extend(picked);
    all.sort(); // a folder comes right before everything inside it
    all.dedup_by(|inner, outer| inner.starts_with(outer));
    all
}

fn pick_folders(app: &AppHandle) -> Option<Vec<PathBuf>> {
    let picked = dialog(app, || app.dialog().file().set_title("Ordner zum Durchsuchen wählen").blocking_pick_folders());
    show_window(app); // the dialog took the focus
    let picked = picked?;
    let folders: Vec<PathBuf> = picked.into_iter().filter_map(|p| p.into_path().ok()).collect();
    (!folders.is_empty()).then_some(folders)
}

/// What to say after a build, from the last line it printed.
fn built_text(hotkey: Option<&str>, last_line: &str) -> String {
    let mut text = "Lailaps ist bereit.".to_string();
    if let Some(keys) = hotkey {
        text += &format!(" Mit {keys} jederzeit öffnen.");
    }
    match last_line.strip_prefix(OCR_FAILED_PREFIX).and_then(|rest| rest.split(' ').next()) {
        Some("1") => text += " Bei 1 Bild oder PDF ließ sich der Text nicht lesen.",
        Some(n) => text += &format!(" Bei {n} Bildern oder PDFs ließ sich der Text nicht lesen."),
        None => {}
    }
    text
}

fn reindex(app: &AppHandle, folders: &[PathBuf]) {
    let st = app.state::<AppState>();
    if !models_ready(app) {
        return;
    }
    // A daemon loads the index once at its start, and daemon plus build together need ~2.7 GB RAM,
    // so ours stops for the build. Someone else's would keep answering from the old index.
    if st.daemon.lock().unwrap().is_none() && ping(&st.paths.ipc_endpoint) {
        return failed(
            app,
            "Lailaps läuft schon an anderer Stelle",
            "Beende das andere Lailaps, zum Beispiel in einem Terminal, und versuche es noch einmal.",
            String::new(),
            vec![(Flow::Reindex, "Erneut versuchen")],
        );
    }
    stop_own_daemon(&st);
    let mut args: Vec<OsString> = vec!["build".into(), "--roots".into()];
    args.extend(folders.iter().map(|f| f.clone().into_os_string()));
    let built = run_job(app, "Lailaps liest deine Dateien", READING, &args);
    let started = start_daemon(app);
    match (built, started) {
        (Ok(last), Ok(())) if has_index(&st) => {
            let hotkey = st.status.lock().unwrap().hotkey;
            ready(app, built_text(hotkey, &last));
        }
        (Ok(_), Ok(())) => not_started(app, String::new()),
        (Ok(_), Err(log)) => not_started(app, log),
        (Err(log), _) => failed(
            app,
            "Die Ordner konnten nicht gelesen werden",
            "Prüfe, ob es sie noch gibt, und versuche es noch einmal. Was schon durchsuchbar war, findest du weiterhin.",
            log,
            vec![(Flow::Reindex, "Erneut versuchen"), (Flow::Folders, "Andere Ordner wählen")],
        ),
    }
}

fn not_started(app: &AppHandle, log: String) {
    failed(
        app,
        "Die Suche konnte nicht starten",
        "Versuche es noch einmal. Hilft das nicht, starte den Computer neu.",
        log,
        vec![(Flow::Restart, "Erneut versuchen")],
    );
}

/// Runs a menu or startup flow off the main thread (dialogs block), one at a time.
fn spawn_flow(app: &AppHandle, flow: fn(&AppHandle)) {
    let app = app.clone();
    std::thread::spawn(move || {
        if app.state::<AppState>().busy.swap(true, Ordering::SeqCst) {
            return tell(&app, "Lailaps ist noch beschäftigt. Warte bitte, bis das fertig ist.");
        }
        flow(&app);
        app.state::<AppState>().busy.store(false, Ordering::SeqCst);
    });
}

/// Goes as far as it can towards a working search and leaves the next step to the window.
fn startup_flow(app: &AppHandle) {
    let st = app.state::<AppState>();
    if !ping(&st.paths.ipc_endpoint) && !models_ready(app) {
        return;
    }
    if let Err(log) = start_daemon(app) {
        return not_started(app, log);
    }
    if has_index(&st) {
        return ready(app, String::new());
    }
    let folders = load_folders(&st.paths);
    if !folders.is_empty() {
        return reindex(app, &folders); // the first reading was cut short, or the index is unusable
    }
    status(
        app,
        Status {
            state: Phase::Todo,
            title: "Noch keine Ordner ausgewählt".into(),
            text: "Wähle die Ordner, die Lailaps durchsuchen soll, zum Beispiel Dokumente und Bilder. \
                   Deine Dateien werden nur gelesen, nie verändert."
                .into(),
            actions: vec![(Flow::Folders, "Ordner wählen")],
            ..Status::default()
        },
    );
}

fn download_flow(app: &AppHandle) {
    if download(app) {
        startup_flow(app);
    }
}

fn restart_flow(app: &AppHandle) {
    status(app, Status::default());
    stop_own_daemon(&app.state::<AppState>());
    startup_flow(app);
}

fn pick_and_reindex_flow(app: &AppHandle) {
    pick_and_reindex(app, Vec::new());
}

fn add_folders_flow(app: &AppHandle) {
    pick_and_reindex(app, load_folders(&app.state::<AppState>().paths));
}

fn pick_and_reindex(app: &AppHandle, keep: Vec<PathBuf>) {
    if let Some(picked) = pick_folders(app) {
        let folders = merge_folders(keep, picked);
        let saved = index_key().and_then(|k| save_folders(&app.state::<AppState>().paths, &k, &folders));
        if saved.is_err() {
            tell(app, "Lailaps konnte sich die Ordner nicht merken. Beim nächsten Mal musst du sie noch einmal wählen.");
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
    startup_flow(app);
    if app.state::<AppState>().status.lock().unwrap().state != Phase::Ready {
        return;
    }
    ready(app, "Es ist schon alles heruntergeladen.".into());
}

fn main() {
    let paths = RuntimePaths::discover_default();
    let cli = std::env::current_exe()
        .expect("current exe")
        .with_file_name(format!("lailaps{}", std::env::consts::EXE_SUFFIX));
    let state = AppState {
        paths,
        cli,
        daemon: Mutex::new(None),
        job: Mutex::new(None),
        closing: AtomicBool::new(false),
        hits: Mutex::new(HashSet::new()),
        busy: AtomicBool::new(false),
        preview: Mutex::new(None),
        dialog: AtomicBool::new(false),
        dragging: AtomicBool::new(false),
        status: Mutex::new(Status::default()),
    };

    let builder = tauri::Builder::default();
    // First plugin on purpose: a second start only shows the window of the first. macOS does that itself.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        toggle_window(app);
                    }
                })
                .build(),
        )
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            ipc, open_path, reveal_path, preview_path, drag_path, load_home, save_home, hide_window, fit_window,
            run_flow
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory); // no Dock icon, like Spotlight
            // macOS needs the standard menu: without it ⌘V and ⌘C do nothing in the search field.
            #[cfg(target_os = "macos")]
            app.set_menu(Menu::default(app.handle())?)?;

            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(TITLE)
                .inner_size(WIDTH, MIN_HEIGHT)
                .visible(false)
                .decorations(false)
                .resizable(false)
                .skip_taskbar(true)
                .visible_on_all_workspaces(true)
                .transparent(true)
                .effects(
                    EffectsBuilder::new()
                        .effects([
                            Effect::LiquidGlassRegular, // macOS 26 and newer
                            Effect::Popover,            // older macOS
                            Effect::Acrylic,            // Windows
                        ])
                        .state(EffectState::Active)
                        .radius(RADIUS)
                        .build(),
                )
                // Only the bundled UI; any other URL (a link, a redirect) is refused.
                .on_navigation(|url| url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost"))
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .on_page_load(|w, _| push_status(w.app_handle()))
                .build()?;
            #[cfg(target_os = "macos")]
            round_corners(&window)?;
            let handle = app.handle().clone();
            window.on_window_event(move |ev| match ev {
                WindowEvent::Focused(false) => on_focus_lost(&handle),
                // Alt+F4 or ⌘W: put away, not ended. "Beenden" is in the tray menu.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_window(handle.clone());
                }
                _ => {}
            });

            let active = start_hotkey(app.handle());
            let hotkeys: Vec<CheckMenuItem<_>> = HOTKEYS
                .iter()
                .enumerate()
                .map(|(n, (keys, label))| CheckMenuItem::with_id(app, *keys, *label, true, active == Some(n), None::<&str>))
                .collect::<Result<_, _>>()?;
            let hotkey_menu = Submenu::new(app, "Tastenkürzel", true)?;
            for item in &hotkeys {
                hotkey_menu.append(item)?;
            }
            let login = CheckMenuItem::with_id(app, "login", "Bei der Anmeldung starten", true, autostart::is_on(), None::<&str>)?;
            let login_shown = login.clone();
            let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
            let menu = Menu::with_items(
                app,
                &[
                    &item("show", "Suche öffnen")?,
                    &hotkey_menu,
                    &login,
                    &PredefinedMenuItem::separator(app)?,
                    &item("pick", "Ordner wählen …")?,
                    &item("reindex", "Ordner neu lesen")?,
                    &item("setup", "Fehlende Dateien herunterladen …")?,
                    &PredefinedMenuItem::separator(app)?,
                    &item("quit", "Beenden")?,
                ],
            )?;
            // macOS colours a template image to fit the menu bar. Windows does not, so there the blue
            // tile keeps the icon visible on light and dark taskbars.
            #[cfg(target_os = "macos")]
            let icon = tauri::include_image!("icons/tray.png");
            #[cfg(not(target_os = "macos"))]
            let icon = tauri::include_image!("icons/icon.png");
            TrayIconBuilder::new()
                .icon_templated(icon)
                .tooltip(TITLE)
                .menu(&menu)
                // The pointer reaches the icon before the menu opens: show what the system says now.
                .on_tray_icon_event(move |_, ev| {
                    if matches!(ev, TrayIconEvent::Enter { .. } | TrayIconEvent::Click { .. }) {
                        let _ = login_shown.set_checked(autostart::is_on());
                    }
                })
                .on_menu_event(move |app, ev| match ev.id().as_ref() {
                    "show" => show_window(app),
                    "pick" => spawn_flow(app, pick_and_reindex_flow),
                    "reindex" => {
                        show_window(app); // the progress is there
                        spawn_flow(app, reindex_flow);
                    }
                    "setup" => {
                        show_window(app);
                        spawn_flow(app, setup_flow);
                    }
                    "login" => {
                        // The click has already turned the check mark over: that is what the user wants.
                        let result = autostart::set(login.is_checked().unwrap_or(false));
                        let _ = login.set_checked(autostart::is_on());
                        if let Err(e) = result {
                            let app = app.clone();
                            std::thread::spawn(move || tell(&app, &e));
                        }
                    }
                    "quit" => app.exit(0),
                    keys => {
                        let Some(n) = HOTKEYS.iter().position(|(k, _)| *k == keys) else { return };
                        let ok = set_hotkey(app, n);
                        for (i, item) in hotkeys.iter().enumerate() {
                            let _ = item.set_checked(ok && i == n);
                        }
                        if ok {
                            save_hotkey(&app.state::<AppState>().paths, n);
                        } else {
                            let app = app.clone();
                            std::thread::spawn(move || {
                                tell(&app, "Dieses Tastenkürzel gehört schon einem anderen Programm. Wähle bitte ein anderes.")
                            });
                        }
                    }
                })
                .build(app)?;

            // At login it waits for its hotkey.
            if !autostart::started_at_login() {
                show_window(app.handle());
            }
            spawn_flow(app.handle(), startup_flow);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the Tauri app")
        .run(|app, ev| match ev {
            RunEvent::Exit => shut_down(&app.state::<AppState>()),
            // Opened again in Finder or Launchpad while it is running.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show_window(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_after_a_build_counts_failed_text_recognition() {
        let line = |n| format!("{OCR_FAILED_PREFIX}{n} image(s)/PDF(s): …");
        assert_eq!(built_text(Some("⌥ Leertaste"), "Done in 3 s: 12 files"), "Lailaps ist bereit. Mit ⌥ Leertaste jederzeit öffnen.");
        assert!(built_text(None, &line(1)).starts_with("Lailaps ist bereit. Bei 1 Bild oder PDF"));
        assert!(built_text(None, &line(17)).contains("Bei 17 Bildern oder PDFs"));
    }

    #[test]
    fn download_size_is_never_zero() {
        assert_eq!(download_size(1_143_000_000), "1,1 GB");
        assert_eq!(download_size(34_363_474), "35 MB");
        assert_eq!(download_size(435), "1 MB");
    }

    /// The lines are printed in `lailaps-cli/src/setup.rs` and `lailaps-ingest`.
    #[test]
    fn program_output_becomes_a_step_and_a_percentage() {
        let mut file = 0;
        let mut percent = |line: &str| progress(line, &mut file).map(|(_, p)| p);
        assert_eq!(percent("Indexing 1 folder(s) – 100 % local; this can take a while"), None);
        assert_eq!(percent("2026-12-31T10:00:00Z  INFO text embeddings: 0/900 chunks (12 docs)"), Some(None));
        assert_eq!(percent("2026-12-31T10:00:00Z  INFO text embeddings: 250/1000 chunks (12 docs)"), Some(Some(25)));
        assert_eq!(percent("2026-12-31T10:00:00Z  INFO photo embeddings: 500/1000"), Some(Some(50)));
        assert_eq!(percent("           ...  25% (1.0 / 4.0 MiB @ 1.0 MiB/s)"), None, "no file started");
        assert_eq!(percent("  [ 1/9] [CACHED] siglip2-config             (0.00 MiB, sha256=e43a9f7692d3…)"), Some(Some(0)));
        let start = percent("  [ 8/9] [FETCH ] qwen3-embedding            (609.54 MiB)").unwrap().unwrap();
        let half = percent("           ...  50% (304.8 / 609.5 MiB @ 11.2 MiB/s)").unwrap().unwrap();
        assert!(0 < start && start < half && half < 100, "{start} {half}");
        assert_eq!(percent("           [PIN OK] qwen3-embedding  sha256=0123456789abcdef… (54.1s)"), None);
        assert_eq!(percent("  [99/99] [FETCH ] unknown"), None);
    }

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
        assert_eq!(checked_hit(&hits, &s(&exe)).unwrap_err(), "blocked");
        assert!(checked_hit(&hits, &s(&other)).is_err(), "not a hit");
        assert!(checked_hit(&hits, &s(dir.path())).is_err(), "not a regular file");
        std::fs::remove_file(&doc).unwrap();
        assert_eq!(checked_hit(&hits, &s(&doc)).unwrap_err(), "moved");
    }

    /// The window then shows the text snippet, not an error.
    #[test]
    fn broken_pdf_has_no_picture() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("kaputt.pdf");
        std::fs::write(&pdf, "%PDF-1.4 not a pdf").unwrap();
        assert_eq!(picture_url(&pdf).unwrap(), None);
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

    #[test]
    fn added_folders_join_the_chosen_ones() {
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let merged = merge_folders(paths(&["/x/Fotos", "/x/Dokumente/Uni"]), paths(&["/x/Dokumente", "/x/Fotos", "/x/Fotos alt"]));
        assert_eq!(merged, paths(&["/x/Dokumente", "/x/Fotos", "/x/Fotos alt"]));
    }

    #[test]
    fn home_is_sealed_and_keeps_only_real_hits() {
        let dir = tempfile::tempdir().unwrap();
        let paths = RuntimePaths::from_root(dir.path());
        let key = IndexKey::ephemeral().unwrap();
        let hit = |p: &str| -> SearchHitDto {
            serde_json::from_value(serde_json::json!({
                "abs_path": p, "filename": "x", "score": 1.0, "badge": "PDF", "snippet": null
            }))
            .unwrap()
        };
        let hits: HashSet<String> = ["/x/Geheim.pdf".to_string()].into_iter().collect();
        let home = Home { pins: vec![hit("/x/Geheim.pdf"), hit("/etc/passwd")], recent: vec![hit("/etc/hosts")] };
        write_home(&paths, &key, &hits, home).unwrap();
        let disk = std::fs::read(home_file(&paths)).unwrap();
        assert!(!disk.windows(6).any(|w| w == b"Geheim"));
        let back: Home = serde_json::from_slice(&key.read_file(&home_file(&paths)).unwrap()).unwrap();
        let pins: Vec<_> = back.pins.iter().map(|h| h.abs_path.as_str()).collect();
        assert_eq!((pins, back.recent.len()), (vec!["/x/Geheim.pdf"], 0));
    }

    #[test]
    fn the_window_draws_pictures_itself_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, b"abc").unwrap();
            p
        };
        assert_eq!(picture_url(&file("a.JPG")).unwrap().unwrap(), "data:image/jpeg;base64,YWJj");
        assert_eq!(picture_url(&file("a.pdf")).unwrap(), None);
        assert_eq!(picture_url(&file("a.svg")).unwrap(), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_photos_library_files_have_a_photos_id() {
        const ID: &str = "0A1B2C3D-0000-4000-8000-0123456789AB";
        let id = |p: String| photos_uuid(Path::new(&p)).map(str::to_owned);
        let lib = "/x/Photos Library.photoslibrary/originals/C";
        assert_eq!(id(format!("{lib}/{ID}.heic")).as_deref(), Some(ID));
        assert_eq!(id(format!("{lib}/{ID}_3.mov")).as_deref(), Some(ID));
        assert_eq!(id(format!("/x/Fotos/{ID}.heic")), None);
        assert_eq!(id(format!("{lib}/0A1B2C3D-0000-4000-8000-0123456789\"B.heic")), None);
        assert_eq!(id(format!("{lib}/IMG_1.heic")), None);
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

    /// An error instead of a hang when Windows answers with a message box.
    #[cfg(windows)]
    fn within_30s(f: impl FnOnce() -> Result<(), String> + Send + 'static) -> Result<(), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(f()));
        rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| Err("no answer within 30 s (a message box?)".into()))
    }

    /// A file in a folder with an umlaut and spaces, as the `\\?\` path the daemon's hits carry (FEL-239).
    #[cfg(windows)]
    fn canonicalized_hit(root: &Path, name: &str) -> PathBuf {
        let dir = root.join("Fotos Größe Übersicht");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(name), b"x").unwrap();
        let real = std::fs::canonicalize(dir.join(name)).unwrap();
        assert!(real.to_string_lossy().starts_with(r"\\?\"), "test premise");
        real
    }

    /// Opens through a throwaway file type (HKCU, removed again) whose program notes the path it got.
    #[cfg(windows)]
    #[test]
    fn canonicalized_hit_opens() {
        const KEYS: [&str; 2] = [r"HKCU\Software\Classes\.lailapstest", r"HKCU\Software\Classes\lailapstest"];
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
        set(KEYS[0], "lailapstest");
        set(
            &format!(r"{}\shell\open\command", KEYS[1]),
            &format!(r#"cmd.exe /d /c echo "%1">"{}""#, marker.display()),
        );
        let real = canonicalized_hit(dir.path(), "scan 1.lailapstest");
        // The raw path is only logged: it shows whether the app needs `strip_verbatim_prefix` at all.
        let [stripped, _raw] = [strip_verbatim_prefix(&real), real].map(|path| {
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
            result.is_ok() && got.is_ok_and(|g| g.contains("scan 1.lailapstest"))
        });
        assert!(stripped);
    }

    #[cfg(windows)]
    #[test]
    fn canonicalized_hit_is_revealed() {
        let dir = tempfile::tempdir().unwrap();
        let real = canonicalized_hit(dir.path(), "scan 1.txt");
        let plain = strip_verbatim_prefix(&real);
        // Network drive form, via the C$ admin share (needs an administrator, which the CI runner is).
        let share = PathBuf::from(format!(r"\\localhost\{}", plain.to_string_lossy().replacen(':', "$", 1)));
        let real_share = std::fs::canonicalize(&share).expect("admin share C$ reachable");
        // The raw paths are only logged, as in `canonicalized_hit_opens`.
        let paths = [plain, strip_verbatim_prefix(&real_share), real, real_share];
        let [local, network, _raw_local, _raw_network] = paths.map(|path| {
            let p = path.clone();
            let result = within_30s(move || tauri_plugin_opener::reveal_item_in_dir(p).map_err(|e| e.to_string()));
            println!("reveal {}: {result:?}", path.display());
            result.is_ok()
        });
        assert_eq!([local, network], [true, true], "[local, network]");
    }
}
