fn main() {
    // App manifest: the window may call exactly these three commands (granted in capabilities/main.json).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&["ipc", "open_path", "reveal_path"]),
    ))
    .expect("tauri build script failed");
}
