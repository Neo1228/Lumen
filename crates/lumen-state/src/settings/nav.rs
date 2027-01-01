//! Settings navigation: the panes, the search catalogue with its anchors, the focused text field
//! and the keys that edit it. The view reads [`SettingsUi`] through `State::app.settings_ui` and sends
//! every change back through the `State::settings_*` methods.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::{Chord, ChordKey, KeyInput};

use super::themes::ThemesUi;
use super::{DoctorState, GitFacts, McpUi, MobileUi, Prefs, PrivacyUi};
use crate::State;
use crate::composer_field::field::edit_field_key;
use crate::pane_kinds::SettingsPane;
use crate::remote_hosts::RemoteHostsUi;
use crate::status::StatusMessage;
use crate::types::CenterTab;

mod fields;
mod search;
mod state;
mod ui;
use fields::FIELD_MAX_CHARS;
pub use fields::SettingsField;
pub use search::{SettingsHit, SettingsMatch, search_settings, settings_row_shown};
pub use ui::{Confirm, SettingsUi};

/// How long the row a search result opened stays highlighted.
const HIGHLIGHT: Duration = Duration::from_secs(3);
/// How long a destructive button stays armed for its confirming second press.
const CONFIRM_WINDOW: Duration = Duration::from_secs(6);
/// Search results shown at once.
pub const SEARCH_RESULT_LIMIT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsGroup {
    App,
    Agents,
    Workspace,
    EditorTerminal,
    Connections,
    Advanced,
}

impl SettingsGroup {
    pub const ALL: [Self; 6] = [
        Self::App,
        Self::Agents,
        Self::Workspace,
        Self::EditorTerminal,
        Self::Connections,
        Self::Advanced,
    ];

    /// The group's heading.
    pub const fn title(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Agents => "Agents & models",
            Self::Workspace => "Workspace",
            Self::EditorTerminal => "Editor & terminal",
            Self::Connections => "Connections",
            Self::Advanced => "Advanced",
        }
    }
}

/// Names of panes that merged into another: the pane that holds their settings now, and the row
/// each one starts at there. Old deep links, commands and saved scripts keep working.
pub const SETTINGS_ALIASES: &[(&str, &str, SettingsPane, &str)] = &[
    (
        "tasks",
        "Task sources",
        SettingsPane::Integrations,
        "tasks-source",
    ),
    (
        "account",
        "Account & sharing",
        SettingsPane::Sharing,
        "share-publish",
    ),
    (
        "skills",
        "Share Skills",
        SettingsPane::Sharing,
        "share-allow",
    ),
    (
        "artifacts",
        "Artifacts",
        SettingsPane::Sharing,
        "artifacts-open",
    ),
    (
        "automations",
        "Automations",
        SettingsPane::Agent,
        "automations",
    ),
    (
        "computer-use",
        "Computer Use",
        SettingsPane::Browser,
        "computer-use",
    ),
    (
        "quick-commands",
        "Quick commands",
        SettingsPane::Terminal,
        "quick-list",
    ),
    (
        "experimental",
        "Experimental",
        SettingsPane::Advanced,
        "flag-pet",
    ),
];

impl SettingsPane {
    pub const fn title(self) -> &'static str {
        lumen_i18n::SETTINGS_PANES[self as usize].1
    }

    /// The line under the pane title (`None` for General, which opens straight on its groups).
    pub const fn description(self) -> Option<&'static str> {
        self.spec().description
    }

    pub const fn slug(self) -> &'static str {
        lumen_i18n::SETTINGS_PANES[self as usize].0
    }

    /// The command palette's id for opening this pane.
    pub(crate) const fn command_id(self) -> &'static str {
        self.spec().command_id
    }

    /// The pane named `text` (its slug or title, or those of a pane merged into it; any case).
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_link(text).map(|(pane, _)| pane)
    }

    /// Like [`Self::parse`], with the row to scroll to when `text` names a merged pane.
    pub fn parse_link(text: &str) -> Option<(Self, Option<&'static str>)> {
        let text = text.trim();
        let current = Self::ALL.into_iter().find(|pane| {
            pane.slug().eq_ignore_ascii_case(text) || pane.title().eq_ignore_ascii_case(text)
        });
        if let Some(pane) = current {
            return Some((pane, None));
        }
        // General used to link to a copy of the Editor pane; links saved then still open it.
        if ["editor-link", "editor-diffs", "Editor and diffs"]
            .iter()
            .any(|old| old.eq_ignore_ascii_case(text))
        {
            return Some((Self::Editor, None));
        }
        SETTINGS_ALIASES
            .iter()
            .find(|(slug, title, _, _)| {
                slug.eq_ignore_ascii_case(text) || title.eq_ignore_ascii_case(text)
            })
            .map(|&(_, _, pane, anchor)| (pane, Some(anchor)))
    }

    pub const fn group(self) -> SettingsGroup {
        self.spec().group
    }
}

#[cfg(test)]
mod row_tests {
    use super::search::row_shown;
    use crate::{DesktopOs, settings_page};

    #[test]
    fn hidden_rows_are_decided_per_system() {
        assert!(!row_shown("notify-sound", false, DesktopOs::Linux));
        assert!(!row_shown("notify-dock-unread", true, DesktopOs::Windows));
        assert!(!row_shown("window-translucency", true, DesktopOs::Linux));
        assert!(row_shown("window-translucency", true, DesktopOs::Windows));
        for os in [DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows] {
            assert_eq!(
                row_shown("permissions", true, os),
                settings_page(os, "notifications").is_some()
            );
        }
    }
}
