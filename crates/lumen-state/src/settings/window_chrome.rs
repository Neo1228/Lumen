//! Window chrome preferences: where the application menu bar lives, and the translucent window.

use serde::{Deserialize, Serialize};

use super::prefs::Prefs;
use crate::State;
use crate::status::StatusMessage;

/// Where the File, Edit, View, Go, Window and Help menus are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuBarMode {
    /// The system menu bar (macOS). Where there is none, the in-window bar is drawn instead.
    Native,
    /// A bar drawn at the top of the window.
    InWindow,
    /// No menu bar; the command palette keeps every command.
    Hidden,
}

impl Default for MenuBarMode {
    /// macOS uses its menu bar; every other platform draws the bar in the window.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Native
        } else {
            Self::InWindow
        }
    }
}

impl MenuBarMode {
    /// Every mode, in the order the setting lists them.
    pub const ALL: [Self; 3] = [Self::Native, Self::InWindow, Self::Hidden];

    /// Modes this platform can show: the system bar exists on macOS only.
    #[must_use]
    pub fn available() -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|mode| *mode != Self::Native || cfg!(target_os = "macos"))
            .collect()
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Native => "Native",
            Self::InWindow => "In window",
            Self::Hidden => "Hidden",
        }
    }
}

/// Preference files written before the three-way setting stored `"menu_bar": false` to hide the
/// bar. Keep that choice when the file has no `menu_bar_mode` yet.
pub(super) fn apply_legacy_menu_bar(text: &str, prefs: &mut Prefs) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    if value.get("menu_bar_mode").is_none()
        && value.get("menu_bar") == Some(&serde_json::Value::Bool(false))
    {
        prefs.menu_bar_mode = MenuBarMode::Hidden;
    }
}

impl State {
    /// The chosen menu bar placement.
    #[must_use]
    pub fn menu_bar_mode(&self) -> MenuBarMode {
        self.settings_ui.prefs.menu_bar_mode
    }

    /// Choose where the menu bar lives; persisted in `preferences.json`.
    pub fn set_menu_bar_mode(&mut self, mode: MenuBarMode) {
        if self.settings_ui.prefs.menu_bar_mode == mode {
            return;
        }
        self.settings_ui.prefs.menu_bar_mode = mode;
        if mode != MenuBarMode::InWindow {
            self.close_app_menu();
        }
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr(match mode {
            MenuBarMode::Native => "state.msg.menu_bar_native",
            MenuBarMode::InWindow => "state.msg.menu_bar_shown",
            MenuBarMode::Hidden => {
                "state.msg.menu_bar_hidden_command_palette_cmd_ctrl_k_still_available"
            }
        }));
    }

    /// Whether the window asks for a translucent, blurred background (preference).
    #[must_use]
    pub fn window_translucency(&self) -> bool {
        self.settings_ui.prefs.window_translucency
    }

    /// Whether translucency can work on this platform (a blurred backdrop behind the window).
    #[must_use]
    pub const fn window_translucency_supported() -> bool {
        cfg!(target_os = "macos")
    }

    /// Turn the translucent window on or off; persisted in `preferences.json`.
    pub fn set_window_translucency(&mut self, on: bool) {
        if self.settings_ui.prefs.window_translucency == on {
            return;
        }
        self.settings_ui.prefs.window_translucency = on;
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr(if on {
            "state.msg.window_translucency_on"
        } else {
            "state.msg.window_translucency_off"
        }));
    }

    /// The window host reports whether the translucent window is really in effect.
    pub fn set_window_glass_active(&mut self, active: bool) {
        self.menu.app_menu.glass_active = active;
    }

    /// The translucent window is in effect: chrome surfaces are painted with alpha.
    #[must_use]
    pub fn window_glass_active(&self) -> bool {
        self.menu.app_menu.glass_active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_serialize_as_kebab_case_words() {
        assert_eq!(
            serde_json::to_string(&MenuBarMode::InWindow).unwrap_or_default(),
            "\"in-window\""
        );
        let native: Result<MenuBarMode, _> = serde_json::from_str("\"native\"");
        assert_eq!(native.ok(), Some(MenuBarMode::Native));
    }

    #[test]
    fn only_macos_offers_the_native_bar() {
        let modes = MenuBarMode::available();
        assert_eq!(
            modes.contains(&MenuBarMode::Native),
            cfg!(target_os = "macos")
        );
        assert!(modes.contains(&MenuBarMode::InWindow));
        assert!(modes.contains(&MenuBarMode::Hidden));
    }

    #[test]
    fn a_legacy_hidden_bar_stays_hidden_and_a_new_choice_wins() {
        let mut prefs = Prefs::default();
        apply_legacy_menu_bar(r#"{"menu_bar": false}"#, &mut prefs);
        assert_eq!(prefs.menu_bar_mode, MenuBarMode::Hidden);

        let mut prefs = Prefs::default();
        apply_legacy_menu_bar(r#"{"menu_bar": true}"#, &mut prefs);
        assert_eq!(prefs.menu_bar_mode, MenuBarMode::default());

        let mut prefs = Prefs::default();
        apply_legacy_menu_bar(
            r#"{"menu_bar": false, "menu_bar_mode": "in-window"}"#,
            &mut prefs,
        );
        assert_eq!(prefs.menu_bar_mode, MenuBarMode::default());
    }
}
