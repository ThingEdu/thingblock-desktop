//! The app's two kinds of window and how they hand over to each other.
//!
//! `home` is the start screen (the shell UI). `editor` is the block editor in its own top-level
//! window, so the editor sees the same host (`__TAURI_INTERNALS__`) it saw when it was the only
//! window. While the editor is open the home window is hidden; closing the editor shows it again.

use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use crate::navigation::{self, Decision};

pub const HOME: &str = "home";
pub const EDITOR: &str = "editor";

const GO_HOME_MENU_ID: &str = "go-home";
const EDITOR_PAGE: &str = "editor/index.html";
/// Where `tauri dev` serves the editor (its own dev server, see `npm run dev:ui`).
const EDITOR_DEV_URL: &str = "http://localhost:8601";
/// How long to wait for the editor page to say whether it has unsaved work.
const GUARD_ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Script run in the editor page when its window is asked to close. It asks the editor's own
/// `onbeforeunload` guard (the one that protects unsaved work in a browser tab) whether leaving
/// would lose anything, and reports the answer back. A native window close never runs that guard
/// by itself, so the shell calls it. No guard installed means nothing to protect.
const ASK_GUARD_SCRIPT: &str = r#"
(async () => {
  let dirty = true;
  try {
    const guard = window.onbeforeunload;
    if (typeof guard === 'function') {
      const event = { returnValue: undefined, preventDefault() {} };
      const result = guard.call(window, event);
      dirty = Boolean(result || event.returnValue);
    } else {
      dirty = false;
    }
  } catch (_) {
    dirty = true;
  }
  await window.__TAURI_INTERNALS__.invoke('editor_close_answer', { dirty });
})();
"#;

/// Receives the editor page's answer to `ASK_GUARD_SCRIPT` while a close is being decided.
#[derive(Default)]
pub struct CloseGuardState {
    pending: Mutex<Option<tauri::async_runtime::Sender<bool>>>,
}

/// Event the home window listens to: `true` while the editor window exists.
pub const EDITOR_OPEN_EVENT: &str = "shell://editor-open";

fn editor_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(EDITOR)
}

/// Tell the home window whether the editor window exists.
pub fn announce_editor_open(app: &AppHandle, open: bool) {
    let _ = app.emit_to(HOME, EDITOR_OPEN_EVENT, open);
}

/// Whether the editor window exists (the sign-out flow asks before closing it).
#[tauri::command]
pub fn editor_is_open(app: AppHandle) -> bool {
    editor_window(&app).is_some()
}

/// Close the editor window for a sign-out, asking about unsaved work first. False when the
/// person chose to stay, in which case they stay signed in.
#[tauri::command]
pub async fn close_editor_for_sign_out(app: AppHandle) -> bool {
    close_editor_with_guard(&app).await
}

/// Show the home window in front.
pub fn show_home(app: &AppHandle) {
    if let Some(home) = app.get_webview_window(HOME) {
        let _ = home.show();
        let _ = home.unminimize();
        let _ = home.set_focus();
    }
}

/// Bring the window the user is most likely looking for to the front: the editor when it is open,
/// otherwise home. Used when a second copy of the app is started.
pub fn bring_forward(app: &AppHandle) {
    match editor_window(app) {
        Some(editor) => {
            let _ = editor.show();
            let _ = editor.unminimize();
            let _ = editor.set_focus();
        }
        None => show_home(app),
    }
}

/// Open the editor window, or bring the existing one forward, and hide home.
#[tauri::command]
pub async fn open_editor(app: AppHandle) -> Result<(), String> {
    if let Some(editor) = editor_window(&app) {
        editor.show().map_err(|e| e.to_string())?;
        editor.set_focus().map_err(|e| e.to_string())?;
    } else {
        create_editor(&app).map_err(|e| e.to_string())?;
    }
    if let Some(home) = app.get_webview_window(HOME) {
        let _ = home.hide();
    }
    announce_editor_open(&app, true);
    Ok(())
}

