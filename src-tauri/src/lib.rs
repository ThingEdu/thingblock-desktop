use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::path::BaseDirectory;
use tauri::{Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;

mod confirm_dialog;
mod device_service;
mod editor_intent;
mod identity;
mod language_menu;
mod link_launcher;
mod navigation;
mod notebook;
mod pair;
mod project_file;
mod projects;
mod quiet_plugin;
mod remote_stop;
#[cfg(target_os = "macos")]
mod terminate_guard;
mod unsaved_question;
mod windows;

/// WS port the bundled `thingblock-link` sidecar listens on. Contract with the
/// editor, which connects to `ws://localhost:<this>` — keep both sides in lockstep.
const LINK_WS_PORT: u16 = 3030;

/// How long to wait for the sidecar to exit after a graceful shutdown request
/// before force-killing it, so a hung sidecar can never block the app from closing.
const SIDECAR_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Tracks the sidecar's lifecycle so the app can request a graceful shutdown (and
/// fall back to a hard kill) when the window closes.
#[derive(Default)]
struct LinkSidecarState {
    child: Mutex<Option<CommandChild>>,
    exited_rx: Mutex<Option<tauri::async_runtime::Receiver<()>>>,
    /// Set once the shutdown sequence has started: the exit it ends with must not be
    /// mistaken for a fresh user request to quit.
    closing: AtomicBool,
    /// Set while a quit is being decided (the editor may still ask about unsaved work), so the
    /// editor window going away does not bring the home window back for a moment.
    quitting: AtomicBool,
    /// Automatic restarts of the sidecar since it last ran healthily (see `link_launcher`).
    restarts_in_a_row: AtomicU32,
}

/// Everything needed to start the sidecar, kept so it can be started again if it dies.
#[derive(Clone)]
struct LinkLaunch {
    resource_root: PathBuf,
    arduino_cli: PathBuf,
    config_dir: PathBuf,
}

const LINK_STOPPED_MESSAGE: &str = "Bộ nạp robot của ThingBlock đã dừng và không khởi động lại được. Bạn vẫn dùng được trình kéo thả, nhưng chưa nạp được cho robot. Hãy đóng ThingEdu rồi mở lại.";

/// Every command of the webviews; which window may call which is in `capabilities/`. The device
/// command of the programming window is answered here, as it arrives (see `control_from_editor`).
fn invoke_handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    let commands: Box<dyn Fn(tauri::ipc::Invoke) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            project_file::pick_save_path,
            project_file::pick_open_path,
            project_file::write_project_file,
            project_file::read_project_file,
            project_file::set_window_title,
            confirm_dialog::confirm_dialog,
            windows::open_editor,
            windows::home_language,
            windows::show_home_window,
            unsaved_question::editor_close_answer,
            windows::editor_is_open,
            windows::close_editor_for_sign_out,
            identity::commands::identity_state,
            identity::commands::identity_login,
            identity::commands::identity_verify_email,
            identity::commands::identity_resend_code,
            identity::commands::identity_forgot,
            identity::commands::identity_reset,
            identity::commands::identity_complete_password_change,
            identity::commands::identity_logout,
            identity::commands::identity_restore_skip,
            identity::commands::identity_cancel,
            identity::commands::identity_open_web,
            notebook::notebook_open,
            identity::commands::shell_capabilities,
            identity::commands::identity_server_reachable,
            device_service::commands::devices_state,
            device_service::commands::devices_list,
            device_service::commands::devices_control,
            device_service::commands::devices_set_location,
            device_service::commands::devices_refresh,
            device_service::commands::devices_sign_in,
            device_service::pairing::devices_pair_cancel,
            device_service::pairing::devices_pair_finish,
            device_service::pairing::devices_pair_hubs,
            device_service::pairing::devices_pair_scan,
            device_service::pairing::devices_pair_select,
            device_service::pairing::devices_pair_start,
            device_service::admin::devices_delete,
            device_service::admin::devices_rename,
            device_service::admin::devices_rename_channel,
            device_service::admin::devices_rooms,
            device_service::admin::devices_set_brightness,
            device_service::admin::devices_set_room,
            remote_stop::remote_stopped,
            device_service::commands::devices_program,
            device_service::commands::editor_devices_snapshot,
            device_service::commands::editor_devices_stop,
            device_service::commands::editor_devices_take_intent,
            projects::commands::cloud_state,
            projects::commands::cloud_save,
            projects::commands::cloud_take_open,
            projects::commands::projects_list,
            projects::commands::projects_rename,
            projects::commands::projects_delete,
            projects::commands::projects_download,
            projects::commands::projects_cancel_open,
            projects::commands::projects_open
        ]);
    move |invoke| {
        if invoke.message.command() == device_service::commands::EDITOR_CONTROL {
            device_service::commands::control_from_editor(invoke)
        } else {
            commands(invoke)
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second copy of the app has to reach this callback before anything
        // else starts (the sidecar owns port 3030, so two copies would fight for it).
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            windows::bring_forward(app);
        }))
        .plugin(
            // Without the plugin's click handler a link that leaves the page is a new window, which
            // `on_new_window` sends to the browser; the handler's own command is granted to nobody.
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        // Used from Rust for the link sidecar only; its page script is left out (`quiet_plugin`).
        .plugin(quiet_plugin::Quiet(tauri_plugin_shell::init()))
        .plugin(tauri_plugin_dialog::init())
        .manage(LinkSidecarState::default())
        .manage(project_file::ProjectFileState::default())
        .manage(unsaved_question::Questions::default())
        .manage(remote_stop::RemoteStopState::default())
        .manage(editor_intent::IntentSlot::default())
        .manage(windows::EditorOwner::default())
        .manage(device_service::editor::EditorDevices::default())
        .invoke_handler(invoke_handler())
        // A home page that loads anew has no screen for an addition it had started.
        .on_page_load(|webview, payload| {
            if webview.label() == windows::HOME
                && payload.event() == tauri::webview::PageLoadEvent::Started
            {
                if let Some(devices) = webview.try_state::<device_service::commands::DeviceState>()
                {
                    let service = devices.service.clone();
                    tauri::async_runtime::spawn(async move { service.cancel_pairing().await });
                }
            }
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            // Release builds have no other way to surface a frontend error: the GUI
            // reports project-load failures through a generic alert and puts the real
            // exception on the console. Opening the inspector is opt-in via the
            // environment so support can ask for it without shipping it to every user.
            // It opens on the home window; the editor window does the same when created.
            if std::env::var_os("THINGBLOCK_DEVTOOLS").is_some() {
                if let Some(window) = app.get_webview_window(windows::HOME) {
                    window.open_devtools();
                }
            }
            if let Some(home) = app.get_webview_window(windows::HOME) {
                let _ = home.set_title(windows::home_title("vi", windows::test_build()));
            }
            windows::install_menu(app.handle())?;
            #[cfg(target_os = "macos")]
            terminate_guard::install(app.handle());
            #[cfg(target_os = "macos")]
            remote_stop::watch_menus(app.handle());
            // Before the sign-in is restored: its steps are timed in the trace, when that is on.
            device_service::trace::init(&app.path().app_data_dir()?);
            identity::commands::install(app.handle(), &app.path().app_data_dir()?);
            projects::commands::install(app.handle());
            device_service::commands::install(
                app.handle(),
                &app.path().app_data_dir()?,
                option_env!("THINGEDU_API_BASE"),
            );
            spawn_link_sidecar(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match (window.label(), event) {
                (windows::EDITOR, WindowEvent::CloseRequested { api, .. }) => {
                    // The editor's own unsaved-work guard decides; see `windows`.
                    api.prevent_close();
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        windows::close_editor_with_guard(&app).await;
                    });
                }
                (windows::EDITOR, WindowEvent::Destroyed) => {
                    windows::announce_editor_open(app, false);
                    if !app
                        .state::<LinkSidecarState>()
                        .quitting
                        .load(Ordering::SeqCst)
                    {
                        windows::show_home(app);
                    }
                }
                (windows::HOME, WindowEvent::CloseRequested { api, .. }) => {
                    // Home is the app's main window: closing it ends the app.
                    api.prevent_close();
                    request_quit(app);
                }
                // macOS only: on Windows the home window reports this when the focus merely
                // moves into its own web view. The page's `blur` covers Windows.
                #[cfg(target_os = "macos")]
                (windows::HOME, WindowEvent::Focused(false)) => remote_stop::tell(app),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { api, .. } => {
                if !app
                    .state::<LinkSidecarState>()
                    .closing
                    .load(Ordering::SeqCst)
                {
                    // Cmd+Q, menu Quit, last window closed: stop the sidecar first.
                    api.prevent_exit();
                    request_quit(app);
                }
            }
            // Whatever ended the app without going through `request_quit` (Dock > Quit, log out,
            // restart): the sidecar must not outlive it.
            tauri::RunEvent::Exit => {
                let state = app.state::<LinkSidecarState>();
                state.closing.store(true, Ordering::SeqCst);
                tauri::async_runtime::block_on(stop_link_sidecar(&state));
                device_service::commands::stop_blocking(app);
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => windows::bring_forward(app),
            _ => {}
        });
}

/// Quit the app: let the editor ask about unsaved work, then stop the sidecar and exit.
pub(crate) fn request_quit(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if quit_sequence(&app).await {
            app.exit(0);
        }
    });
}

