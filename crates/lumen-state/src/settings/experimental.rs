//! Feature flags, saved SSH hosts and the default base branch: the settings that live in
//! `workflow.json` next to the Tasks and Git defaults but have their own pane.

use serde::{Deserialize, Serialize};

use super::{MenuBarMode, SettingsField};
use crate::State;
use crate::status::StatusMessage;

/// Most saved hosts.
pub const MAX_REMOTE_HOSTS: usize = 32;
/// Port `lumen remote` listens on unless `--bind` says otherwise.
pub const DEFAULT_REMOTE_PORT: u16 = 2222;
/// The account every `lumen remote` server accepts.
pub const REMOTE_USER: &str = "lumen";

/// One switchable feature. Each flag reads and writes a real preference, so the registry is the
/// single place that lists what can be turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeatureFlag {
    /// The system menu bar (macOS); off draws the menus inside the window.
    NativeMenu,
    /// Blur the desktop behind the window chrome (macOS, Windows 11, KDE Wayland, KWin on X11).
    Translucency,
    /// More than one window process on this data folder.
    MultiWindow,
    /// The guided product tour and its entry points.
    Tour,
    /// Floating animated pet in the bottom-right corner.
    Pet,
    /// Agent dashboard board and separate window.
    AgentDashboard,
    /// Stop idle background agent terminals after a delay.
    Hibernate,
    /// Shared Codex server process for matching chats.
    SharedCodexServers,
    /// Bun AOT runtime download.
    BunAotRuntime,
    /// Icon rail on the left edge.
    AppRail,
    /// Unified activity inbox.
    ActivityCenter,
    /// New worktree card layout.
    NewWorktreeCardStyle,
    /// Worktree card v2.
    WorktreeCardV2,
    /// Ephemeral virtual machines.
    EphemeralVms,
    /// Orchestration panel in the app rail.
    OrchestrationPanel,
    /// Mobile companion entry point.
    Mobile,
}

impl FeatureFlag {
    /// Every flag in the order the Experimental pane lists them.
    pub const ALL: [Self; 16] = [
        Self::NativeMenu,
        Self::Translucency,
        Self::MultiWindow,
        Self::Tour,
        Self::Pet,
        Self::AgentDashboard,
        Self::Hibernate,
        Self::SharedCodexServers,
        Self::BunAotRuntime,
        Self::AppRail,
        Self::ActivityCenter,
        Self::NewWorktreeCardStyle,
        Self::WorktreeCardV2,
        Self::EphemeralVms,
        Self::OrchestrationPanel,
        Self::Mobile,
    ];

    /// Stable id: the row anchor and the key stored in `workflow.json`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::NativeMenu => "native-menu",
            Self::Translucency => "translucency",
            Self::MultiWindow => "multi-window",
            Self::Tour => "tour",
            Self::Pet => "pet",
            Self::AgentDashboard => "agent-dashboard",
            Self::Hibernate => "hibernate",
            Self::SharedCodexServers => "shared-codex-servers",
            Self::BunAotRuntime => "bun-aot-runtime",
            Self::AppRail => "app-rail",
            Self::ActivityCenter => "activity-center",
            Self::NewWorktreeCardStyle => "new-worktree-card-style",
            Self::WorktreeCardV2 => "worktree-card-v2",
            Self::EphemeralVms => "ephemeral-vms",
            Self::OrchestrationPanel => "orchestration-panel",
            Self::Mobile => "mobile",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::NativeMenu => "Native menu bar",
            Self::Translucency => "Translucent window",
            Self::MultiWindow => "Multiple windows",
            Self::Tour => "Product tour",
            Self::Pet => "Pet",
            Self::AgentDashboard => "Agent dashboard",
            Self::Hibernate => "Put idle agents to sleep",
            Self::SharedCodexServers => "Shared Codex servers",
            Self::BunAotRuntime => "Bun AOT runtime",
            Self::AppRail => "App rail",
            Self::ActivityCenter => "Activity Center",
            Self::NewWorktreeCardStyle => "New worktree card style",
            Self::WorktreeCardV2 => "Worktree card v2",
            Self::EphemeralVms => "Ephemeral VMs",
            Self::OrchestrationPanel => "Orchestration panel",
            Self::Mobile => "Mobile",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::NativeMenu => {
                "Show the File, Edit and View menus in the system menu bar. Off draws them in the window."
            }
            Self::Translucency => "Blur the desktop behind the sidebar and header.",
            Self::MultiWindow => {
                "Allow New window and Move workspace to a new window. Off keeps one window."
            }
            Self::Tour => "Offer the guided tour from General and the command palette.",
            Self::Pet => "Floating animated pet in the bottom-right corner.",
            Self::AgentDashboard => {
                "Track agents across worktrees on a board or in a separate window."
            }
            Self::Hibernate => {
                "Stop idle background agent terminals after a delay. Reopen to resume supported sessions."
            }
            Self::SharedCodexServers => "Run Codex chats with matching settings in one process.",
            Self::BunAotRuntime => {
                "Download a native runtime for faster startup and lower memory use."
            }
            Self::AppRail => {
                "Icon bar on the left edge for switching between workspaces and other pages."
            }
            Self::ActivityCenter => {
                "Unified inbox on the app rail for agents and bots that need your attention."
            }
            Self::NewWorktreeCardStyle => "Use the new worktree card layout.",
            Self::WorktreeCardV2 => "Use the second worktree card layout.",
            Self::EphemeralVms => "Run untrusted work in short-lived virtual machines.",
            Self::OrchestrationPanel => "Show the orchestration dashboard in the app.",
            Self::Mobile => "Control terminals and agents from your phone.",
        }
    }

    /// Whether the flag starts on for a new profile.
    #[must_use]
    pub const fn default_enabled(self) -> bool {
        matches!(
            self,
            Self::MultiWindow
                | Self::Tour
                | Self::AppRail
                | Self::ActivityCenter
                | Self::NewWorktreeCardStyle
                | Self::WorktreeCardV2
        )
    }

    /// Whether this platform can honour the flag at all.
    #[must_use]
    pub const fn supported(self) -> bool {
        match self {
            Self::NativeMenu => cfg!(target_os = "macos"),
            // Windows 11, KDE Wayland and KWin X11 blur too; Appearance shows the exact status.
            Self::Translucency => cfg!(any(
                target_os = "macos",
                target_os = "windows",
                all(unix, not(target_os = "macos"))
            )),
            Self::MultiWindow
            | Self::Tour
            | Self::Pet
            | Self::AgentDashboard
            | Self::Hibernate
            | Self::SharedCodexServers
            | Self::BunAotRuntime
            | Self::AppRail
            | Self::ActivityCenter
            | Self::NewWorktreeCardStyle
            | Self::WorktreeCardV2
            | Self::EphemeralVms
            | Self::OrchestrationPanel
            | Self::Mobile => true,
        }
    }

    /// The flag named `id`.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|flag| flag.id() == id)
    }
}

