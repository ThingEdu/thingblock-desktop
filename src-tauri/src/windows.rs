//! The app's two kinds of window and how they hand over to each other.
//!
//! `home` is the start screen (the shell UI). `editor` is the block editor in its own top-level
//! window, so the editor sees the same host (`__TAURI_INTERNALS__`) it saw when it was the only
//! window. While the editor is open the home window is hidden; closing the editor shows it again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use crate::device_service::editor::{Caller, EditorDevices};
use crate::editor_intent::{Intent, IntentSlot, NOTIFY_SCRIPT};
use crate::identity::commands::IdentityState;
use crate::identity::{Phase, PublicState};
use crate::language_menu;
use crate::navigation::{self, Decision};

pub const HOME: &str = "home";
pub const EDITOR: &str = "editor";

const GO_HOME_MENU_ID: &str = "go-home";
const QUIT_MENU_ID: &str = "quit";
/// A test build says so in every window title.
pub fn test_build() -> bool {
    matches!(option_env!("THINGEDU_PAIR"), Some("test" | "local"))
}

fn editor_title() -> &'static str {
    if test_build() {
        "ThingBlock (bản thử)"
    } else {
        "ThingBlock"
    }
}

/// The home window's title in the language the person chose (`vi` or `en`).
pub fn home_title(lang: &str, test: bool) -> &'static str {
    match (test, lang) {
        (true, "en") => "ThingEdu (test build)",
        (true, _) => "ThingEdu (bản thử)",
        (false, _) => "ThingEdu",
    }
}

/// The editor sets its own title ("<project> — ThingBlock"); a test build adds its label to it.
pub fn editor_title_for(title: &str, test: bool) -> String {
    const LABEL: &str = " (bản thử)";
    if test && !title.ends_with(LABEL) {
        format!("{title}{LABEL}")
    } else {
        title.to_string()
    }
}

/// The home screen tells the shell which language it shows: the window title follows.
#[tauri::command]
pub fn home_language(app: AppHandle, lang: String) -> Result<(), String> {
    if lang != "vi" && lang != "en" {
        return Err("unknown language".into());
    }
    let home = app.get_webview_window(HOME).ok_or("no home window")?;
    home.set_title(home_title(&lang, test_build()))
        .map_err(|e| e.to_string())?;
    language_menu::apply(&app, &lang);
    Ok(())
}

/// The shell's own "back to the home screen" button for the editor window.
const EDITOR_BACK_SCRIPT: &str = include_str!("editor_back.js");

/// Event the home window listens to: the screen the programming window asked for.
pub const HOME_TARGET_EVENT: &str = "shell://home-target";

/// The places of the home screen the programming window may ask for.
fn home_target(target: Option<&str>) -> Option<&'static str> {
    match target? {
        "devices" => Some("devices"),
        "projects" => Some("projects"),
        "sign_in" => Some("sign_in"),
        _ => None,
    }
}

/// Show the home window, on one of its screens when asked. Only the editor window may ask
/// (`capabilities/editor.json`); the check here keeps it so even if the permission were granted
/// elsewhere.
#[tauri::command]
pub fn show_home_window(
    app: AppHandle,
    window: WebviewWindow,
    target: Option<String>,
) -> Result<(), String> {
    if window.label() != EDITOR {
        return Err("not the editor window".into());
    }
    show_home(&app);
    if let Some(target) = home_target(target.as_deref()) {
        let _ = app.emit_to(HOME, HOME_TARGET_EVENT, target);
    }
    Ok(())
}

/// The editor lays itself out no narrower than this (its `min-width`); in a narrower window the
/// right end of its menu bar, the settings gear with it, is cut off.
const EDITOR_MIN_WIDTH: f64 = 1024.0;
const EDITOR_MIN_HEIGHT: f64 = 600.0;

