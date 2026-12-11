/// Every command the webviews may call. Listing them makes them subject to the capability files,
/// so each window gets only its own (`capabilities/home.json`, `capabilities/editor.json`).
const COMMANDS: &[&str] = &[
    "close_editor_for_sign_out",
    "confirm_dialog",
    "editor_close_answer",
    "editor_is_open",
    "identity_cancel",
    "identity_complete_password_change",
    "identity_forgot",
    "identity_login",
    "identity_logout",
    "identity_open_web",
    "identity_resend_code",
    "identity_reset",
    "identity_state",
    "identity_verify_email",
    "notebook_open",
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
