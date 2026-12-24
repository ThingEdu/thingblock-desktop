#[path = "src/pair.rs"]
mod pair;

/// Every command the webviews may call. Listing them makes them subject to the capability files,
/// so each window gets only its own (`capabilities/home.json`, `capabilities/editor.json`).
const COMMANDS: &[&str] = &[
    "close_editor_for_sign_out",
    "cloud_save",
    "cloud_state",
    "cloud_take_open",
    "confirm_dialog",
    "devices_control",
    "devices_delete",
    "devices_rename",
    "devices_rename_channel",
    "devices_rooms",
    "devices_set_brightness",
    "devices_set_room",
    "devices_list",
    "devices_pair_cancel",
    "devices_pair_finish",
    "devices_pair_hubs",
    "devices_pair_scan",
    "devices_pair_select",
    "devices_pair_start",
    "devices_program",
    "devices_refresh",
    "devices_set_location",
    "devices_sign_in",
    "devices_state",
    "editor_close_answer",
    "editor_devices_control",
    "editor_devices_snapshot",
    "editor_devices_stop",
    "editor_devices_take_intent",
    "editor_is_open",
    "home_language",
    "identity_cancel",
    "identity_complete_password_change",
    "identity_forgot",
    "identity_login",
    "identity_logout",
    "identity_open_web",
    "identity_resend_code",
    "identity_restore_skip",
    "identity_reset",
    "identity_state",
    "identity_verify_email",
    "notebook_open",
    "open_editor",
    "pick_open_path",
    "pick_save_path",
    "projects_delete",
    "projects_download",
    "projects_list",
    "projects_cancel_open",
    "projects_open",
    "projects_rename",
    "read_project_file",
    "remote_stopped",
    "set_window_title",
    "shell_capabilities",
    "identity_server_reachable",
    "show_home_window",
    "write_project_file",
];

fn main() {
    for var in ["THINGEDU_PROFILE", "THINGEDU_API_BASE", "THINGEDU_WEB_BASE"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    let env = |k: &str| std::env::var(k).ok();
    match pair::resolve_pair(
        env("THINGEDU_PROFILE").as_deref(),
        env("THINGEDU_API_BASE").as_deref(),
        env("THINGEDU_WEB_BASE").as_deref(),
    ) {
        Ok((api, web, pair)) => {
            if let (Some(api), Some(web)) = (api, web) {
                println!("cargo:rustc-env=THINGEDU_API_BASE={api}");
                println!("cargo:rustc-env=THINGEDU_WEB_BASE={web}");
            }
            if let Some(pair) = pair {
                println!("cargo:rustc-env=THINGEDU_PAIR={pair}");
            }
            // A device service staged into the resources must belong to this pair.
            let staged = std::path::Path::new("resources/device-service/MANIFEST.sha256");
            println!("cargo:rerun-if-changed={}", staged.display());
            if let Ok(text) = std::fs::read_to_string(staged) {
                if let Err(message) = pair::check_staged(pair, &text) {
                    panic!("{message}");
                }
            }
        }
        Err(message) => panic!("{message}"),
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