const EDITOR_PAGE: &str = "editor/index.html";
/// Where `tauri dev` serves the editor (its own dev server, see `npm run dev:ui`).
const EDITOR_DEV_URL: &str = "http://localhost:8601";
/// How long to wait for the editor page to say whether it has unsaved work.
const GUARD_ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Script run in the editor page when its window is asked to close. It asks the editor's own
/// `beforeunload` guard (the one that protects unsaved work in a browser tab, installed with
/// `addEventListener` or as `window.onbeforeunload`) whether leaving would lose anything, and
/// reports the answer back. A native window close never runs that guard by itself, so the shell
/// does. No guard installed means nothing to protect; a guard that fails counts as unsaved work.
const ASK_GUARD_SCRIPT: &str = include_str!("ask_guard.js");

const UNSAVED_QUESTION: &str =
    "Dự án có thay đổi chưa lưu. Chọn \"Ở lại\", rồi lưu bằng menu Tệp. Hoặc đóng và bỏ các thay đổi.";
const STAY_LABEL: &str = "Ở lại";
const DISCARD_LABEL: &str = "Đóng, không lưu";

/// The question has two buttons and the dialog reports whether the FIRST one ("Ở lại") was
/// pressed. Only the second one lets the window go.
fn leaves_after_question(stay_pressed: bool) -> bool {
    !stay_pressed
}

/// Whether to ask at all: only when the editor says there is unsaved work, or did not answer in
/// time (then the project is assumed to be at risk).
fn needs_question(answer: Option<bool>) -> bool {
    answer.unwrap_or(true)
}

/// Receives the editor page's answer to `ASK_GUARD_SCRIPT` while a close is being decided.
#[derive(Default)]
pub struct CloseGuardState {
    pending: Mutex<Option<tauri::async_runtime::Sender<bool>>>,
    /// Held from asking the editor until the user has answered the unsaved-work dialog, so a
    /// second close request (a repeated Cmd+Q, an Apple event quit) cannot open a second dialog.
    asking: AtomicBool,
}

/// The right to ask the unsaved-work question; released when dropped, on every way out.
struct QuestionTicket<'a>(&'a AtomicBool);

impl CloseGuardState {
    /// `None` while another close is already being decided.
    fn begin_question(&self) -> Option<QuestionTicket<'_>> {
        (!self.asking.swap(true, Ordering::SeqCst)).then_some(QuestionTicket(&self.asking))
    }
}

impl Drop for QuestionTicket<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Event the home window listens to: `true` while the editor window exists.
pub const EDITOR_OPEN_EVENT: &str = "shell://editor-open";

fn editor_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(EDITOR)
}

/// Event the home window listens to: whether it is on screen (it reads nothing while it is not).
pub const HOME_VISIBLE_EVENT: &str = "shell://home-visible";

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
    let _ = app.emit_to(HOME, HOME_VISIBLE_EVENT, true);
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

/// Using any product takes a sign-in; a kept session counts without a network. A window that is
/// already open stays reachable after its session ran out, so the work in it can be saved.
fn may_open_editor(phase: Phase, window_exists: bool) -> bool {
    window_exists || matches!(phase, Phase::SignedIn | Phase::Offline)
}

/// Whose work the programming window holds (F49). A session that ran out leaves the window open;
/// if somebody else then signs in, that window is not theirs.
#[derive(Default)]
pub struct EditorOwner {
    sub: Mutex<Option<String>>,
    /// The person already asked about the other's window, so they are asked once.
    asked: Mutex<Option<String>>,
}

impl EditorOwner {
    pub fn set(&self, sub: Option<&str>) {
        *self.sub.lock().unwrap() = sub.map(str::to_string);
        *self.asked.lock().unwrap() = None;
    }

    /// Is the window somebody else's, seen by the person signed in now? With nobody signed in it
    /// is nobody else's: it stays reachable, so the work in it can be saved.
    pub fn is_foreign(&self, signed_in: Option<&str>) -> bool {
        matches!((self.sub.lock().unwrap().as_deref(), signed_in), (Some(o), Some(s)) if o != s)
    }

    /// `true` the first time for this person.
    fn first_ask(&self, sub: &str) -> bool {
        let mut asked = self.asked.lock().unwrap();
        let first = asked.as_deref() != Some(sub);
        *asked = Some(sub.to_string());
        first
    }
}

