//! Preferences of the General pane that change how the app behaves: the order Cmd+Tab style tab
//! cycling follows, saving the editor after a pause, and which destructive actions ask first.

use std::time::{Duration, Instant};

use lumen_core::tabs::TabKind;
use serde::{Deserialize, Serialize};

use crate::State;

/// Quiet time after the last edit before auto save writes the file.
pub const AUTO_SAVE_PAUSE: Duration = Duration::from_millis(1200);

/// Which tab the tab-cycling shortcuts move to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabOrder {
    /// The tab used before this one, so repeating the shortcut alternates between two tabs.
    #[default]
    MostRecent,
    /// The neighbour in the strip.
    Position,
}

impl TabOrder {
    pub const ALL: [Self; 2] = [Self::MostRecent, Self::Position];

    pub const fn label(self) -> &'static str {
        match self {
            Self::MostRecent => "Most recent",
            Self::Position => "Tab strip order",
        }
    }
}

/// One row of the Ctrl+Tab switcher overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabSwitcherItem {
    pub label: String,
    pub detail: String,
    pub active: bool,
    pub dirty: bool,
    pub pinned: bool,
    pub preview: bool,
}

/// The Ctrl+Tab switcher overlay: tabs in cycling order and the highlighted row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabSwitcherView {
    pub items: Vec<TabSwitcherItem>,
    pub selected: usize,
}

/// Runtime state behind those preferences (not saved).
#[derive(Debug, Default)]
pub(crate) struct GeneralRuntime {
    /// Tabs, most recently active first.
    tab_mru: Vec<TabKind>,
    /// Buffer signature at the last auto-save check and when it was first seen.
    pub(crate) autosave_seen: crate::editor::bg_autosave::AutosaveSeen,
    /// A running chat or terminal tab whose close was asked once, waiting for the second ask.
    pub(crate) close_armed: Option<(TabKind, Instant)>,
    /// The open Ctrl+Tab switcher overlay and when its last step happened.
    pub(crate) tab_switcher: Option<(TabSwitcherView, Instant)>,
}

impl State {
    /// What the status line means (the settings window shows it as a pill).
    pub fn status_kind(&self) -> crate::StatusKind {
        self.status.kind()
    }

    /// True when a transient status line has outlived its display time.
    pub fn status_expired(&self) -> bool {
        self.status.expired()
    }

    pub fn set_tab_order(&mut self, order: TabOrder) {
        self.settings_ui.prefs.tab_order = order;
        self.save_prefs();
    }

    /// The Ctrl+Tab switcher overlay while it is open.
    pub fn tab_switcher(&self) -> Option<TabSwitcherView> {
        let now = self.store.clock.now();
        let (view, at) = self.settings_ui.general.tab_switcher.as_ref()?;
        if self.store.clock.since(*at) > Duration::from_millis(1600) {
            return None;
        }
        let _ = now;
        Some(view.clone())
    }

    pub fn dismiss_tab_switcher(&mut self) {
        self.settings_ui.general.tab_switcher = None;
    }

    pub(crate) fn show_tab_switcher(&mut self, items: Vec<TabSwitcherItem>, selected: usize) {
        if items.is_empty() {
            return;
        }
        let selected = selected.min(items.len() - 1);
        let now = self.store.clock.now();
        self.settings_ui.general.tab_switcher = Some((TabSwitcherView { items, selected }, now));
    }

    pub fn set_preview_tabs(&mut self, on: bool) {
        self.settings_ui.prefs.preview_tabs = on;
        if !on {
            self.clear_preview_flags();
        }
        self.save_prefs();
    }

    /// Switch between centre editor tabs (default) and the old inspector-hosted viewer.
    pub fn set_open_files_in_side_panel(&mut self, on: bool) {
        if self.settings_ui.prefs.open_files_in_side_panel == on {
            return;
        }
        self.settings_ui.prefs.open_files_in_side_panel = on;
        if on {
            // The viewer comes back to the inspector: it must be open to show it.
            self.inspector_open = true;
        }
        self.sync_centre_tabs();
        self.save_prefs();
        self.save();
    }

    pub fn set_confirm_close_pinned(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_close_pinned = on;
        self.save_prefs();
    }

