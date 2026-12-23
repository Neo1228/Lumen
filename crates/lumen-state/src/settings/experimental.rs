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
    /// Stop idle background agent terminals after a delay.
    Hibernate,
    /// Icon rail on the left edge.
    AppRail,
    /// Unified activity inbox.
    ActivityCenter,
}

impl FeatureFlag {
    /// Every flag in the order the Experimental pane lists them.
    pub const ALL: [Self; 8] = [
        Self::NativeMenu,
        Self::Translucency,
        Self::MultiWindow,
        Self::Tour,
        Self::Pet,
        Self::Hibernate,
        Self::AppRail,
        Self::ActivityCenter,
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
            Self::Hibernate => "hibernate",
            Self::AppRail => "app-rail",
            Self::ActivityCenter => "activity-center",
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
            Self::Hibernate => "Put idle agents to sleep",
            Self::AppRail => "App rail",
            Self::ActivityCenter => "Activity Center",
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
            Self::Hibernate => {
                "Stop idle background agent terminals after a delay. Reopen to resume supported sessions."
            }
            Self::AppRail => {
                "Icon bar on the left edge for switching between workspaces and other pages."
            }
            Self::ActivityCenter => {
                "Unified inbox on the app rail for agents and bots that need your attention."
            }
        }
    }

    /// Whether the flag starts on for a new profile.
    #[must_use]
    pub const fn default_enabled(self) -> bool {
        matches!(
            self,
            Self::MultiWindow | Self::Tour | Self::AppRail | Self::ActivityCenter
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
            | Self::Hibernate
            | Self::AppRail
            | Self::ActivityCenter => true,
        }
    }

    /// The flag named `id`.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|flag| flag.id() == id)
    }
}

/// One saved SSH host. Whatever is left unset is decided by `ssh` and the user's `ssh_config`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteHost {
    pub label: String,
    /// Host name, address or `ssh_config` alias, optionally as `user@host`.
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Private key passed with `-i`; empty leaves the choice to `ssh`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub identity_file: String,
    /// Jump host list passed with `-J`; empty leaves the choice to `ssh`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jump_host: String,
}

impl RemoteHost {
    /// The `ssh` options the saved fields ask for.
    #[must_use]
    pub(crate) fn ssh_options(&self) -> Vec<String> {
        let mut options = Vec::new();
        if let Some(port) = self.port {
            options.extend(["-p".to_owned(), port.to_string()]);
        }
        if !self.identity_file.is_empty() {
            options.extend(["-i".to_owned(), self.identity_file.clone()]);
        }
        if !self.jump_host.is_empty() {
            options.extend(["-J".to_owned(), self.jump_host.clone()]);
        }
        options
    }

    /// The command that opens a session on this host, as typed in a shell.
    #[must_use]
    pub fn ssh_command(&self) -> String {
        let mut words = vec!["ssh".to_owned()];
        words.extend(self.ssh_options().into_iter().map(shell_word));
        words.push(self.host.clone());
        words.join(" ")
    }
}

/// `word` quoted when a shell would split or expand it; a leading `~/` still expands.
fn shell_word(word: String) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./~@:,[]".contains(c);
    if word.chars().all(plain) {
        return word;
    }
    match word.strip_prefix("~/") {
        Some(rest) => format!("~/{}", crate::remote_hosts::shell_quote(rest)),
        None => crate::remote_hosts::shell_quote(&word),
    }
}

/// An identity file path: empty, or one line that `ssh` cannot read as an option.
#[must_use]
pub(crate) fn valid_identity_file(path: &str) -> bool {
    path.len() <= 1024 && !path.starts_with('-') && !path.chars().any(char::is_control)
}

/// A jump host: empty, or a comma separated list of `[user@]host[:port]`.
#[must_use]
pub(crate) fn valid_jump_host(list: &str) -> bool {
    list.is_empty() || list.split(',').all(valid_host)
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

/// The account typed with the host; `None` leaves it to `ssh` and `ssh_config`.
#[must_use]
pub(crate) fn host_login(host: &str) -> Option<&str> {
    split_login(host).0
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
            FeatureFlag::AppRail | FeatureFlag::ActivityCenter => self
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
            | FeatureFlag::AppRail
            | FeatureFlag::ActivityCenter => {
                self.settings_ui
                    .workflow
                    .flags
                    .insert(flag.id().to_owned(), on);
                self.save_workflow();
            }
        }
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

    /// Add the host typed in the form, or save the host being edited.
    pub fn settings_remote_add(&mut self) {
        let field = |f| self.settings_ui.text(f).trim().to_owned();
        let label = field(SettingsField::RemoteLabel);
        let host = field(SettingsField::RemoteHost);
        let port_text = field(SettingsField::RemotePort);
        let identity_file = field(SettingsField::RemoteIdentity);
        let jump_host = field(SettingsField::RemoteJump);
        let port = port_text.parse::<u16>().ok().filter(|port| *port != 0);
        let refusal = if !valid_host(&host) {
            Some("state.msg.enter_a_host_name_or_address")
        } else if port.is_none() && !port_text.is_empty() {
            Some("state.msg.the_port_must_be_1_to_65535")
        } else if !valid_identity_file(&identity_file) {
            Some("terminal_browser.ssh.err_identity")
        } else if !valid_jump_host(&jump_host) {
            Some("terminal_browser.ssh.err_jump")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.status = StatusMessage::error(crate::i18n::tr(refusal));
            return;
        }
        let label: String = if label.is_empty() {
            host.clone()
        } else {
            label.chars().take(60).collect()
        };
        let saved = RemoteHost {
            label,
            host,
            port,
            identity_file,
            jump_host,
        };
        let editing = self.settings_ui.remote.editing();
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        let editing = editing.filter(|index| *index < hosts.len());
        if editing.is_none() && hosts.len() >= MAX_REMOTE_HOSTS {
            self.settings_note(crate::i18n::tr("korean.msg.the_host_list_is_full"));
            return;
        }
        let duplicate = hosts.iter().enumerate().any(|(index, other)| {
            Some(index) != editing
                && other.host == saved.host
                && other.port == saved.port
                && other.jump_host == saved.jump_host
        });
        if duplicate {
            self.settings_note(crate::i18n::tr("korean.msg.that_host_is_already_saved"));
            return;
        }
        match editing {
            Some(index) => {
                if hosts[index] != saved {
                    hosts[index] = saved;
                    // The open session was made with the old settings.
                    self.settings_ui.remote.reset(index);
                }
            }
            None => hosts.push(saved),
        }
        self.save_workflow();
        for field in SettingsField::REMOTE_FORM {
            self.settings_set_text(field, "");
        }
        self.settings_remote_dialog_close();
        self.settings_note(crate::i18n::tr("korean.msg.host_saved"));
    }

    /// Open the host dialog filled with saved host `index`.
    pub fn settings_remote_edit(&mut self, index: usize) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            return;
        };
        self.settings_remote_focus_add();
        self.settings_ui.remote.set_editing(Some(index));
        let port = host.port.map(|port| port.to_string()).unwrap_or_default();
        self.settings_set_text(SettingsField::RemoteLabel, &host.label);
        self.settings_set_text(SettingsField::RemoteHost, &host.host);
        self.settings_set_text(SettingsField::RemotePort, &port);
        self.settings_set_text(SettingsField::RemoteIdentity, &host.identity_file);
        self.settings_set_text(SettingsField::RemoteJump, &host.jump_host);
        self.settings_focus_field(SettingsField::RemoteHost);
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
}
