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
    /// Blur the desktop behind the window chrome (macOS).
    Translucency,
    /// More than one window process on this data folder.
    MultiWindow,
    /// The guided product tour and its entry points.
    Tour,
}

impl FeatureFlag {
    /// Every flag in the order the Experimental pane lists them.
    pub const ALL: [Self; 4] = [
        Self::NativeMenu,
        Self::Translucency,
        Self::MultiWindow,
        Self::Tour,
    ];

    /// Stable id: the row anchor and the key stored in `workflow.json`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::NativeMenu => "native-menu",
            Self::Translucency => "translucency",
            Self::MultiWindow => "multi-window",
            Self::Tour => "tour",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::NativeMenu => "Native menu bar",
            Self::Translucency => "Translucent window",
            Self::MultiWindow => "Multiple windows",
            Self::Tour => "Product tour",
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
        }
    }

    /// Whether this platform can honour the flag at all.
    #[must_use]
    pub const fn supported(self) -> bool {
        match self {
            Self::NativeMenu | Self::Translucency => cfg!(target_os = "macos"),
            Self::MultiWindow | Self::Tour => true,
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
        format!("ssh -p {} {REMOTE_USER}@{}", self.port, self.host)
    }
}

/// A host name or address: letters, digits, `.`, `-`, `_` and `:` (IPv6), no spaces or shell
/// characters, since the name is typed into a terminal.
#[must_use]
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

impl State {
    /// Whether `flag` is on.
    #[must_use]
    pub fn feature_enabled(&self, flag: FeatureFlag) -> bool {
        match flag {
            FeatureFlag::NativeMenu => self.settings_ui.prefs.menu_bar_mode == MenuBarMode::Native,
            FeatureFlag::Translucency => self.settings_ui.prefs.window_translucency,
            FeatureFlag::MultiWindow | FeatureFlag::Tour => self
                .settings_ui
                .workflow
                .flags
                .get(flag.id())
                .copied()
                .unwrap_or(true),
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
            FeatureFlag::MultiWindow | FeatureFlag::Tour => {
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
        self.workflow_note("Experimental flags reset", "실험 기능을 초기화했습니다");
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
            self.workflow_note("Base branch saved", "기본 베이스 브랜치를 저장했습니다");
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
            self.workflow_note("The host list is full", "호스트 목록이 가득 찼습니다");
            return;
        }
        if hosts.iter().any(|h| h.host == host && h.port == port) {
            self.workflow_note("That host is already saved", "이미 저장된 호스트입니다");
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
        self.workflow_note("Host saved", "호스트를 저장했습니다");
    }

    /// Forget host `index`.
    pub fn settings_remote_remove(&mut self, index: usize) {
        let hosts = &mut self.settings_ui.workflow.remote_hosts;
        if index < hosts.len() {
            hosts.remove(index);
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
        self.workflow_note("ssh command copied", "ssh 명령을 복사했습니다");
    }

    /// Type the ssh command for host `index` into the terminal and press Enter.
    pub fn settings_remote_connect(&mut self, index: usize) {
        let Some(host) = self.settings_ui.workflow.remote_hosts.get(index) else {
            return;
        };
        let command = host.ssh_command();
        self.close_nav_overlay();
        if !self.terminal_visible_live() {
            self.open_terminal();
        }
        if self
            .term
            .session
            .as_ref()
            .is_some_and(|session| session.exited)
        {
            self.terminal_restart();
        }
        if self.term.session.is_none() {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.no_terminal_to_type_into"));
            return;
        }
        self.terminal_text(&command);
        self.terminal_send(b"\r");
    }
}