/// The steps shared by every way of quitting: stop a robot that Thing Remote drives, let the editor ask about unsaved work, then stop
/// the sidecar. `false` means the user chose to stay (or a quit is already under way); the app
/// then keeps running and nothing has been stopped.
pub(crate) async fn quit_sequence(app: &tauri::AppHandle) -> bool {
    // First of all: the question below can stay on screen for minutes, and a robot keeps
    // driving on its last command.
    if !app
        .state::<LinkSidecarState>()
        .closing
        .load(Ordering::SeqCst)
    {
        remote_stop::stop_and_wait(app).await;
    }
    let state = app.state::<LinkSidecarState>();
    state.quitting.store(true, Ordering::SeqCst);
    if !windows::close_editor_with_guard(app).await {
        state.quitting.store(false, Ordering::SeqCst);
        return false;
    }
    if state.closing.swap(true, Ordering::SeqCst) {
        return false;
    }
    stop_link_sidecar(&state).await;
    true
}

/// Request the sidecar to shut down gracefully (see `watch_stdin_for_shutdown` on
/// the link side) and wait for it to exit, force-killing it only if it doesn't
/// exit within `SIDECAR_SHUTDOWN_TIMEOUT`.
async fn stop_link_sidecar(state: &LinkSidecarState) {
    let write_result = state
        .child
        .lock()
        .unwrap()
        .as_mut()
        .map(|child| child.write(b"\n"));
    if let Some(Err(e)) = write_result {
        // The sidecar is likely already gone; the exit wait below will resolve
        // immediately (or the timeout fallback below will no-op on an empty child).
        log::warn!("failed to signal thingblock-link to shut down: {e}");
    }

    let exited_rx = state.exited_rx.lock().unwrap().take();
    let exited_gracefully = match exited_rx {
        Some(mut rx) => tokio::time::timeout(SIDECAR_SHUTDOWN_TIMEOUT, rx.recv())
            .await
            .is_ok(),
        None => false,
    };

    if !exited_gracefully {
        if let Some(child) = state.child.lock().unwrap().take() {
            log::warn!(
                "thingblock-link did not exit within {SIDECAR_SHUTDOWN_TIMEOUT:?}; forcing kill"
            );
            if let Err(e) = child.kill() {
                log::error!("failed to force-kill thingblock-link: {e}");
            }
        }
    }
}

