//! The administrator policy as the window shows it: the notes on managed settings and the
//! controls that are locked. Enforcement lives with each concern, not here.

use std::sync::Arc;

use lumen_common::admin_policy::{AdminPolicy, MODES, Rules};
use lumen_platform::updater::Channel;
use lumen_provider::HarnessMode;

use crate::State;
use crate::settings::SettingsPane;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

impl State {
    /// Why `mode` cannot be selected.
    #[must_use]
    pub fn mode_lock(&self, mode: HarnessMode) -> Option<String> {
        self.shown_policy()
            .check_mode(mode.as_str())
            .is_err()
            .then(|| tr_args("admin.mode_locked", &[("value", Arg::Str(mode.label()))]))
    }

    /// True when the administrator pins the update channel.
    #[must_use]
    pub fn update_channel_locked(&self) -> bool {
        self.shown_policy().update_channel().is_some()
    }

    /// True when the administrator turned the phone companion off.
    #[must_use]
    pub fn companion_locked(&self) -> bool {
        self.shown_policy().check_companion().is_err()
    }

    /// The policy the controls show: the one in force, or a scene's when this machine has none.
    fn shown_policy(&self) -> Arc<AdminPolicy> {
        let live = lumen_common::admin_policy::current();
        match &self.host.scene_policy {
            Some(shown) if !live.is_managed() => Arc::clone(shown),
            _ => live,
        }
    }

    /// Scene: Settings > Mobile on a machine whose administrator turned the phone companion off.
    pub(crate) fn scene_settings_managed(&mut self) {
        let policy = AdminPolicy::parse(
            std::path::Path::new("/etc/lumen/policy.json"),
            r#"{"version":1,"companion":false}"#,
        );
        self.host.scene_policy = Some(Arc::new(policy));
        self.show_settings_pane(SettingsPane::Mobile);
    }

    /// The update channel to check: the pinned one, else the user's choice.
    pub(crate) fn update_channel_in_force(&self) -> Channel {
        lumen_common::admin_policy::current()
            .update_channel()
            .and_then(Channel::parse)
            .unwrap_or(self.app.updates.settings.channel)
    }

    /// Apply what the policy pins, after the stored settings have been loaded.
    pub(crate) fn enforce_admin_policy(&mut self) {
        self.enforce_admin_mode();
        self.app.updates.settings.channel = self.update_channel_in_force();
    }

    /// Take the stored mode, as far as the policy allows it.
    pub(crate) fn restore_mode(&mut self, stored: &str) {
        if let Some(mode) = HarnessMode::parse(stored) {
            self.models.mode = mode;
        }
        self.enforce_admin_mode();
    }

    /// Move to an allowed mode if the current one is not.
    pub(crate) fn enforce_admin_mode(&mut self) {
        let policy = lumen_common::admin_policy::current();
        if policy.check_mode(self.models.mode.as_str()).is_err()
            && let Some(mode) = policy
                .clamp_mode(self.models.mode.as_str())
                .and_then(HarnessMode::parse)
        {
            self.models.mode = mode;
        }
    }

    /// Say at startup that a policy file was ignored or could not be understood.
    pub(crate) fn report_admin_policy(&mut self) {
        let policy = lumen_common::admin_policy::current();
        if let Some(warning) = policy_problem(&policy) {
            self.status = StatusMessage::error(warning);
        }
    }

    /// The notes to show at the top of a settings pane, empty when nothing there is managed.
    #[must_use]
    pub fn admin_notes(&self, pane: SettingsPane) -> Vec<String> {
        notes(&self.shown_policy(), pane)
    }
}

fn policy_problem(policy: &AdminPolicy) -> Option<String> {
    let warning = policy.warning()?;
    let id = if policy.is_managed() {
        "admin.invalid"
    } else {
        "admin.ignored"
    };
    Some(tr_args(id, &[("detail", Arg::Str(&warning))]))
}

fn listed(items: &[String]) -> String {
    if items.is_empty() {
        tr("admin.none")
    } else {
        items.join(", ")
    }
}

fn note(id: &str, items: &[String]) -> String {
    tr_args(id, &[("list", Arg::Str(&listed(items)))])
}

fn notes(policy: &AdminPolicy, pane: SettingsPane) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(problem) = policy_problem(policy) {
        out.push(problem);
    }
    if let Some(rules) = policy.rules() {
        pane_notes(rules, pane, &mut out);
        if !out.is_empty() {
            out.insert(0, tr("admin.managed"));
        }
    }
    out
}

