//! Makes the system's own "quit this app" request (Dock > Quit, log out, shut down, a quit
//! Apple event) go through the same unsaved-work check as Cmd+Q.
//!
//! macOS asks the application delegate `applicationShouldTerminate:` before ending an app. The
//! delegate here is tao's, and it does not implement that method, so AppKit answers "yes" and the
//! process ends at once, with no chance to ask about unsaved work. Neither tao nor Tauri expose
//! a hook for it, so this adds the method to the delegate's class at start-up.
//!
//! The method answers `NSTerminateLater`, runs the normal quit sequence, and tells AppKit the
//! outcome with `replyToApplicationShouldTerminate:`: "stay" cancels the quit (a log out is
//! cancelled too, which is the standard thing for an app with unsaved work), "go" lets it proceed.

use std::ffi::c_char;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;

use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::NSApplication;
use tauri::{AppHandle, Manager};

use crate::LinkSidecarState;

/// `NSApplicationTerminateReply` values.
const TERMINATE_NOW: usize = 1;
const TERMINATE_LATER: usize = 2;

static APP: OnceLock<AppHandle> = OnceLock::new();

/// `-applicationShouldTerminate:` for tao's delegate. Runs on the main thread.
extern "C" fn should_terminate(_this: &AnyObject, _cmd: Sel, _sender: *mut AnyObject) -> usize {
    let Some(app) = APP.get() else {
        return TERMINATE_NOW;
    };
    // Our own shutdown already ran (it ends in `exit`): nothing left to ask.
    if app
        .state::<LinkSidecarState>()
        .closing
        .load(Ordering::SeqCst)
    {
        return TERMINATE_NOW;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let proceed = crate::quit_sequence(&app).await;
        let handle = app.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(proceed);
            }
        });
    });
    TERMINATE_LATER
}

/// Adds `applicationShouldTerminate:` to the application delegate's class. Must run on the main
/// thread after the event loop has created the delegate (Tauri's `setup` does). Logs and leaves
/// the old behaviour (quit without asking) if that cannot be done.
pub fn install(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(mtm) = MainThreadMarker::new() else {
        log::error!("terminate guard: not on the main thread");
        return;
    };
    let Some(delegate) = NSApplication::sharedApplication(mtm).delegate() else {
        log::error!("terminate guard: the application has no delegate");
        return;
    };
    let object: &AnyObject = delegate.as_ref();
    let class: &AnyClass = object.class();
    let selector = sel!(applicationShouldTerminate:);
    if class.instance_method(selector).is_some() {
        // Someone (a newer tao) already handles it; do not replace theirs.
        log::info!("terminate guard: the delegate already implements {selector}");
        return;
    }
    // SAFETY: `should_terminate` matches the signature encoded below
    // (`NSUInteger (id self, SEL, id sender)`), and the class is tao's own delegate class.
    let added = unsafe {
        let imp: Imp = std::mem::transmute(
            should_terminate as extern "C" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
        );
        class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            selector,
            imp,
            c"Q@:@".as_ptr() as *const c_char,
        )
    };
    if !added.as_bool() {
        log::error!("terminate guard: could not add {selector} to the delegate");
    }
}