/// Launch the `thingblock-link` helper as a sidecar process and pump its output
/// into the log. The editor (in the webview) talks to it over WebSocket; this
/// shell owns the process lifecycle, including stopping it when the window closes.
///
/// Path resolution happens here (fail fast on broken packaging); the arduino
/// config seeding and the actual spawn run on a background task, because the
/// first-run seed copies ~260 MB and must not hold up window creation.
fn spawn_link_sidecar(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    // The link resolves compile libs from a resource-pack directory bundled
    // beside the app. Pass it explicitly rather than relying on the link's
    // "next to the executable" default, since Tauri stages sidecar binaries and
    // resources into separate locations across platforms.
    let resource_root = app
        .path()
        .resolve("thingblock-resource", BaseDirectory::Resource)?;
    // The link spawns arduino-cli from the path we hand it; point it at the copy
    // bundled beside the app rather than the link's compile-time source path. The
    // binary is staged under `bin/` (a directory resource, uniform across
    // platforms); only its filename carries the Windows `.exe`.
    let arduino_cli_rel = if cfg!(windows) {
        "bin/arduino-cli.exe"
    } else {
        "bin/arduino-cli"
    };
    let arduino_cli = app
        .path()
        .resolve(arduino_cli_rel, BaseDirectory::Resource)?;
    // The daemon runs against `arduino-cli.yaml` + `data/` (the link's
    // `--config-dir` contract). The bundled seed lives in the read-only resource
    // dir, but arduino-cli writes into its `directories.*` (downloads, on-demand
    // core installs), so it runs against a writable per-user copy instead.
    //
    // The copy lives in a deliberately short dir (`%LOCALAPPDATA%\ThingBlock` on
    // Windows), not under the app's `com.thingblock.desktop` data dir: the esp32
    // GCC toolchains resolve their C++ multilib headers through include paths
    // deep enough that the longer base pushed them past Windows' 260-char
    // MAX_PATH, breaking compiles with `bits/c++config.h: No such file`.
    let seed_dir = app.path().resolve("arduino", BaseDirectory::Resource)?;
    let config_dir = app.path().local_data_dir()?.join("ThingBlock");

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let seeded = tauri::async_runtime::spawn_blocking({
            let seed_dir = seed_dir.clone();
            let config_dir = config_dir.clone();
            move || seed_arduino_config(&seed_dir, &config_dir)
        })
        .await;
        match seeded {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::error!(
                    "failed to seed arduino config dir {}: {e}",
                    config_dir.display()
                );
                return;
            }
            Err(e) => {
                log::error!("arduino config seeding task panicked: {e}");
                return;
            }
        }
        // The window may have been closed while seeding ran; a sidecar spawned
        // now would outlive the shutdown sequence that already finished.
        if app
            .state::<LinkSidecarState>()
            .closing
            .load(Ordering::SeqCst)
        {
            return;
        }
        let launch = LinkLaunch {
            resource_root,
            arduino_cli,
            config_dir,
        };
        if let Err(e) = start_link_sidecar(&app, &launch) {
            log::error!("failed to start thingblock-link: {e}");
        }
    });

    Ok(())
}

