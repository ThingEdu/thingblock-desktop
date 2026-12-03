/// Every command the webviews may call. Listing them makes them subject to the capability files,
/// so each window gets only its own (`capabilities/home.json`, `capabilities/editor.json`).
const COMMANDS: &[&str] = &[
    "confirm_dialog",
    "editor_close_answer",
    "open_editor",
    "pick_open_path",
    "pick_save_path",
    "read_project_file",
    "set_window_title",
    "write_project_file",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
