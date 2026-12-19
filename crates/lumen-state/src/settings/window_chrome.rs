//! Window chrome preferences: where the application menu bar lives, and the translucent window.

use serde::{Deserialize, Serialize};

use super::prefs::Prefs;
use crate::State;
use crate::status::StatusMessage;
use lumen_input::{GlassPhase, GlassStatus};

const DESCRIPTION_ID: &str = "settings.window_translucency_description";

/// The catalogue message for a host report. Codes are the host's (`lumen_framework::GLASS_BACKEND_CODES` and `GLASS_BLOCKER_CODES`);
/// `mac-vibrancy` keeps the plain description, which already says how it blurs there.
fn glass_message_id(status: GlassStatus) -> String {
    let code = status.code.replace('-', "_");
    match status.phase {
        GlassPhase::NeedsRestart => "settings.window_translucency_restart".to_owned(),
        GlassPhase::Available | GlassPhase::Active if code == "mac_vibrancy" => {
            DESCRIPTION_ID.to_owned()
        }
        GlassPhase::Available | GlassPhase::Active => {
            format!("settings.window_translucency_via_{code}")
        }
        GlassPhase::Unavailable if code == "unsupported_os" => {
            "settings.window_translucency_unavailable".to_owned()
        }
        GlassPhase::Unavailable => format!("settings.window_translucency_blocked_{code}"),
    }
}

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

    /// The stored translucency preference, read before any `State` exists: Windows and Linux
    /// create the window transparent only when it is on at launch.
    #[must_use]
    pub fn window_translucency_at_launch() -> bool {
        Self::translucency_preference_in(&crate::default_data_dir())
    }

    /// The stored translucency preference in `dir` (off when the file is absent or damaged).
    pub(crate) fn translucency_preference_in(dir: &std::path::Path) -> bool {
        Prefs::load(dir).window_translucency
    }

    /// What the window host says about translucency here, once it has probed the system.
    #[must_use]
    pub fn window_glass_status(&self) -> Option<GlassStatus> {
        self.menu.app_menu.glass_status
    }

    /// The window host reports what the system can do, and why not. Honest status for Settings.
    pub fn set_window_glass_status(&mut self, status: GlassStatus) {
        self.menu.app_menu.glass_status = Some(status);
    }

    /// Whether translucency can work on this system (`true` until the host says otherwise).
    #[must_use]
    pub fn window_translucency_supported(&self) -> bool {
        self.window_glass_status()
            .is_none_or(GlassStatus::supported)
    }

    /// Catalogue id of the Appearance row's description: the plain description until the host
    /// reports, then how it blurs here, that it needs a restart, or why it cannot.
    #[must_use]
    pub fn window_translucency_description_id(&self) -> String {
        self.window_glass_status()
            .map_or_else(|| DESCRIPTION_ID.to_owned(), glass_message_id)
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
