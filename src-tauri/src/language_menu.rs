//! The "Ngôn ngữ" entry of the app menu, and the menu's own words. The home screen owns the choice
//! (it keeps it and shares it with the editor): a click here is sent to it, and what it shows comes
//! back through `home_language`.

use tauri::menu::{CheckMenuItem, MenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager};

use crate::windows::HOME;

/// Event the home window listens to; carries `vi` or `en`.
pub const CHOSEN_EVENT: &str = "shell://language";

const VI_ID: &str = "language-vi";
const EN_ID: &str = "language-en";

/// The menu words that follow the language.
pub struct Words {
    pub home_menu: &'static str,
    pub go_home: &'static str,
    pub language_menu: &'static str,
}

pub fn words(lang: &str) -> Words {
    if lang == "en" {
        Words {
            home_menu: "Home",
            go_home: "Go to the home screen",
            language_menu: "Language",
        }
    } else {
        Words {
            home_menu: "Màn chính",
            go_home: "Về màn chính",
            language_menu: "Ngôn ngữ",
        }
    }
}

/// The language a menu entry stands for.
fn language_of(menu_id: &str) -> Option<&'static str> {
    match menu_id {
        VI_ID => Some("vi"),
        EN_ID => Some("en"),
        _ => None,
    }
}

/// The entries that change with the language.
pub struct LanguageMenu {
    home: Submenu<tauri::Wry>,
    go_home: MenuItem<tauri::Wry>,
    language: Submenu<tauri::Wry>,
    vi: CheckMenuItem<tauri::Wry>,
    en: CheckMenuItem<tauri::Wry>,
}

impl LanguageMenu {
    fn check(&self, lang: &str) {
        let _ = self.vi.set_checked(lang == "vi");
        let _ = self.en.set_checked(lang == "en");
    }
}

/// Build the language submenu and keep it, with the "Màn chính" one, to relabel later. Returns
/// the submenu to append after that one.
pub fn install(
    app: &AppHandle,
    home: &Submenu<tauri::Wry>,
    go_home: &MenuItem<tauri::Wry>,
) -> tauri::Result<Submenu<tauri::Wry>> {
    // Each language is always written in itself.
    let vi = CheckMenuItem::with_id(app, VI_ID, "Tiếng Việt", true, true, None::<&str>)?;
    let en = CheckMenuItem::with_id(app, EN_ID, "English", true, false, None::<&str>)?;
    let language = Submenu::with_items(app, words("vi").language_menu, true, &[&vi, &en])?;
    app.manage(LanguageMenu {
        home: home.clone(),
        go_home: go_home.clone(),
        language: language.clone(),
        vi,
        en,
    });
    Ok(language)
}

/// The home screen shows `lang`: the menu follows.
pub fn apply(app: &AppHandle, lang: &str) {
    let Some(menu) = app.try_state::<LanguageMenu>() else {
        return;
    };
    let words = words(lang);
    let _ = menu.home.set_text(words.home_menu);
    let _ = menu.go_home.set_text(words.go_home);
    let _ = menu.language.set_text(words.language_menu);
    menu.check(lang);
}

/// A click in the app menu. Anything but a language entry is left alone.
pub fn on_click(app: &AppHandle, menu_id: &str) {
    let Some(lang) = language_of(menu_id) else {
        return;
    };
    // The system has already toggled the clicked mark: set both, so picking the current language
    // again does not leave none marked.
    if let Some(menu) = app.try_state::<LanguageMenu>() {
        menu.check(lang);
    }
    if let Err(e) = app.emit_to(HOME, CHOSEN_EVENT, lang) {
        log::warn!("could not tell the home window the chosen language: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_language_entries_mean_a_language() {
        assert_eq!(language_of(VI_ID), Some("vi"));
        assert_eq!(language_of(EN_ID), Some("en"));
        assert_eq!(language_of("quit"), None);
    }

    #[test]
    fn the_menu_words_follow_the_language_and_default_to_vietnamese() {
        assert_eq!(words("vi").home_menu, "Màn chính");
        assert_eq!(words("en").home_menu, "Home");
        assert_eq!(words("en").language_menu, "Language");
        assert_eq!(words("").language_menu, "Ngôn ngữ");
    }
}