/// The account signed in, with or without a network.
pub fn signed_in_sub(state: &PublicState) -> Option<&str> {
    matches!(state.state, Phase::SignedIn | Phase::Offline)
        .then_some(state.sub.as_deref())
        .flatten()
}

/// The session as a command of the programming window finds it.
pub async fn caller(app: &AppHandle) -> Caller {
    let (generation, shell) = app.state::<IdentityState>().identity.who().await;
    let foreign = app.state::<EditorOwner>().is_foreign(signed_in_sub(&shell));
    Caller {
        generation,
        shell,
        foreign,
    }
}

const OTHER_ACCOUNT_QUESTION: &str =
    "Bài đang mở là của tài khoản đăng nhập trước. Chọn \"Ở lại\" để lưu vào máy bằng menu Tệp, hoặc đóng và bỏ các thay đổi.";

/// Called on every change of the session: what belonged to the account before must not be
/// carried into the next one.
pub fn session_changed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Some(identity), Some(owner)) = (
            app.try_state::<IdentityState>(),
            app.try_state::<EditorOwner>(),
        ) else {
            return;
        };
        let state = identity.identity.state().await;
        let sub = signed_in_sub(&state);
        if let Some(intents) = app.try_state::<IntentSlot>() {
            intents.keep_only(sub);
        }
        if let Some(devices) = app.try_state::<EditorDevices>() {
            if sub.is_none() || owner.is_foreign(sub) {
                devices.pacer.stop();
            }
        }
        let Some(sub) = sub else { return };
        if editor_window(&app).is_some() && owner.is_foreign(Some(sub)) && owner.first_ask(sub) {
            close_editor_asking(&app, OTHER_ACCOUNT_QUESTION).await;
        }
    });
}

/// Open the editor window, or bring the existing one forward, and hide home.
#[tauri::command]
pub async fn open_editor(app: AppHandle) -> Result<(), String> {
    open_editor_for(&app, None).await
}

/// [`open_editor`] with what the window should do next. A new window is refused without a
/// session: this is the only place one is created. A window holding another person's work is
/// closed first, after its unsaved-work question; if they stay, `intent` is not kept.
pub async fn open_editor_for(app: &AppHandle, intent: Option<Intent>) -> Result<(), String> {
    let state = app.state::<IdentityState>().identity.state().await;
    let sub = signed_in_sub(&state).map(str::to_string);
    let mut existing = editor_window(app);
    if !may_open_editor(state.state, existing.is_some()) {
        return Err("sign_in_required".into());
    }
    let mut kept_the_others = false;
    if existing.is_some() && app.state::<EditorOwner>().is_foreign(sub.as_deref()) {
        if close_editor_asking(app, OTHER_ACCOUNT_QUESTION).await {
            wait_until_gone(app).await;
            existing = None;
        } else {
            kept_the_others = true;
        }
    }
    // Set BEFORE the window comes up, so the page finds it however early it looks.
    let announce = match (intent, sub.as_deref()) {
        (Some(intent), Some(sub)) if !kept_the_others => {
            app.state::<IntentSlot>().set(sub, intent);
            true
        }
        _ => false,
    };
    let editor = match existing {
        Some(editor) => {
            let _ = editor.unminimize();
            editor.show().map_err(|e| e.to_string())?;
            editor.set_focus().map_err(|e| e.to_string())?;
            editor
        }
        None => {
            app.state::<EditorOwner>().set(sub.as_deref());
            create_editor(app).map_err(|e| e.to_string())?
        }
    };
    if announce {
        let _ = editor.eval(NOTIFY_SCRIPT);
    }
    if let Some(home) = app.get_webview_window(HOME) {
        let _ = home.hide();
    }
    let _ = app.emit_to(HOME, HOME_VISIBLE_EVENT, false);
    announce_editor_open(app, true);
    if kept_the_others {
        return Err("other_account".into());
    }
    Ok(())
}

