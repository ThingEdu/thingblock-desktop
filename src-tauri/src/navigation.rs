//! Which URLs a webview of this app may load, and what happens to the rest.
//!
//! The app serves its own pages from one origin (`tauri://localhost`, or
//! `http(s)://tauri.localhost` on Windows) and, in `tauri dev`, from two dev servers. A link that
//! leads anywhere else must not replace the app page or open an app window: it goes to the
//! system browser, where the user can see the address.

use tauri::Url;

/// What to do with a navigation or a new-window request.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Let the webview load it.
    Allow,
    /// Refuse it and open the address in the system browser.
    OpenExternally,
    /// Refuse it, do nothing else.
    Block,
}

/// Dev-server origins that count as the app while `tauri dev` runs.
const DEV_HOSTS: [(&str, u16); 2] = [("localhost", 1420), ("localhost", 8601)];

pub fn decide(url: &Url, dev: bool) -> Decision {
    match url.scheme() {
        "tauri" => Decision::Allow,
        // Pages the editor builds itself (downloads, previews).
        "blob" | "data" | "about" => Decision::Allow,
        "http" | "https" => {
            let host = url.host_str().unwrap_or_default();
            if host == "tauri.localhost" {
                return Decision::Allow;
            }
            if dev
                && DEV_HOSTS
                    .iter()
                    .any(|(h, p)| *h == host && url.port() == Some(*p))
            {
                return Decision::Allow;
            }
            Decision::OpenExternally
        }
        _ => Decision::Block,
    }
}

#[cfg(test)]
mod tests {
    /// "Tìm hiểu thêm" of the editor's library did nothing: the opener plugin caught the click and
    /// asked for a command no window is allowed to call.
    #[test]
    fn a_link_of_the_editor_reaches_the_browser_through_the_new_window_handler() {
        let app = include_str!("lib.rs");
        assert!(app.contains(".open_js_links_on_click(false)"));
        assert!(!app.contains("tauri_plugin_opener::init()"));
        assert!(include_str!("windows.rs").contains(".on_new_window("));
        assert!(!include_str!("../capabilities/editor.json").contains("opener:"));
        // The shell plugin does the same with a handler of its own.
        assert!(app.contains(".plugin(quiet_plugin::Quiet(tauri_plugin_shell::init()))"));
        // The editor's "Giới thiệu" asks for the app's version.
        assert!(include_str!("../capabilities/editor.json").contains("\"core:default\""));
    }

    use super::*;

    fn d(url: &str, dev: bool) -> Decision {
        decide(&Url::parse(url).unwrap(), dev)
    }

    #[test]
    fn app_origins_are_allowed() {
        assert_eq!(
            d("tauri://localhost/editor/index.html", false),
            Decision::Allow
        );
        assert_eq!(
            d("http://tauri.localhost/index.html", false),
            Decision::Allow
        );
        assert_eq!(
            d("https://tauri.localhost/index.html", false),
            Decision::Allow
        );
        assert_eq!(d("blob:tauri://localhost/abc", false), Decision::Allow);
    }

    #[test]
    fn dev_servers_are_allowed_only_in_dev() {
        assert_eq!(d("http://localhost:8601/", true), Decision::Allow);
        assert_eq!(d("http://localhost:1420/", true), Decision::Allow);
        assert_eq!(d("http://localhost:8601/", false), Decision::OpenExternally);
        assert_eq!(d("http://localhost:9999/", true), Decision::OpenExternally);
    }

    #[test]
    fn web_links_go_to_the_system_browser() {
        assert_eq!(
            d("https://github.com/ThingEdu", false),
            Decision::OpenExternally
        );
        assert_eq!(
            d("http://tauri.localhost.evil.example/", false),
            Decision::OpenExternally
        );
    }

    #[test]
    fn other_schemes_are_blocked() {
        assert_eq!(d("file:///etc/passwd", false), Decision::Block);
        assert_eq!(d("javascript:alert(1)", false), Decision::Block);
        assert_eq!(d("ftp://example.com/", false), Decision::Block);
    }
}
