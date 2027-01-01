//! Defaults edited in the Agents, Chat, Git, Automations panes: what permission an agent CLI
//! launches with, which CLI is the default, folder trust, chat resume, account switching and the
//! pull request defaults. They live in `pane_prefs.json` beside `preferences.json`.

use crate::persist::SharedSettings;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::State;

mod migrate;
mod model;
mod state_setters;
pub use model::{AgentPermission, PanePrefs, supports_permission};
#[cfg(test)]
pub(crate) use state_setters::convert_eol;
pub(crate) use state_setters::ymd;

/// Render a chord for comparison with the configured kill-switch chord.
fn chord_to_text(chord: lumen_input::Chord) -> String {
    let mut parts = Vec::new();
    if chord.mods.cmd {
        parts.push("cmd");
    }
    if chord.mods.alt {
        parts.push("alt");
    }
    if chord.mods.shift {
        parts.push("shift");
    }
    let key = match chord.key {
        lumen_input::ChordKey::Left => "left".to_owned(),
        lumen_input::ChordKey::Right => "right".to_owned(),
        lumen_input::ChordKey::Up => "arrowup".to_owned(),
        lumen_input::ChordKey::Down => "arrowdown".to_owned(),
        lumen_input::ChordKey::Home => "home".to_owned(),
        lumen_input::ChordKey::End => "end".to_owned(),
        lumen_input::ChordKey::PageUp => "pageup".to_owned(),
        lumen_input::ChordKey::PageDown => "pagedown".to_owned(),
        lumen_input::ChordKey::Backspace => "delete".to_owned(),
        lumen_input::ChordKey::Delete => "delete".to_owned(),
        lumen_input::ChordKey::Enter => "return".to_owned(),
        lumen_input::ChordKey::Insert => "insert".to_owned(),
        lumen_input::ChordKey::F(n) => format!("f{n}"),
        lumen_input::ChordKey::Char(ch) => ch.to_string(),
    };
    parts.push(&key);
    parts.join("+")
}

const FILE: &str = "pane_prefs.json";
const MAX_BYTES: u64 = 64 * 1024;
const TEMPLATE_MAX: usize = 80;

/// Branch name templates offered in Settings (empty is the branch prefix).
pub const BRANCH_TEMPLATES: [&str; 4] = ["", "{user}/{name}", "{date}-{name}", "feature/{name}"];

impl PanePrefs {
    /// What the `lumen emulator` commands read from the data directory.
    pub(crate) fn emulator_settings(&self) -> lumen_platform::emulator::EmulatorSettings {
        lumen_platform::emulator::EmulatorSettings {
            enabled: self.mobile_emulator_enabled,
            opening: lumen_platform::emulator::OpeningMode::from_index(self.mobile_emulator_open),
            default_device: self.mobile_emulator_device.clone(),
        }
    }

    /// Mirror the emulator switches to `dir`, so the CLI (another process) follows Settings.
    /// Writes only when the file would change.
    pub(crate) fn sync_emulator_settings(&self, dir: &Path) {
        let wanted = self.emulator_settings();
        if lumen_platform::emulator::EmulatorSettings::load(dir) != wanted {
            let _ = wanted.save(dir);
        }
    }

    /// Hand the proxy settings to the shared HTTP client helper, so every agent built from now on
    /// goes through it. An invalid URL leaves no proxy (never a stale one).
    pub(crate) fn apply_http_proxy(&self) {
        // An invalid URL is rejected when typed (see `set_http_proxy_url`); a hand-edited file
        // simply yields a direct connection.
        let _ = lumen_common::net_proxy::configure(&self.http_proxy_url, &self.http_proxy_bypass);
        lumen_common::net_tls::set_post_quantum(!self.tls_disable_post_quantum);
    }

    /// Push the browser settings that live outside the panel: which profile new browsers launch
    /// with (shared Default, or one per worktree).
    fn apply_browser_runtime(&self) {
        lumen_integrations::browser::set_shared_profile(self.browser_profile_new_tabs == 0);
    }

    /// Hand the settings that live outside this record to their owners.
    pub(crate) fn apply_runtime(&self, dir: &Path) {
        lumen_provider::set_shared_processes(self.mcp_share_process);
        lumen_provider::set_deferred_mcp_tools(self.mcp_defer_tools);
        self.apply_browser_runtime();
        self.apply_http_proxy();
        self.sync_emulator_settings(dir);
    }

    /// The permission `agent` launches with.
    #[must_use]
    pub fn permission_for(&self, agent: &str) -> AgentPermission {
        self.permission_overrides
            .get(lumen_agents::canonical_id(agent))
            .copied()
            .unwrap_or(self.permission)
    }

    #[must_use]
    pub fn agent_enabled(&self, agent: &str) -> bool {
        !self
            .disabled_agents
            .contains(lumen_agents::canonical_id(agent))
    }