/// `destroy` is carried out by the window loop: a new window of the same name must wait for it,
/// and for the handlers of the old one's end.
async fn wait_until_gone(app: &AppHandle) {
    for _ in 0..100 {
        if editor_window(app).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
}

fn create_editor(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let url = if tauri::is_dev() {
        WebviewUrl::External(EDITOR_DEV_URL.parse().expect("constant is a valid URL"))
    } else {
        WebviewUrl::App(EDITOR_PAGE.into())
    };
    let nav_app = app.clone();
    let new_window_app = app.clone();
    let load_app = app.clone();
    let builder = WebviewWindowBuilder::new(app, EDITOR, url)
        .initialization_script(EDITOR_BACK_SCRIPT)
        // A page loaded again is a new program: what the old one queued is not sent.
        .on_page_load(move |_window, payload| {
            if payload.event() == PageLoadEvent::Started {
                if let Some(devices) = load_app.try_state::<EditorDevices>() {
                    devices.pacer.stop();
                }
            }
        })
        .title(editor_title())
        .inner_size(1280.0, 800.0)
        .min_inner_size(EDITOR_MIN_WIDTH, EDITOR_MIN_HEIGHT)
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
    close_editor_asking(app, UNSAVED_QUESTION).await
}

/// [`close_editor_with_guard`] with the words of the question.
async fn close_editor_asking(app: &AppHandle, question: &'static str) -> bool {
    let Some(editor) = editor_window(app) else {
        return true;
    };
    let state = app.state::<CloseGuardState>();
    let (tx, mut rx) = tauri::async_runtime::channel::<bool>(1);
    // A close is already being decided (the question may be on screen): do not stack another.
    let Some(_ticket) = state.begin_question() else {
        return false;
    };
    *state.pending.lock().unwrap() = Some(tx);
    if editor.eval(ASK_GUARD_SCRIPT).is_err() {
        state.pending.lock().unwrap().take();
        return false;
    }
    let answer = match tokio::time::timeout(GUARD_ANSWER_TIMEOUT, rx.recv()).await {
        Ok(answer) => answer,
        Err(_) => {
            state.pending.lock().unwrap().take();
            None
        }
    };
    if needs_question(answer) {
        let app = app.clone();
        // The question is a sheet of the editor window, so that window has to be on screen.
        // As a sheet it blocks the window's close button (no second question can be asked for)
        // and it belongs to this process (it cannot outlive a killed app).
        let _ = editor.unminimize();
        let _ = editor.show();
        let _ = editor.set_focus();
        let parent = editor.clone();
        // "Ở lại" is the first (default) button, so Enter keeps the project; discarding takes a
        // deliberate click on the second one. A dialog that could not be shown counts as "Ở lại".
        let stay_pressed = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .message(question)
                .title("ThingEdu")
                .parent(&parent)
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    STAY_LABEL.into(),
                    DISCARD_LABEL.into(),
                ))
                .blocking_show()
        })
        .await
        .unwrap_or(true);
        if !leaves_after_question(stay_pressed) {
            return false;
        }
    }
    // Nothing of this window stays behind for the next one.
    if let Some(intents) = app.try_state::<IntentSlot>() {
        intents.clear();
    }
    if let Some(devices) = app.try_state::<EditorDevices>() {
        devices.pacer.stop();
    }
    // `destroy` skips the close request, so this does not come back through the guard.
    let _ = editor.destroy();
    true
}

/// Whether a menu entry's label is the standard Quit one ("Quit ThingBlock" on macOS, "Quit" in
/// the Windows/Linux File menu).
fn is_quit_label(label: &str) -> bool {
    label.starts_with("Quit")
}

/// Swap the standard Quit entry for one of ours. The standard one ends the app straight from the
/// system (macOS `terminate:`, which tao turns into a plain exit): `ExitRequested` is never raised,
/// so unsaved work is not asked about and the sidecar is not stopped. Ours goes through
/// `request_quit`, the same path as closing the home window.
fn replace_quit_entry(app: &AppHandle, menu: &Menu<tauri::Wry>) -> tauri::Result<()> {
    for item in menu.items()? {
        let Some(submenu) = item.as_submenu() else {
            continue;
        };
        for (index, entry) in submenu.items()?.into_iter().enumerate() {
            if entry
                .as_predefined_menuitem()
                .is_some_and(|p| p.text().is_ok_and(|t| is_quit_label(&t)))
            {
                let label = entry.as_predefined_menuitem().and_then(|p| p.text().ok());
                submenu.remove(&entry)?;
                let ours = MenuItem::with_id(
                    app,
                    QUIT_MENU_ID,
                    label.unwrap_or_else(|| "Quit".into()),
                    true,
                    Some("CmdOrCtrl+Q"),
                )?;
                submenu.insert(&ours, index)?;
            }
        }
    }
    Ok(())
}

