//! Settings scenes for visual passes: seeded hosts, and one scene whose pane, language, theme and
//! density come from the environment so every pane can be captured in every combination.

use super::{Density, Lang, SettingsPane};
use crate::State;
use crate::settings::experimental::RemoteHost;

impl State {
    /// The Remote hosts pane with two saved hosts, one with a long label.
    pub(crate) fn scene_settings_remote(&mut self) {
        self.app.settings_ui.workflow.remote_hosts = vec![
            RemoteHost {
                label: "Build machine".to_owned(),
                host: "build.internal".to_owned(),
                port: Some(2222),
                ..RemoteHost::default()
            },
            RemoteHost {
                label: "Staging server in the Seoul data centre with a very long label".to_owned(),
                host: "10.20.30.40".to_owned(),
                port: Some(2200),
                ..RemoteHost::default()
            },
        ];
        self.show_settings_pane(SettingsPane::Remote);
    }

    /// The Privacy pane with a fixed data size: the live measurement walks the data directory,
    /// whose size moves while the scene renders, so the scene keeps it from starting.
    pub(crate) fn scene_settings_privacy(&mut self) {
        self.app.settings_ui.privacy.loading = true;
        self.show_settings_pane(SettingsPane::Privacy);
        let privacy = &mut self.app.settings_ui.privacy;
        privacy.bytes = Some(22_528);
        privacy.truncated = false;
        privacy.loading = false;
    }

    /// `LUMEN_SCENE_PANE` (slug), `LUMEN_SCENE_LANG` (`ko`), `LUMEN_SCENE_THEME` (`light`) and
    /// `LUMEN_SCENE_DENSITY` (`compact`) pick the combination; unset values keep the defaults.
    pub(crate) fn scene_settings_pass(&mut self) {
        let var = |name: &str| lumen_common::proc::login_env::var(name).unwrap_or_default();
        if var("LUMEN_SCENE_LANG") == "ko" {
            self.set_language(Lang::Ko);
        }
        if var("LUMEN_SCENE_THEME") == "light" {
            self.set_theme(false);
        }
        if var("LUMEN_SCENE_DENSITY") == "compact" {
            self.set_density(Density::Compact);
        }
        // Switching theme or density posts a status note; a pane capture should not show it.
        self.status = crate::status::StatusMessage::ready();
        let pane = SettingsPane::parse(&var("LUMEN_SCENE_PANE")).unwrap_or(SettingsPane::General);
        if pane == SettingsPane::Remote {
            self.scene_settings_remote();
        } else {
            self.show_settings_pane(pane);
        }
        if pane == SettingsPane::Agent && !var("LUMEN_SCENE_ORCH").is_empty() {
            self.scene_orchestration_check(var("LUMEN_SCENE_ORCH") == "missing");
        }
        match var("LUMEN_SCENE_SUB").as_str() {
            "folder" => self.settings_open_sub(crate::SettingsSub::WorkspaceFolder),
            "worktrees" => self.settings_open_sub(crate::SettingsSub::Worktrees),
            "open-in" => self.settings_open_sub(crate::SettingsSub::OpenIn),
            "editor-diffs" => self.settings_open_sub(crate::SettingsSub::EditorDiffs),
            _ => {}
        }
        if var("LUMEN_SCENE_NAV") == "1" {
            self.settings_toggle_nav();
        }
        match var("LUMEN_SCENE_SELECT").as_str() {
            "language" => {
                self.store.clock.freeze();
                self.show_settings_anchor(SettingsPane::General, "language");
                self.settings_toggle_select("language");
            }
            "colour-theme" => {
                self.store.clock.freeze();
                self.show_settings_pane(SettingsPane::Appearance);
                self.settings_toggle_select("theme-dark-slot");
            }
            _ => {}
        }
    }
}