    /// A new branch name from the template; `None` when no template is set.
    #[must_use]
    pub fn branch_from_template(&self, name: &str, date: &str, user: &str) -> Option<String> {
        let template = self.branch_template.trim();
        if template.is_empty() {
            return None;
        }
        Some(
            template
                .replace("{name}", name)
                .replace("{date}", date)
                .replace("{user}", user),
        )
    }
}

/// True when `text` can be a branch name template: printable, no spaces, no `..`, not ending in `/`.
#[must_use]
pub fn valid_branch_template(text: &str) -> bool {
    let text = text.trim();
    text.is_empty()
        || (text.chars().count() <= TEMPLATE_MAX
            && text.contains("{name}")
            && !text.contains("..")
            && !text.starts_with(['/', '-'])
            && !text.ends_with(['/', '.'])
            && text.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '{' | '}')
            }))
}

impl SharedSettings for PanePrefs {
    const FILE: &'static str = FILE;
    const MAX_BYTES: u64 = MAX_BYTES;

    fn shared_file(&mut self) -> &mut lumen_core::fsutil::SharedFile {
        &mut self.file
    }

    fn parse(text: &str) -> Option<Self> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_needs_name_and_safe_chars() {
        assert!(valid_branch_template(""));
        assert!(valid_branch_template("{user}/{name}"));
        assert!(!valid_branch_template("nope"));
        assert!(!valid_branch_template("a b/{name}"));
        let prefs = PanePrefs {
            branch_template: "{date}-{name}".into(),
            ..PanePrefs::default()
        };
        assert_eq!(
            prefs
                .branch_from_template("fix", "20240229", "me")
                .as_deref(),
            Some("20240229-fix")
        );
    }

    #[test]
    fn one_bad_field_keeps_the_other_fields() {
        let text = r#"{"permission": "bogus", "pr_draft": true, "gone": 1}"#;
        let prefs = PanePrefs::from_json_keeping_valid_fields(text);
        assert!(prefs.pr_draft);
        assert_eq!(prefs.permission, PanePrefs::default().permission);
        assert_eq!(
            PanePrefs::from_json_keeping_valid_fields("not json"),
            PanePrefs::default()
        );
    }

    #[test]
    fn the_settings_file_can_leave_out_the_post_quantum_group() {
        let offered = || {
            lumen_common::net_tls::provider()
                .kx_groups
                .iter()
                .any(|group| u16::from(group.name()) == 0x11ec)
        };
        let file = r#"{"tls_disable_post_quantum": true}"#;
        let prefs: PanePrefs = serde_json::from_str(file).expect("settings file");
        prefs.apply_http_proxy();
        assert!(!offered());
        PanePrefs::default().apply_http_proxy();
        assert!(offered());
    }

    #[test]
    fn proxy_url_is_validated_and_saved_trimmed() {
        let dir = lumen_common::testutil::TestDir::new("prefs-proxy");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        assert!(!state.set_http_proxy_url("ftp://proxy:21"));
        assert!(!state.set_http_proxy_url("proxy-without-scheme"));
        assert_eq!(state.pane_prefs().http_proxy_url, "");
        assert!(state.set_http_proxy_url("  http://user:pw@proxy.local:3128 "));
        assert_eq!(
            state.pane_prefs().http_proxy_url,
            "http://user:pw@proxy.local:3128"
        );
        assert!(state.set_http_proxy_url(""), "empty clears the proxy");
        assert_eq!(state.pane_prefs().http_proxy_url, "");
    }

    #[test]
    fn scrollback_custom_follows_the_stored_rows() {
        let dir = lumen_common::testutil::TestDir::new("prefs-scrollback");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        state.set_terminal_scrollback(10_000);
        assert!(!state.terminal_scrollback_is_custom());
        state.set_terminal_scrollback(7_777);
        assert!(
            state.terminal_scrollback_is_custom(),
            "a count that is no preset reads as Custom even without the flag"
        );
        state.set_terminal_scrollback(25_000);
        assert!(!state.terminal_scrollback_is_custom());
        state.set_terminal_scrollback_custom(true);
        assert!(state.terminal_scrollback_is_custom());
    }

    #[test]
    fn predictive_echo_settings_reach_remote_sessions_only() {
        use lumen_terminal::terminal::{PredictMode, PredictStyle};
        let dir = lumen_common::testutil::TestDir::new("prefs-predict");
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Off, PredictStyle::Underline)
        );
        state.set_terminal_predict_remote(1);
        state.set_terminal_predicted_style(1);
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Auto, PredictStyle::Dim)
        );
        state.set_terminal_predict_remote(2);
        state.set_terminal_predicted_style(2);
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Always, PredictStyle::Plain)
        );
        // Out-of-range indexes clamp to the last choice.
        state.set_terminal_predict_remote(9);
        assert_eq!(state.pane_prefs().terminal_predict_remote, 2);
    }
}