    pub fn set_auto_save(&mut self, on: bool) {
        self.settings_ui.prefs.auto_save = on;
        self.settings_ui.general.autosave_seen = None;
        self.save_prefs();
    }

    pub fn set_confirm_close_running(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_close_running = on;
        self.settings_ui.general.close_armed = None;
        self.save_prefs();
    }

    pub fn set_confirm_delete_automation(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_delete_automation = on;
        self.settings_ui.confirm = None;
        self.save_prefs();
    }

    pub fn set_confirm_delete_chat(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_delete_chat = on;
        self.settings_ui.confirm = None;
        self.save_prefs();
    }

    pub fn set_confirm_delete_artifact(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_delete_artifact = on;
        self.settings_ui.confirm = None;
        self.save_prefs();
    }

    pub fn set_confirm_force_push(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_force_push = on;
        self.settings_ui.confirm = None;
        self.save_prefs();
    }

    /// Remove an automation from its Settings row: the first press arms the button when the
    /// confirmation is on, the second removes it.
    pub fn settings_remove_automation(&mut self, id: &str) {
        if self.settings_ui.prefs.confirm_delete_automation
            && !self.settings_confirm(crate::Confirm::AutomationRemove(id.to_owned()))
        {
            return;
        }
        self.remove_automation(id);
    }

    /// Whether removing a workspace from the list asks first.
    pub fn confirm_delete_workspace(&self) -> bool {
        !self.workspace_removal_skips_confirm()
    }

    pub fn set_confirm_delete_workspace(&mut self, on: bool) {
        self.set_workspace_removal_skips_confirm(!on);
    }

    /// Record the active tab at the front of the recency list.
    pub(crate) fn note_tab_active(&mut self) {
        let active = self.tabs().active.clone();
        let open = self.tabs().tabs.clone();
        let mru = &mut self.settings_ui.general.tab_mru;
        mru.retain(|tab| open.contains(tab));
        if mru.first() != Some(&active) {
            mru.retain(|tab| *tab != active);
            mru.insert(0, active);
        }
    }

    /// Open tabs, most recently active first; tabs never activated yet follow in strip order.
    pub(crate) fn tab_mru_order(&mut self) -> Vec<TabKind> {
        self.note_tab_active();
        let open = self.tabs().tabs.clone();
        let mut order: Vec<TabKind> = self
            .settings_ui
            .general
            .tab_mru
            .iter()
            .filter(|tab| open.contains(tab))
            .cloned()
            .collect();
        for tab in open {
            if !order.contains(&tab) {
                order.push(tab);
            }
        }
        order
    }

    /// Save the open editor once the buffer has rested for the configured auto-save delay.
    pub(crate) fn autosave_tick(&mut self) -> bool {
        if !self.settings_ui.prefs.auto_save {
            return false;
        }
        let pause = Duration::from_millis(u64::from(self.settings_ui.prefs.auto_save_delay_ms()));
        let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty) else {
            self.settings_ui.general.autosave_seen = None;
            return false;
        };
        if editor.conflict {
            self.settings_ui.general.autosave_seen = None;
            return false;
        }
        let signature = self.tools.text_rev;
        let now = self.store.clock.now();
        match self.settings_ui.general.autosave_seen {
            Some((seen, since)) if seen == signature => {
                if self.store.clock.since(since) < pause {
                    return false;
                }
            }
            _ => {
                self.settings_ui.general.autosave_seen = Some((signature, now));
                return false;
            }
        }
        self.settings_ui.general.autosave_seen = None;
        self.save_editor(false);
        true
    }

    /// Whether closing `kind` should wait for a second request: a running chat turn or a busy
    /// terminal, with the confirmation switched on.
    pub(crate) fn close_needs_second_ask(&mut self, kind: &TabKind, running: bool) -> bool {
        if !self.settings_ui.prefs.confirm_close_running || !running {
            self.settings_ui.general.close_armed = None;
            return false;
        }
        let now = self.store.clock.now();
        if let Some((armed, at)) = &self.settings_ui.general.close_armed
            && armed == kind
            && self.store.clock.since(*at) < Duration::from_secs(6)
        {
            self.settings_ui.general.close_armed = None;
            return false;
        }
        self.settings_ui.general.close_armed = Some((kind.clone(), now));
        true
    }
}
