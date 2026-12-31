fn main() {
    // App manifest: the window may call exactly these commands (granted in capabilities/main.json).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "ipc", "open_path", "reveal_path", "preview_path", "drag_path", "load_home", "save_home", "hide_window",
            "fit_window", "run_flow",
        ]),
    ))
    .expect("tauri build script failed");
}