/// One saved SSH host: a `lumen remote` server this machine connects to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteHost {
    pub label: String,
    pub host: String,
    pub port: u16,
}

impl RemoteHost {
    /// The command that opens a session on this host.
    #[must_use]
    pub fn ssh_command(&self) -> String {
        format!("ssh -p {} {}", self.port, ssh_target(&self.host))
    }
}

/// A host name or address, optionally with the login to use (`user@host`): letters, digits, `.`,
/// `-`, `_` and `:` (IPv6) in the name, letters, digits, `.`, `-` and `_` in the login, no
/// spaces or shell characters, since the text is typed into a terminal.
#[must_use]
pub fn valid_host(host: &str) -> bool {
    let (login, name) = split_login(host);
    login.is_none_or(valid_login)
        && !name.is_empty()
        && name.len() <= 253
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 64
        && !login.starts_with('-')
        && login
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// `user@host` as the login and the address (no login when the text has none).
fn split_login(host: &str) -> (Option<&str>, &str) {
    match host.split_once('@') {
        Some((login, name)) => (Some(login), name),
        None => (None, host),
    }
}

/// The network address of a saved host: its text without the `user@` part.
#[must_use]
pub(crate) fn host_address(host: &str) -> &str {
    split_login(host).1
}

/// The account ssh logs in as: the one typed with the host, else [`REMOTE_USER`].
#[must_use]
pub(crate) fn host_login(host: &str) -> &str {
    split_login(host).0.unwrap_or(REMOTE_USER)
}

/// The `user@host` argument ssh takes for a saved host.
#[must_use]
pub(crate) fn ssh_target(host: &str) -> String {
    format!("{}@{}", host_login(host), host_address(host))
}

impl State {
    /// Whether `flag` is on.
    #[must_use]
    pub fn feature_enabled(&self, flag: FeatureFlag) -> bool {
        match flag {
            FeatureFlag::NativeMenu => self.settings_ui.prefs.menu_bar_mode == MenuBarMode::Native,
            FeatureFlag::Translucency => self.settings_ui.prefs.window_translucency,
            FeatureFlag::Pet => self.pet_enabled(),
            FeatureFlag::Hibernate => self.pane_prefs().hibernate_agents,
            FeatureFlag::MultiWindow | FeatureFlag::Tour => self
                .settings_ui
                .workflow
                .flags
                .get(flag.id())
                .copied()
                .unwrap_or_else(|| flag.default_enabled()),
            FeatureFlag::AgentDashboard
            | FeatureFlag::SharedCodexServers
            | FeatureFlag::BunAotRuntime
            | FeatureFlag::AppRail
            | FeatureFlag::ActivityCenter
            | FeatureFlag::NewWorktreeCardStyle
            | FeatureFlag::WorktreeCardV2
            | FeatureFlag::EphemeralVms
            | FeatureFlag::OrchestrationPanel
            | FeatureFlag::Mobile => self
                .settings_ui
                .workflow
                .flags
                .get(flag.id())
                .copied()
                .unwrap_or_else(|| flag.default_enabled()),
        }
    }

    /// Turn `flag` on or off.
    pub fn set_feature(&mut self, flag: FeatureFlag, on: bool) {
        if !flag.supported() || self.feature_enabled(flag) == on {
            return;
        }
        match flag {
            FeatureFlag::NativeMenu => self.set_menu_bar_mode(if on {
                MenuBarMode::Native
            } else {
                MenuBarMode::InWindow
            }),
            FeatureFlag::Translucency => self.set_window_translucency(on),
            FeatureFlag::Pet => self.set_pet_enabled(on),
            FeatureFlag::Hibernate => self.set_hibernate_agents(on),
            FeatureFlag::MultiWindow
            | FeatureFlag::Tour
            | FeatureFlag::AgentDashboard
            | FeatureFlag::SharedCodexServers
            | FeatureFlag::BunAotRuntime
            | FeatureFlag::AppRail
            | FeatureFlag::ActivityCenter
            | FeatureFlag::NewWorktreeCardStyle
            | FeatureFlag::WorktreeCardV2
            | FeatureFlag::EphemeralVms
            | FeatureFlag::OrchestrationPanel
            | FeatureFlag::Mobile => {
                self.settings_ui
                    .workflow
                    .flags
                    .insert(flag.id().to_owned(), on);
                self.save_workflow();
            }
        }
    }

    /// Put every flag back to its default.
    pub fn settings_reset_features(&mut self) {
        self.settings_ui.workflow.flags.clear();
        self.save_workflow();
        if cfg!(target_os = "macos") {
            self.set_menu_bar_mode(MenuBarMode::default());
            self.set_window_translucency(false);
        }
        self.set_pet_enabled(false);
        self.set_hibernate_agents(false);
        self.settings_note(crate::i18n::tr("korean.msg.experimental_flags_reset"));
    }

    /// Save the default base branch typed in the field. Empty branches from the current commit.
    pub fn settings_save_default_base(&mut self) {
        let raw = self
            .settings_ui
            .text(SettingsField::GitDefaultBase)
            .trim()
            .to_owned();
        if raw.is_empty() || lumen_core::branch::BranchName::parse(&raw).is_ok() {
            self.settings_ui.workflow.default_base = raw;
            self.save_workflow();
            self.settings_note(crate::i18n::tr("korean.msg.base_branch_saved"));
        } else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.not_a_valid_branch_name"));
        }
    }

    /// Saved SSH hosts.
    #[must_use]
    pub fn remote_hosts(&self) -> &[RemoteHost] {
        &self.settings_ui.workflow.remote_hosts
    }

    /// Add the host typed in the form.
    pub fn settings_remote_add(&mut self) {
        let label = self
            .settings_ui
            .text(SettingsField::RemoteLabel)
            .trim()
            .to_owned();
        let host = self
            .settings_ui
            .text(SettingsField::RemoteHost)
            .trim()
            .to_owned();
        let port_text = self
            .settings_ui
            .text(SettingsField::RemotePort)
            .trim()
            .to_owned();
        if !valid_host(&host) {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.enter_a_host_name_or_address"));
            return;
        }
        let port = if port_text.is_empty() {
            DEFAULT_REMOTE_PORT
        } else if let Ok(port) = port_text.parse::<u16>()
            && port != 0
        {
            port
        } else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.the_port_must_be_1_to_65535"));
            return;
        };
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        if hosts.len() >= MAX_REMOTE_HOSTS {
            self.settings_note(crate::i18n::tr("korean.msg.the_host_list_is_full"));
            return;
        }
        if hosts.iter().any(|h| h.host == host && h.port == port) {
            self.settings_note(crate::i18n::tr("korean.msg.that_host_is_already_saved"));
            return;
        }
        let label: String = if label.is_empty() {
            host.clone()
        } else {
            label.chars().take(60).collect()
        };
        hosts.push(RemoteHost { label, host, port });
        self.save_workflow();
        for field in SettingsField::REMOTE_FORM {
            self.settings_set_text(field, "");
        }
        self.settings_remote_dialog_close();
        self.settings_note(crate::i18n::tr("korean.msg.host_saved"));
    }

    /// Forget host `index`.
    pub fn settings_remote_remove(&mut self, index: usize) {
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        if index < hosts.len() {
            hosts.remove(index);
            self.settings_ui.remote.remove(index);
            self.save_workflow();
        }
    }

    /// Copy the ssh command for host `index`.
    pub fn settings_remote_copy(&mut self, index: usize) {
        let Some(host) = self.settings_ui.workflow.remote_hosts.get(index) else {
            return;
        };
        let command = host.ssh_command();
        self.clipboard_set(&command);
        self.settings_note(crate::i18n::tr("korean.msg.ssh_command_copied"));
    }
}
