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
    CloseAll {
        group: u32,
    },
    Reopen,
}

impl State {
    fn group_tab_kinds(&self, group: u32) -> Vec<TabKind> {
        self.bench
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

    /// Close every tab of the strip except `keep` (which is shown). The primary strip keeps the
    /// active session's tab too: a chat always has one.
    pub fn close_other_tabs(&mut self, group: u32, keep: &TabKind) {
        let tabs = self.group_tab_kinds(group);
        if !tabs.contains(keep) || tabs.len() < 2 {
            return;
        }
        if group == PRIMARY_GROUP {
            self.select_tab_kind(keep.clone());
        } else {
            self.select_group_tab(group, keep);
        }
        for tab in tabs.iter().filter(|tab| *tab != keep) {
            self.close_tab_in(group, tab);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.closed_arg0_other_tabs",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(tabs.len() - 1))),
            )],
        ));
    }

    /// Close every tab of the strip. The primary strip never goes empty: an untouched session
    /// takes its place.
    pub fn close_all_tabs(&mut self, group: u32) {
        let tabs = self.group_tab_kinds(group);
        for tab in &tabs {
            self.close_tab_in(group, tab);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.closed_arg0_tabs",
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
        if to != from && self.bench.reorder(group, from, to) {
            self.save();
        }
    }

    /// Run a tab menu action.
    pub(crate) fn run_tab_action(&mut self, action: TabAction) {
        match action {
            TabAction::Rename { group, kind } => {
                if group == PRIMARY_GROUP {
                    self.select_tab_kind(kind);
                } else {
                    self.select_group_tab(group, &kind);
                }
                self.rename_active_tab();
            }
            TabAction::Move { group, kind, delta } => self.move_tab(group, &kind, delta),
            TabAction::CloseOthers { group, kind } => self.close_other_tabs(group, &kind),
            TabAction::CloseAll { group } => self.close_all_tabs(group),
            TabAction::Reopen => self.reopen_closed_tab(),
        }
    }
}
