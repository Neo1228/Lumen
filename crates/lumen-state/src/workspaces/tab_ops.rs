//! Tab strip actions behind the tab context menu: rename, move, close others, close all and
//! reopen. Keys24's keymap owns the shortcuts and the closed-tab stack
//! (`keymap/actions.rs`); these run the same operations on the tab that was clicked.

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::tabs::TabKind;

use crate::State;
use crate::status::StatusMessage;
use crate::tabs::tab_id_from_kind;

/// A tab menu row's action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    Pin {
        group: u32,
        kind: TabKind,
    },
    Rename {
        group: u32,
        kind: TabKind,
    },
    Move {
        group: u32,
        kind: TabKind,
        delta: i32,
    },
    CloseOthers {
        group: u32,
        kind: TabKind,
    },
    CloseBefore {
        group: u32,
        kind: TabKind,
    },
    CloseAfter {
        group: u32,
        kind: TabKind,
    },
    CloseAll {
        group: u32,
    },
    Reopen,
    /// Hand the window's workspace, with this tab in front, to a new window.
    TearOff {
        kind: TabKind,
    },
    /// Give the tab an accent colour (`None` clears it).
    SetColor {
        group: u32,
        kind: TabKind,
        color: Option<u8>,
    },
    /// Copy the id of the tab.
    CopyId {
        kind: TabKind,
    },
}

impl State {
    fn group_tab_kinds(&self, group: u32) -> Vec<TabKind> {
        self.layout
            .bench
            .group(group)
            .map(|model| model.tabs.clone())
            .unwrap_or_default()
    }

    /// Where tab `kind` sits in its strip and how many tabs the strip has.
    pub fn tab_position(&self, group: u32, kind: &TabKind) -> Option<(usize, usize)> {
        let tabs = self.group_tab_kinds(group);
        let index = tabs.iter().position(|tab| tab == kind)?;
        Some((index, tabs.len()))
    }

    fn close_tab_in(&mut self, group: u32, kind: &TabKind) {
        if group == PRIMARY_GROUP {
            self.close_tab(&tab_id_from_kind(kind));
        } else {
            self.close_group_tab(group, kind);
        }
    }

    /// Close every unpinned tab of the strip except `keep` (which is shown). Pinned tabs stay
    /// open through "close others". The primary strip keeps the active session's tab too.
    pub fn close_other_tabs(&mut self, group: u32, keep: &TabKind) {
        let tabs = self.group_tab_kinds(group);
        if !tabs.contains(keep) || tabs.len() < 2 {
            return;
        }
        let pinned: Vec<TabKind> = self
            .layout
            .bench
            .group(group)
            .map(|model| model.pinned.clone())
            .unwrap_or_default();
        if group == PRIMARY_GROUP {
            self.select_tab_kind(keep.clone());
        } else {
            self.select_group_tab(group, keep);
        }
        let mut closed = 0usize;
        for tab in tabs
            .iter()
            .filter(|tab| *tab != keep && !pinned.contains(tab))
        {
            self.close_tab_in(group, tab);
            closed += 1;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.closed_arg0_other_tabs",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&closed)),
            )],
        ));
    }

    /// Pin or unpin a tab in its strip.
    pub fn toggle_pin_tab(&mut self, group: u32, kind: &TabKind) {
        if let TabKind::Editor(path) = kind {
            // The buffer store owns an editor tab's pin; the strip follows.
            if let Some(index) = self.editor_tab_for_path(path) {
                self.toggle_pin_editor_tab(index);
                self.save();
            }
            return;
        }
        if self.layout.bench.toggle_pin(group, kind) {
            self.save();
        }
    }

    /// Close every tab before `kind` in its strip.
    pub fn close_tabs_before(&mut self, group: u32, kind: &TabKind) {
        let tabs = self.group_tab_kinds(group);
        let Some(index) = tabs.iter().position(|tab| tab == kind) else {
            return;
        };
        for tab in &tabs[..index] {
            self.close_tab_in(group, tab);
        }
    }

    /// Close every tab after `kind` in its strip.
    pub fn close_tabs_after(&mut self, group: u32, kind: &TabKind) {
        let tabs = self.group_tab_kinds(group);
        let Some(index) = tabs.iter().position(|tab| tab == kind) else {
            return;
        };
        for tab in &tabs[index + 1..] {
            self.close_tab_in(group, tab);
        }
    }

    /// Close every tab of the strip. The primary strip never goes empty: an untouched session
    /// takes its place.
    pub fn close_all_tabs(&mut self, group: u32) {
        let tabs = self.group_tab_kinds(group);
        for tab in &tabs {
            self.close_tab_in(group, tab);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.closed_arg0_tabs",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(tabs.len()))),
            )],
        ));
    }

    /// Move tab `kind` one place left (`-1`) or right (`1`) in its strip.
    pub fn move_tab(&mut self, group: u32, kind: &TabKind, delta: i32) {
        let Some((from, count)) = self.tab_position(group, kind) else {
            return;
        };
        let to = (from as i32 + delta).clamp(0, count as i32 - 1) as usize;
        if to != from && self.layout.bench.reorder(group, from, to) {
            self.save();
        }
    }

    /// Ask for a new name for any tab. A session tab renames its session; every other tab takes
    /// a name that only the strip shows (empty restores the tab's own).
    pub fn rename_tab(&mut self, group: u32, kind: &TabKind) {
        if let TabKind::Session(id) = kind
            && let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| &session.id == id)
        {
            self.open_confirm_rename_session(index);
            return;
        }
        self.open_confirm_rename_tab(group, kind);
    }

    /// Run a tab menu action.
    pub(crate) fn run_tab_action(&mut self, action: TabAction) {
        match action {
            TabAction::Pin { group, kind } => self.toggle_pin_tab(group, &kind),
            TabAction::Rename { group, kind } => self.rename_tab(group, &kind),
            TabAction::SetColor { group, kind, color } => self.set_tab_color(group, &kind, color),
            TabAction::CopyId { kind } => self.copy_tab_id(&kind),
            TabAction::Move { group, kind, delta } => self.move_tab(group, &kind, delta),
            TabAction::CloseOthers { group, kind } => self.close_other_tabs(group, &kind),
            TabAction::CloseBefore { group, kind } => self.close_tabs_before(group, &kind),
            TabAction::CloseAfter { group, kind } => self.close_tabs_after(group, &kind),
            TabAction::CloseAll { group } => self.close_all_tabs(group),
            TabAction::Reopen => self.reopen_closed_tab(),
            TabAction::TearOff { kind } => self.tear_off_tab(&kind),
        }
    }
}
