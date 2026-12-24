//! A plugin without the script it puts into every page.
//!
//! `tauri-plugin-shell` is used from Rust only (the link sidecar), and `init()` has no switch for
//! its script: a click handler on the body that cancels new-window links and asks for
//! `plugin:shell|open`, which no window is allowed. Everything else of the plugin is passed on.

use tauri::ipc::Invoke;
use tauri::plugin::Plugin;
use tauri::webview::PageLoadPayload;
use tauri::{AppHandle, RunEvent, Runtime, Url, Webview, Window};

pub struct Quiet<P>(pub P);

impl<R: Runtime, P: Plugin<R>> Plugin<R> for Quiet<P> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn initialize(
        &mut self,
        app: &AppHandle<R>,
        config: serde_json::Value,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.0.initialize(app, config)
    }

    // `initialization_script` and `initialization_script_2` keep their default: none.

    fn window_created(&mut self, window: Window<R>) {
        self.0.window_created(window);
    }

    fn webview_created(&mut self, webview: Webview<R>) {
        self.0.webview_created(webview);
    }

    fn on_navigation(&mut self, webview: &Webview<R>, url: &Url) -> bool {
        self.0.on_navigation(webview, url)
    }

    fn on_page_load(&mut self, webview: &Webview<R>, payload: &PageLoadPayload<'_>) {
        self.0.on_page_load(webview, payload);
    }

    fn on_event(&mut self, app: &AppHandle<R>, event: &RunEvent) {
        self.0.on_event(app, event);
    }

    fn extend_api(&mut self, invoke: Invoke<R>) -> bool {
        self.0.extend_api(invoke)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::plugin::Plugin;

    /// The shell plugin's script cancels a click on a new-window link and asks for a command no
    /// window is allowed: "Tìm hiểu thêm" did nothing.
    #[test]
    fn the_shell_plugin_puts_no_script_into_the_pages() {
        let plain = tauri_plugin_shell::init::<tauri::Wry>();
        assert!(
            Plugin::<tauri::Wry>::initialization_script_2(&plain).is_some(),
            "the plugin has a script to leave out"
        );
        let quiet = Quiet(tauri_plugin_shell::init::<tauri::Wry>());
        assert!(Plugin::<tauri::Wry>::initialization_script_2(&quiet).is_none());
        assert!(Plugin::<tauri::Wry>::initialization_script(&quiet).is_none());
        assert_eq!(Plugin::<tauri::Wry>::name(&quiet), "shell");
    }
}
