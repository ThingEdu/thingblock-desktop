//! Thing Remote lives in the home window: it drives a robot over the link's Bluetooth. A robot
//! keeps its last motor command, so the shell asks that window to stop it before anything that
//! takes the control away: a quit (and then it waits for the answer), the window losing the
//! keyboard, a menu being opened.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::windows::HOME;

/// Event the home window listens to. `true`: answer with `remote_stopped` when the stops are out.
pub const STOP_EVENT: &str = "shell://remote-stop";
/// The longest a quit waits for that answer; a page that is gone must not keep the app open.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct RemoteStopState {
    waiting: Mutex<Vec<oneshot::Sender<()>>>,
}

impl RemoteStopState {
    fn expect(&self) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().push(tx);
        rx
    }

    fn answered(&self) {
        for waiter in self.waiting.lock().unwrap().drain(..) {
            let _ = waiter.send(());
        }
    }
}

/// Ask for a stop and go on.
pub fn tell(app: &AppHandle) {
    let _ = app.emit_to(HOME, STOP_EVENT, false);
}

/// Ask for a stop and wait until the home window says it is sent.
pub async fn stop_and_wait(app: &AppHandle) {
    let answer = app.state::<RemoteStopState>().expect();
    if app.emit_to(HOME, STOP_EVENT, true).is_err() {
        return;
    }
    if tokio::time::timeout(ANSWER_TIMEOUT, answer).await.is_err() {
        log::warn!("the home window did not answer the robot stop in time");
    }
}

#[tauri::command]
pub fn remote_stopped(state: tauri::State<'_, RemoteStopState>) {
    state.answered();
}

/// macOS: a menu of the menu bar takes the key-ups while it is open, and the window keeps the
/// keyboard as far as the page can tell. Ask for a stop when one starts being used.
#[cfg(target_os = "macos")]
pub fn watch_menus(app: &AppHandle) {
    use objc2_app_kit::NSMenuDidBeginTrackingNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    let app = app.clone();
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| tell(&app));
    // SAFETY: the name is AppKit's own constant, no object or queue is given (the block runs on
    // the posting, main, thread), and the block owns everything it uses.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSMenuDidBeginTrackingNotification),
            None,
            None,
            &block,
        )
    };
    // Watched for as long as the app runs.
    std::mem::forget(observer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_answer_releases_everyone_waiting() {
        let state = RemoteStopState::default();
        let mut first = state.expect();
        let mut second = state.expect();
        assert!(first.try_recv().is_err());
        state.answered();
        assert_eq!(first.try_recv(), Ok(()));
        assert_eq!(second.try_recv(), Ok(()));
    }

    // No app exists in a unit test: these guard the order and the wiring.
    #[test]
    fn a_quit_stops_the_robot_before_anything_else() {
        let source = include_str!("lib.rs");
        let body = source.split("async fn quit_sequence").nth(1).unwrap();
        let stop = body.find("remote_stop::stop_and_wait").expect("stops");
        for later in [
            "quitting.store(true",
            "close_editor_with_guard",
            "stop_link_sidecar",
        ] {
            assert!(stop < body.find(later).unwrap(), "{later}");
        }
    }

    #[test]
    fn only_the_home_window_can_answer_and_it_is_asked_when_it_loses_the_keyboard() {
        assert!(include_str!("../capabilities/home.json").contains("allow-remote-stopped"));
        assert!(!include_str!("../capabilities/editor.json").contains("allow-remote-stopped"));
        assert!(include_str!("../build.rs").contains("\"remote_stopped\""));
        let source = include_str!("lib.rs");
        assert!(source.contains("WindowEvent::Focused(false)"));
        assert!(source.contains("remote_stop::watch_menus"));
    }
}