fn create_editor(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let url = if tauri::is_dev() {
        WebviewUrl::External(EDITOR_DEV_URL.parse().expect("constant is a valid URL"))
    } else {
        WebviewUrl::App(EDITOR_PAGE.into())
    };
    let nav_app = app.clone();
    let new_window_app = app.clone();
    let builder = WebviewWindowBuilder::new(app, EDITOR, url)
        .title("ThingBlock")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .on_navigation(move |url| match navigation::decide(url, tauri::is_dev()) {
            Decision::Allow => true,
            Decision::OpenExternally => {
                open_in_browser(&nav_app, url.as_str());
                false
            }
            Decision::Block => false,
        })
        .on_new_window(move |url, _features| {
            if navigation::decide(&url, tauri::is_dev()) == Decision::OpenExternally {
                open_in_browser(&new_window_app, url.as_str());
            }
            NewWindowResponse::Deny
        });
    #[cfg(windows)]
    let builder = match browser_args(app) {
        Some(args) => builder.additional_browser_args(&args),
        None => builder,
    };
    let window = builder.build()?;
    if std::env::var_os("THINGBLOCK_DEVTOOLS").is_some() {
        window.open_devtools();
    }
    Ok(window)
}

/// The editor window needs the same Chromium switches as home (see AGENTS.md, "The link
/// contract"); the config's home window is their single source.
#[cfg(windows)]
fn browser_args(app: &AppHandle) -> Option<String> {
    app.config()
        .app
        .windows
        .iter()
        .find(|w| w.label == HOME)
        .and_then(|w| w.additional_browser_args.clone())
}

/// Open `url` (web pages only) in the system browser.
pub fn open_in_browser(app: &AppHandle, url: &str) {
    if let Err(e) = app.opener().open_url(url, None::<&str>) {
        log::warn!("could not open {url} in the system browser: {e}");
    }
}

/// Answer of the editor page to `ASK_GUARD_SCRIPT`.
#[tauri::command]
pub async fn editor_close_answer(
    state: tauri::State<'_, CloseGuardState>,
    dirty: bool,
) -> Result<(), String> {
    let sender = state.pending.lock().unwrap().take();
    if let Some(sender) = sender {
        let _ = sender.send(dirty).await;
    }
    Ok(())
}

/// Close the editor window the way a user closing it would: if the editor says there is unsaved
/// work, ask first. Returns true when the window is gone (or never existed), false when the user
/// chose to stay.
pub async fn close_editor_with_guard(app: &AppHandle) -> bool {
    let Some(editor) = editor_window(app) else {
        return true;
    };
    let state = app.state::<CloseGuardState>();
    let (tx, mut rx) = tauri::async_runtime::channel::<bool>(1);
    {
        let mut pending = state.pending.lock().unwrap();
        if pending.is_some() {
            // A close is already being decided; don't stack a second question.
            return false;
        }
        *pending = Some(tx);
    }
    if editor.eval(ASK_GUARD_SCRIPT).is_err() {
        state.pending.lock().unwrap().take();
        return false;
    }
    let dirty = match tokio::time::timeout(GUARD_ANSWER_TIMEOUT, rx.recv()).await {
        Ok(Some(dirty)) => dirty,
        // The page did not answer (still loading, crashed): do not risk the project.
        _ => {
            state.pending.lock().unwrap().take();
            true
        }
    };
    if dirty {
        let app = app.clone();
        let leave = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .message("Dự án có thay đổi chưa lưu. Đóng cửa sổ và bỏ các thay đổi?")
                .title("ThingBlock")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Đóng, không lưu".into(),
                    "Ở lại".into(),
                ))
                .blocking_show()
        })
        .await
        .unwrap_or(false);
        if !leave {
            return false;
        }
    }
    // `destroy` skips the close request, so this does not come back through the guard.
    let _ = editor.destroy();
    true
}

/// App menu: the standard one plus "Màn chính", the way back to the home screen when the
/// editor is in front.
pub fn install_menu(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    let go_home = MenuItem::with_id(
        app,
        GO_HOME_MENU_ID,
        "Về màn chính",
        true,
        Some("CmdOrCtrl+Shift+H"),
    )?;
    let submenu = Submenu::with_items(app, "Màn chính", true, &[&go_home])?;
    menu.append(&submenu)?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id().as_ref() == GO_HOME_MENU_ID {
            show_home(app);
        }
    });
    Ok(())
}