fn pane_notes(rules: &Rules, pane: SettingsPane, out: &mut Vec<String>) {
    match pane {
        SettingsPane::Agent | SettingsPane::Accounts => {
            if rules.web_search == Some(false) && pane == SettingsPane::Agent {
                out.push(tr("admin.web_search_off"));
            }
            if let Some(modes) = &rules.permission_modes {
                let modes: Vec<String> = MODES
                    .iter()
                    .filter(|mode| modes.iter().any(|allowed| allowed == *mode))
                    .filter_map(|mode| HarnessMode::parse(mode))
                    .map(|mode| mode.label().to_owned())
                    .collect();
                out.push(note("admin.modes", &modes));
            }
            let blocked: Vec<String> = rules
                .denied_tools
                .iter()
                .chain(&rules.denied_commands)
                .cloned()
                .collect();
            if !blocked.is_empty() {
                out.push(note("admin.tools", &blocked));
            }
            if let Some(providers) = &rules.providers {
                out.push(note("admin.providers", providers));
            }
            if let Some(urls) = &rules.base_urls {
                out.push(note("admin.base_urls", urls));
            }
        }
        SettingsPane::Mcp => {
            if let Some(servers) = &rules.mcp_servers {
                let names: Vec<String> = servers.iter().map(|server| server.name.clone()).collect();
                out.push(note("admin.mcp", &names));
            }
        }
        SettingsPane::Mobile => {
            if rules.companion == Some(false) {
                out.push(tr("admin.companion_off"));
            }
        }
        SettingsPane::Remote => {
            if let Some(hosts) = &rules.remote_hosts {
                out.push(note("admin.remote_hosts", hosts));
            }
        }
        SettingsPane::About | SettingsPane::General => {
            if let Some(channel) = &rules.update_channel {
                out.push(tr_args("admin.channel", &[("value", Arg::Str(channel))]));
            }
        }
        _ => {}
    }
}

/// Whether the administrator lets `program` run with these `ssh` arguments.
pub(crate) fn check_ssh(program: &str, args: &[String]) -> Result<(), String> {
    lumen_common::admin_policy::current().check_ssh_with(program, args)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use lumen_common::admin_policy::{AdminPolicy, scoped};
    use lumen_common::testutil::TestDir;

    use super::*;

    fn policy(body: &str) -> AdminPolicy {
        AdminPolicy::parse(Path::new("/policy.json"), body)
    }

    fn state(dir: &TestDir) -> State {
        State::headless_with_data_dir(dir.join("data"))
    }

    #[test]
    fn a_locked_mode_stays_locked_through_every_control() {
        let _policy = scoped(policy(
            r#"{"version":1,"permissionModes":["plan","accept-edits"]}"#,
        ));
        let dir = TestDir::with_prefix("lumen-admin", "modes");
        let mut state = state(&dir);
        // The default, `build`, is not allowed: the stricter `plan` takes its place.
        assert_eq!(state.models.mode, HarnessMode::Plan);
        state.select_mode(HarnessMode::Full);
        assert_eq!(state.models.mode, HarnessMode::Plan);
        state.cycle_mode();
        assert_eq!(state.models.mode, HarnessMode::AcceptEdits);
        state.cycle_mode();
        assert_eq!(state.models.mode, HarnessMode::Plan);
        assert!(state.mode_lock(HarnessMode::Build).is_some());
        assert!(state.admin_notes(SettingsPane::Agent).len() >= 2);
        assert!(state.admin_notes(SettingsPane::Appearance).is_empty());
    }

    #[test]
    fn the_managed_settings_scene_locks_the_screen_and_never_loosens_the_system_policy() {
        let dir = TestDir::with_prefix("lumen-admin", "scene");
        let mut shown = state(&dir);
        assert!(shown.apply_scene("settings-managed"));
        assert!(shown.companion_locked());
        assert!(shown.admin_notes(SettingsPane::Mobile).len() >= 2);

        let _policy = scoped(policy(r#"{"version":1,"permissionModes":["plan"]}"#));
        assert!(!shown.companion_locked());
        assert!(shown.mode_lock(HarnessMode::Build).is_some());
    }

    #[test]
    fn a_pinned_channel_cannot_be_changed() {
        let _policy = scoped(policy(r#"{"version":1,"updateChannel":"stable"}"#));
        let dir = TestDir::with_prefix("lumen-admin", "channel");
        let mut state = state(&dir);
        state.set_update_channel(Channel::Beta);
        assert_eq!(state.update_settings().channel, Channel::Stable);
        assert_eq!(state.update_channel_in_force(), Channel::Stable);
        assert!(!state.admin_notes(SettingsPane::About).is_empty());
        let refused = lumen_platform::updater::check(
            "http://127.0.0.1:1/feed",
            Channel::Beta,
            &lumen_platform::version::Version::parse("1.0.0").unwrap(),
            None,
        );
        assert!(refused.unwrap_err().to_string().contains("administrator"));
    }

    #[test]
    fn a_broken_policy_is_announced_and_closes_the_phone_and_ssh() {
        let _policy = scoped(policy("{"));
        let dir = TestDir::with_prefix("lumen-admin", "broken");
        let state = state(&dir);
        assert!(!state.admin_notes(SettingsPane::Appearance).is_empty());
        assert!(check_ssh("/nonexistent/ssh", &["--".into(), "host".into()]).is_err());
        let started = lumen_companion::pwa::start(lumen_companion::pwa::CompanionConfig {
            bind: "127.0.0.1:0".to_owned(),
            data_dir: dir.join("data"),
            workspace: dir.join("data"),
            insecure_http: true,
            tls_proxy: false,
        });
        assert!(started.unwrap_err().contains("is invalid"));
    }
}