/// Spawn the sidecar process and wire its lifecycle into `LinkSidecarState`.
fn start_link_sidecar(
    app: &tauri::AppHandle,
    launch: &LinkLaunch,
) -> Result<(), tauri_plugin_shell::Error> {
    let (mut rx, child) = link_command(app, &launch.config_dir)?
        .args([
            "--port",
            &LINK_WS_PORT.to_string(),
            "--resource-root",
            &launch.resource_root.to_string_lossy(),
            "--arduino-cli",
            &launch.arduino_cli.to_string_lossy(),
            "--config-dir",
            &launch.config_dir.to_string_lossy(),
        ])
        .spawn()?;
    let started = Instant::now();

    let (exited_tx, exited_rx) = tauri::async_runtime::channel::<()>(1);
    let state = app.state::<LinkSidecarState>();
    state.child.lock().unwrap().replace(child);
    state.exited_rx.lock().unwrap().replace(exited_rx);

    let app = app.clone();
    let launch = launch.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                    log::info!(
                        "[thingblock-link] {}",
                        String::from_utf8_lossy(&bytes).trim_end()
                    );
                }
                CommandEvent::Terminated(payload) => {
                    let state = app.state::<LinkSidecarState>();
                    if state.closing.load(Ordering::SeqCst) {
                        log::info!("[thingblock-link] exited after shutdown request: {payload:?}");
                    } else {
                        log::error!("[thingblock-link] exited unexpectedly: {payload:?}");
                    }
                    let _ = exited_tx.send(()).await;
                    if !state.closing.load(Ordering::SeqCst) {
                        recover_link(&app, &launch, started.elapsed());
                    }
                    break;
                }
                _ => {}
            }
        }
    });

    Ok(())
}