/// App menu: the standard one plus "Màn chính", the way back to the home screen when the
/// editor is in front, and "Ngôn ngữ".
pub fn install_menu(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    replace_quit_entry(app, &menu)?;
    let words = language_menu::words("vi");
    let go_home = MenuItem::with_id(
        app,
        GO_HOME_MENU_ID,
        words.go_home,
        true,
        Some("CmdOrCtrl+Shift+H"),
    )?;
    let submenu = Submenu::with_items(app, words.home_menu, true, &[&go_home])?;
    menu.append(&submenu)?;
    menu.append(&language_menu::install(app, &submenu, &go_home)?)?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| match event.id().as_ref() {
        GO_HOME_MENU_ID => show_home(app),
        QUIT_MENU_ID => crate::request_quit(app),
        id => language_menu::on_click(app, id),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_unsaved_work_question_is_open_at_a_time() {
        let state = CloseGuardState::default();
        let first = state.begin_question();
        assert!(first.is_some());
        assert!(
            state.begin_question().is_none(),
            "a second dialog must not open"
        );
        drop(first);
        assert!(
            state.begin_question().is_some(),
            "the next close can ask again once the first is decided"
        );
    }

    #[test]
    fn only_the_second_button_lets_the_window_go() {
        // Enter and Esc both mean the first button, "Ở lại".
        assert!(!leaves_after_question(true));
        assert!(leaves_after_question(false));
    }

    #[test]
    fn only_the_editor_window_is_granted_the_way_back() {
        let editor = include_str!("../capabilities/editor.json");
        let home = include_str!("../capabilities/home.json");
        assert!(editor.contains("allow-show-home-window"));
        assert!(
            !home.contains("allow-show-home-window"),
            "home has no use for it"
        );
        let build = include_str!("../build.rs");
        assert!(
            build.contains("\"show_home_window\""),
            "listed, so the capability files decide"
        );
    }

    #[test]
    fn the_injected_script_is_small_plain_and_calls_only_that_command() {
        let script = EDITOR_BACK_SCRIPT;
        assert!(script.len() < 4000);
        assert!(
            !script.contains("eval(")
                && !script.contains("fetch(")
                && !script.contains("XMLHttpRequest")
        );
        assert_eq!(script.matches("invoke(").count(), 1);
        assert!(script.contains("invoke('show_home_window')"));
    }

    #[test]
    fn titles_follow_the_language_and_say_test_on_a_test_build() {
        assert_eq!(home_title("vi", true), "ThingEdu (bản thử)");
        assert_eq!(home_title("en", true), "ThingEdu (test build)");
        assert_eq!(home_title("vi", false), "ThingEdu");
        assert_eq!(home_title("en", false), "ThingEdu");
        assert_eq!(
            editor_title_for("Xe dò line.tb — ThingBlock", true),
            "Xe dò line.tb — ThingBlock (bản thử)"
        );
        assert_eq!(
            editor_title_for("Xe dò line.tb — ThingBlock (bản thử)", true),
            "Xe dò line.tb — ThingBlock (bản thử)"
        );
        assert_eq!(editor_title_for("ThingBlock", false), "ThingBlock");
    }

    // No window exists in a unit test: these two guard the values the screen check relies on.
    #[test]
    fn the_editor_window_cannot_be_narrower_than_the_editor_layout() {
        assert_eq!(EDITOR_MIN_WIDTH, 1024.0);
    }

    #[test]
    fn the_unsaved_work_question_is_attached_to_the_editor_window() {
        let source = include_str!("windows.rs");
        let ask = source
            .split("pub async fn close_editor_with_guard")
            .nth(1)
            .unwrap();
        let ask = &ask[..ask.find(".blocking_show()").unwrap()];
        assert!(ask.contains(".parent(&parent)"));
    }

    #[test]
    fn the_quit_entry_is_found_by_its_label() {
        assert!(is_quit_label("Quit ThingBlock"));
        assert!(is_quit_label("Quit"));
        assert!(!is_quit_label("Hide ThingBlock"));
        assert!(!is_quit_label("Close Window"));
    }

    #[test]
    fn a_window_of_the_previous_person_is_not_the_next_ones() {
        let owner = EditorOwner::default();
        assert!(!owner.is_foreign(Some("tu_a")), "no window yet");
        owner.set(Some("tu_a"));
        assert!(!owner.is_foreign(Some("tu_a")), "the same person again");
        assert!(
            !owner.is_foreign(None),
            "a session that ran out can still save"
        );
        assert!(owner.is_foreign(Some("tu_b")));
        assert!(owner.first_ask("tu_b"));
        assert!(!owner.first_ask("tu_b"), "asked once");
        assert!(owner.first_ask("tu_c"));
        owner.set(Some("tu_b"));
        assert!(!owner.is_foreign(Some("tu_b")));
    }

    #[test]
    fn only_the_known_screens_can_be_asked_for() {
        assert_eq!(home_target(Some("devices")), Some("devices"));
        assert_eq!(home_target(Some("projects")), Some("projects"));
        assert_eq!(home_target(Some("sign_in")), Some("sign_in"));
        assert_eq!(home_target(Some("account")), None);
        assert_eq!(home_target(None), None);
    }

    #[test]
    fn a_new_programming_window_needs_a_signed_in_or_offline_session() {
        assert!(may_open_editor(Phase::SignedIn, false));
        assert!(may_open_editor(Phase::Offline, false));
        assert!(!may_open_editor(Phase::Guest, false));
        assert!(!may_open_editor(Phase::Expired, false));
    }

    #[test]
    fn a_window_already_open_can_still_be_reached_to_save_the_work() {
        assert!(may_open_editor(Phase::Expired, true));
        assert!(may_open_editor(Phase::Guest, true));
    }

    // No app exists in a unit test: this guards that the command asks before creating a window.
    #[test]
    fn open_editor_asks_the_session_before_it_creates_a_window() {
        let source = include_str!("windows.rs");
        let body = source.split("pub async fn open_editor_for").nth(1).unwrap();
        let ask = body.find("may_open_editor(").expect("asks the session");
        let create = body.find("create_editor(").unwrap();
        assert!(ask < create);
    }

    // No window exists in a unit test: F59, the home page learns when it is hidden and shown.
    #[test]
    fn the_home_window_is_told_when_it_leaves_and_returns_to_the_screen() {
        let source = include_str!("windows.rs");
        let after = |start: &str, end: &str| {
            let body = source.split(start).nth(1).unwrap();
            body[..body.find(end).unwrap()].to_string()
        };
        assert!(after("pub fn show_home(app", "\n}\n").contains("HOME_VISIBLE_EVENT, true"));
        let open = after("pub async fn open_editor_for", "\n}\n");
        assert!(
            open.find("home.hide()").unwrap() < open.find("HOME_VISIBLE_EVENT, false").unwrap()
        );
    }

    #[test]
    fn a_missing_answer_is_treated_as_unsaved_work() {
        assert!(needs_question(Some(true)));
        assert!(!needs_question(Some(false)));
        assert!(needs_question(None));
    }

    #[test]
    fn the_question_names_the_editor_file_menu_and_stay_is_listed_first() {
        // The approved design calls the editor's file menu "Tệp".
        assert!(UNSAVED_QUESTION.contains("menu Tệp"));
        assert!(!UNSAVED_QUESTION.contains("File"));
        assert_eq!((STAY_LABEL, DISCARD_LABEL), ("Ở lại", "Đóng, không lưu"));
    }
}