/// The command that starts the sidecar. On macOS it goes through a symlink outside the app
/// bundle so LaunchServices does not take the helper for a second copy of the app (see
/// `link_launcher`); if that link cannot be made the bundled binary is used as it is.
fn link_command(
    app: &tauri::AppHandle,
    config_dir: &Path,
) -> Result<tauri_plugin_shell::process::Command, tauri_plugin_shell::Error> {
    #[cfg(target_os = "macos")]
    {
        let real = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("thingblock-link")));
        if let Some(real) = real {
            match link_launcher::outside_bundle(&real, config_dir) {
                Ok(path) => return Ok(app.shell().command(path)),
                Err(e) => {
                    log::warn!("could not start thingblock-link from outside the bundle: {e}")
                }
            }
        }
    }
    let _ = config_dir;
    app.shell().sidecar("thingblock-link")
}

/// The sidecar died while the app is running. Start it once more; if it keeps dying, say so
/// rather than leave a window that looks fine but cannot flash anything.
fn recover_link(app: &tauri::AppHandle, launch: &LinkLaunch, ran_for: Duration) {
    let state = app.state::<LinkSidecarState>();
    if ran_for >= link_launcher::HEALTHY_RUN {
        state.restarts_in_a_row.store(0, Ordering::SeqCst);
    }
    let before = state.restarts_in_a_row.fetch_add(1, Ordering::SeqCst);
    match link_launcher::recovery(before) {
        link_launcher::Recovery::Restart => {
            log::warn!("restarting thingblock-link");
            if let Err(e) = start_link_sidecar(app, launch) {
                log::error!("failed to restart thingblock-link: {e}");
                tell_user_link_stopped(app);
            }
        }
        link_launcher::Recovery::TellUser => tell_user_link_stopped(app),
    }
}

fn tell_user_link_stopped(app: &tauri::AppHandle) {
    app.dialog()
        .message(LINK_STOPPED_MESSAGE)
        .title("ThingEdu")
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

/// Materialize the writable arduino config dir from the bundled seed. The yaml
/// is overwritten on every launch so config changes ship with app updates; the
/// `data/` bundle is copied only when absent — it is user-mutable (on-demand
/// core installs land there) and large, so it is seeded exactly once.
fn seed_arduino_config(seed_dir: &Path, config_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    std::fs::copy(
        seed_dir.join("arduino-cli.yaml"),
        config_dir.join("arduino-cli.yaml"),
    )?;
    let data_dst = config_dir.join("data");
    if !data_dst.exists() {
        copy_dir_recursive(&seed_dir.join("data"), &data_dst)?;
    }
    Ok(())
}

/// Recursive directory copy. Symlinks are recreated rather than dereferenced —
/// the avr-gcc toolchain in the seed relies on them (Unix only; the Windows
/// toolchain has none).
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let dst_path = dst.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if file_type.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &dst_path)?;
            #[cfg(not(unix))]
            std::fs::copy(entry.path(), &dst_path)?;
        } else {
            std::fs::copy(entry.path(), &dst_path)?;
        }
    }
    Ok(())
}
