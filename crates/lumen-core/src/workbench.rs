//! The workbench: every place a tab can live, which one shows, and where input goes.
//!
//! One value owns the primary tab strip, the split groups and the focus, so the facts the UI
//! used to keep in separate fields (`center_tab`, `tabs.active`, the focused group, the focus
//! area) cannot disagree:
//!
//! * the centre view is *derived* from the primary group's active tab;
//! * a tab lives in exactly one group, and each group's active tab is one of its tabs;
//! * a split group is never empty (closing its last tab removes the pane);
//! * the focused group exists, and terminal focus needs a visible terminal.
//!
//! The fields are private and every mutator restores the invariants before it returns
//! ([`Workbench::validate`] re-checks them; the tests drive random operation sequences).
//! The primary strip may be empty only before the first session exists; a caller that closes
//! its last tab is told so ([`Closed::primary_emptied`]) and refills it.

use crate::dock::{DockEdge, DockFault, PRIMARY_GROUP, SplitAxis, SplitDock};
use crate::tabs::{TabKind, TabMark, TabModel};

/// Where keyboard input goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusArea {
    #[default]
    Chat,
    Files,
    Viewer,
    Terminal,
}

/// What a close changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Closed {
    /// The tab was open and is now gone.
    pub removed: bool,
    /// The tab was the primary group's active tab, so another one (or none) shows now.
    pub primary_changed: bool,
    /// The primary strip has no tab left: the caller must open one.
    pub primary_emptied: bool,
}

/// A broken invariant [`Workbench::validate`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// The primary group's active tab is not one of its tabs.
    PrimaryActiveNotOpen,
    /// The primary strip is empty but its active tab is not the empty placeholder.
    PrimaryPlaceholder,
    /// One tab appears twice in the primary strip.
    DuplicatePrimaryTab(TabKind),
    /// A tab is open in the primary strip and in a split group.
    TabInTwoGroups(TabKind),
    /// The focused group has no pane.
    FocusedGroupMissing(u32),
    /// Terminal focus with no terminal visible.
    TerminalFocusHidden,
    /// The split dock is malformed.
    Dock(DockFault),
}

/// Primary strip, split groups and focus. See the module docs.
#[derive(Clone, Debug, PartialEq)]
pub struct Workbench {
    primary: TabModel,
    dock: SplitDock,
    focused_group: u32,
    area: FocusArea,
}

impl Default for Workbench {
    fn default() -> Self {
        Self::empty()
    }
}

impl Workbench {
    /// No tabs yet (before the first session exists).
    pub fn empty() -> Self {
        Self {
            primary: TabModel::default(),
            dock: SplitDock::default(),
            focused_group: PRIMARY_GROUP,
            area: FocusArea::Chat,
        }
    }

    /// Rebuild from persisted parts, repairing whatever they got wrong: duplicate tabs, a tab in
    /// two groups (the primary strip wins), unknown sessions, a missing active tab, a layout that
    /// points at nothing. `sessions` are the ids that still exist.
    pub fn restore(
        mut primary: TabModel,
        mut dock: SplitDock,
        area: FocusArea,
        sessions: &[String],
    ) -> Self {
        primary.repair();
        dock.repair();
        dock.evict_tabs_shown_by(&primary);
        dock.sync_sessions(sessions);
        primary.sync_sessions(sessions);
        let mut bench = Self {
            primary,
            dock,
            focused_group: PRIMARY_GROUP,
            area,
        };
        bench.settle();
        bench
    }

    // ---- reads ----

    /// The primary strip (the centre pane's tabs).
    pub fn primary(&self) -> &TabModel {
        &self.primary
    }

    /// The split layout and its non-primary groups.
    pub fn dock(&self) -> &SplitDock {
        &self.dock
    }

    /// The tab the centre pane shows.
    pub fn center(&self) -> &TabKind {
        &self.primary.active
    }

    pub fn focused_group(&self) -> u32 {
        self.focused_group
    }

    pub fn area(&self) -> FocusArea {
        self.area
    }

    /// The tabs of `group` (`PRIMARY_GROUP` or a split pane).
    pub fn group(&self, group: u32) -> Option<&TabModel> {
        if group == PRIMARY_GROUP {
            Some(&self.primary)
        } else {
            self.dock.group(group)
        }
    }

    /// The group that holds `tab`.
    pub fn group_of(&self, tab: &TabKind) -> Option<u32> {
        self.dock.group_of_tab(&self.primary, tab)
    }

    pub fn contains(&self, tab: &TabKind) -> bool {
        self.group_of(tab).is_some()
    }

    /// True when some pane currently shows the terminal tab.
    pub fn terminal_visible(&self) -> bool {
        self.primary.active == TabKind::Terminal
            || self
                .dock
                .leaf_groups()
                .into_iter()
                .filter_map(|group| self.dock.group(group))
                .any(|model| model.active == TabKind::Terminal)
    }

    // ---- focus ----

    /// Focus `group`; false (and no change) when it does not exist.
    pub fn focus_group(&mut self, group: u32) -> bool {
        if group != PRIMARY_GROUP && self.dock.group(group).is_none() {
            return false;
        }
        self.focused_group = group;
        true
    }

    /// Move input focus. Terminal focus needs a visible terminal, otherwise it falls back to
    /// the chat; returns the area that was set.
    pub fn set_area(&mut self, area: FocusArea) -> FocusArea {
        self.area = area;
        self.settle();
        self.area
    }

    // ---- tabs ----

    /// Show `tab` in the primary pane. A tab open in a split pane moves over (it never shows in
    /// two panes); a closed tab opens at the end of the strip. Focus goes to the primary pane.
    pub fn show_in_primary(&mut self, tab: TabKind) {
        if matches!(&tab, TabKind::Session(id) if id.is_empty()) {
            return;
        }
        if let Some(group) = self.dock.group_of_tab(&self.primary, &tab)
            && group != PRIMARY_GROUP
        {
            self.dock
                .move_tab_to_group(&tab, &mut self.primary, PRIMARY_GROUP);
        }
        self.primary.set_active(tab);
        self.focused_group = PRIMARY_GROUP;
        self.settle();
    }

    /// Show `tab` in the primary pane, opening it right after `anchor` (or the active tab) when
    /// it is closed.
    pub fn show_in_primary_after(&mut self, tab: TabKind, anchor: Option<&TabKind>) {
        if !self.contains(&tab) {
            self.primary.insert_after(tab.clone(), anchor);
        }
        self.show_in_primary(tab);
    }

    /// Open `tab` in the primary strip after `anchor` (or the active tab) without selecting it.
    pub fn open_in_primary_after(&mut self, tab: TabKind, anchor: Option<&TabKind>) {
        if !self.contains(&tab) {
            self.primary.insert_after(tab, anchor);
            self.settle();
        }
    }

    /// Swap a closed-in-place tab for another in whichever strip holds `old`, keeping its
    /// position (a reused preview tab). False when `old` is closed or `new` is already open.
    pub fn replace(&mut self, old: &TabKind, new: TabKind) -> bool {
        if self.contains(&new) {
            return false;
        }
        let Some(group) = self.group_of(old) else {
            return false;
        };
        let replaced = self
            .group_mut(group)
            .is_some_and(|model| model.replace_tab(old, new));
        if replaced {
            self.settle();
        }
        replaced
    }

    /// Open `tab` in `group` after `anchor` (or the active tab) without selecting it; nothing
    /// happens when it is already open somewhere. A missing group means the primary strip.
    pub fn open_in_group_after(&mut self, group: u32, tab: TabKind, anchor: Option<&TabKind>) {
        if self.contains(&tab) {
            return;
        }
        let target = if self.group(group).is_some() {
            group
        } else {
            PRIMARY_GROUP
        };
        if let Some(model) = self.group_mut(target) {
            model.insert_after(tab, anchor);
            self.settle();
        }
    }

    /// The pane whose selected tab is `tab`, so the one that draws it.
    pub fn group_showing(&self, tab: &TabKind) -> Option<u32> {
        let group = self.group_of(tab)?;
        self.group(group)
            .is_some_and(|model| model.active == *tab)
            .then_some(group)
    }

    /// Bring `tab` to the front wherever it is open (select it in its group and focus that
    /// group), or open it in the primary pane when it is closed. For tabs that render anywhere.
    pub fn reveal(&mut self, tab: TabKind) {
        match self.group_of(&tab) {
            Some(group) => {
                self.select(group, &tab);
            }
            None => self.show_in_primary(tab),
        }
    }

    /// Open a session tab in the primary strip without selecting it. A session shown in a
    /// split pane stays there.
    pub fn ensure_session(&mut self, id: &str) {
        if id.is_empty() || self.contains(&TabKind::Session(id.to_owned())) {
            return;
        }
        self.primary.ensure_session(id);
        // The first tab of an empty strip is also the active one.
        if !self.primary.tabs.contains(&self.primary.active) {
            self.primary.repair();
        }
        self.settle();
    }

    /// Select `tab` in `group` and focus the group. False when the group lacks the tab.
    pub fn select(&mut self, group: u32, tab: &TabKind) -> bool {
        if !self.dock.select_tab_in_group(group, tab, &mut self.primary) {
            return false;
        }
        self.focused_group = group;
        self.settle();
        true
    }

    /// Close `tab` wherever it is open.
    pub fn close(&mut self, tab: &TabKind) -> Closed {
        match self.group_of(tab) {
            Some(group) => self.close_in(group, tab),
            None => Closed::default(),
        }
    }

    /// Close `tab` in `group` (a pane that loses its last tab goes away; focus moves to the
    /// neighbour that takes its place).
    pub fn close_in(&mut self, group: u32, tab: &TabKind) -> Closed {
        let Some(model) = self.group(group) else {
            return Closed::default();
        };
        if !model.tabs.contains(tab) {
            return Closed::default();
        }
        let successor = self.dock.layout().closed_group_successor(group);
        let primary_changed = group == PRIMARY_GROUP && self.primary.active == *tab;
        let removed = self.dock.close_tab_in_group(group, tab, &mut self.primary);
        self.after_group_closed(group, successor);
        Closed {
            removed,
            primary_changed,
            primary_emptied: removed && self.primary.tabs.is_empty(),
        }
    }

    /// Close the pane `group` with all its tabs (they are closed, not merged into the primary
    /// strip). The primary pane cannot be closed this way.
    pub fn close_group(&mut self, group: u32) -> bool {
        if group == PRIMARY_GROUP {
            return false;
        }
        let Some(tabs) = self.dock.group(group).map(|model| model.tabs.clone()) else {
            return false;
        };
        let successor = self.dock.layout().closed_group_successor(group);
        for tab in &tabs {
            self.dock.close_tab_in_group(group, tab, &mut self.primary);
        }
        self.after_group_closed(group, successor);
        true
    }

    /// Dissolve the pane `group`, appending its tabs to the primary strip.
    pub fn merge_group(&mut self, group: u32) -> bool {
        let successor = self.dock.layout().closed_group_successor(group);
        let merged = self.dock.close_group(group, &mut self.primary);
        if merged {
            self.after_group_closed(group, successor);
        }
        merged
    }

    /// Dissolve every split pane into the primary strip.
    pub fn merge_all(&mut self) {
        self.dock.close_secondary(&mut self.primary);
        self.focused_group = PRIMARY_GROUP;
        self.settle();
    }

    /// True when moving `tab` out of its group to `target` would empty the primary strip, or
    /// would split a pane by its own last tab (leaving an empty pane behind).
    fn would_strand(&self, tab: &TabKind, target: u32) -> bool {
        let Some(source) = self.group_of(tab) else {
            return false;
        };
        let alone = self
            .group(source)
            .is_some_and(|model| model.tabs.len() <= 1);
        alone && (source == PRIMARY_GROUP && target != PRIMARY_GROUP || source == target)
    }

    /// Move `tab` into the existing pane `target` and focus it there. Refused (false) when the
    /// tab is the primary strip's last one.
    pub fn move_to(&mut self, tab: &TabKind, target: u32) -> bool {
        if self.would_strand(tab, target) && self.group_of(tab) != Some(target) {
            return false;
        }
        let mark = self.mark_of(tab);
        let moved = self.dock.move_tab_to_group(tab, &mut self.primary, target);
        if moved {
            self.adopt_mark(target, mark);
            self.focused_group = target;
            self.settle();
        }
        moved
    }

    /// Split `target` along `edge` with `tab` in the new pane (an open tab moves, a closed one
    /// opens there) and focus the new pane. The new group's id, or `None` when the target does
    /// not exist or the tab is the last one of the pane it would split off from.
    pub fn split(&mut self, tab: TabKind, target: u32, edge: DockEdge) -> Option<u32> {
        if matches!(&tab, TabKind::Session(id) if id.is_empty()) || self.would_strand(&tab, target)
        {
            return None;
        }
        let mark = self.mark_of(&tab);
        let new_group = self
            .dock
            .split_group(tab, &mut self.primary, target, edge)?;
        self.adopt_mark(new_group, mark);
        self.focused_group = new_group;
        self.settle();
        Some(new_group)
    }

    /// Move the tab at `from` to position `to` inside `group`, and select it there.
    pub fn reorder(&mut self, group: u32, from: usize, to: usize) -> bool {
        let Some(model) = self.group_mut(group) else {
            return false;
        };
        let Some(tab) = model.tabs.get(from).cloned() else {
            return false;
        };
        model.move_tab(from, to);
        model.select(&tab);
        self.settle();
        true
    }

    /// Pin or unpin a tab in `group`; false when the group or tab is missing.
    pub fn toggle_pin(&mut self, group: u32, kind: &TabKind) -> bool {
        let Some(model) = self.group_mut(group) else {
            return false;
        };
        if !model.tabs.contains(kind) {
            return false;
        }
        model.toggle_pin(kind);
        true
    }

    /// The colour and title mark of `tab`, in whichever group holds it.
    fn mark_of(&self, tab: &TabKind) -> Option<TabMark> {
        let group = self.group_of(tab)?;
        self.group(group)?.mark_of(tab).cloned()
    }

    fn adopt_mark(&mut self, group: u32, mark: Option<TabMark>) {
        if let (Some(mark), Some(model)) = (mark, self.group_mut(group)) {
            model.adopt_mark(mark);
        }
    }

    /// Set or clear the colour of `kind` in `group`; false when the tab is missing.
    pub fn set_tab_color(&mut self, group: u32, kind: &TabKind, color: Option<u8>) -> bool {
        self.group_mut(group)
            .is_some_and(|model| model.set_color(kind, color))
    }

    /// Set the custom title of `kind` in `group` (empty restores its own); false when missing.
    pub fn set_tab_title(&mut self, group: u32, kind: &TabKind, title: &str) -> bool {
        self.group_mut(group)
            .is_some_and(|model| model.set_title(kind, title))
    }

    /// The custom title of `tab`, in whichever group holds it.
    pub fn tab_title(&self, tab: &TabKind) -> Option<&str> {
        let group = self.group_of(tab)?;
        self.group(group)?.title_of(tab)
    }

    /// The colour index of `tab`, in whichever group holds it.
    pub fn tab_color(&self, tab: &TabKind) -> Option<u8> {
        let group = self.group_of(tab)?;
        self.group(group)?.color_of(tab)
    }

    /// Drop session tabs whose session no longer exists, in every group.
    pub fn sync_sessions(&mut self, sessions: &[String]) {
        self.primary.sync_sessions(sessions);
        self.dock.sync_sessions(sessions);
        self.settle();
    }

    // ---- layout ----

    pub fn set_split_ratio(&mut self, split_id: u32, ratio: f32) -> bool {
        self.dock.set_split_ratio(split_id, ratio)
    }

    /// Reset the root split to an even ratio.
    pub fn set_root_ratio(&mut self, ratio: f32) {
        self.dock.set_ratio(ratio);
    }

    /// Flip the axis of the split `group` sits in; the split's id.
    pub fn toggle_axis(&mut self, group: u32) -> Option<u32> {
        self.dock.toggle_parent_axis(group)
    }

    pub fn parent_axis(&self, group: u32) -> Option<SplitAxis> {
        self.dock.parent_axis(group)
    }

    // ---- invariants ----

    /// Check every invariant in the module docs.
    ///
    /// # Errors
    /// The first one that does not hold.
    pub fn validate(&self) -> Result<(), Violation> {
        self.dock.validate().map_err(Violation::Dock)?;
        if self.primary.tabs.is_empty() {
            if self.primary.active != TabKind::Session(String::new()) {
                return Err(Violation::PrimaryPlaceholder);
            }
        } else if !self.primary.tabs.contains(&self.primary.active) {
            return Err(Violation::PrimaryActiveNotOpen);
        }
        for (index, tab) in self.primary.tabs.iter().enumerate() {
            if self.primary.tabs[..index].contains(tab) {
                return Err(Violation::DuplicatePrimaryTab(tab.clone()));
            }
            if self.dock.group_of_tab(&TabModel::default(), tab).is_some() {
                return Err(Violation::TabInTwoGroups(tab.clone()));
            }
        }
        if self.focused_group != PRIMARY_GROUP && self.dock.group(self.focused_group).is_none() {
            return Err(Violation::FocusedGroupMissing(self.focused_group));
        }
        if self.area == FocusArea::Terminal && !self.terminal_visible() {
            return Err(Violation::TerminalFocusHidden);
        }
        Ok(())
    }

    fn group_mut(&mut self, group: u32) -> Option<&mut TabModel> {
        if group == PRIMARY_GROUP {
            Some(&mut self.primary)
        } else {
            self.dock.group_mut(group)
        }
    }

    /// After a pane went away: focus its successor if it had focus, then re-settle.
    fn after_group_closed(&mut self, group: u32, successor: Option<u32>) {
        if group != PRIMARY_GROUP && self.focused_group == group {
            self.focused_group = successor
                .filter(|next| *next == PRIMARY_GROUP || self.dock.group(*next).is_some())
                .unwrap_or(PRIMARY_GROUP);
        }
        self.settle();
    }

    /// Restore the focus invariants after any change.
    fn settle(&mut self) {
        if self.focused_group != PRIMARY_GROUP && self.dock.group(self.focused_group).is_none() {
            self.focused_group = PRIMARY_GROUP;
        }
        if self.area == FocusArea::Terminal && !self.terminal_visible() {
            self.area = FocusArea::Chat;
        }
        debug_assert_eq!(self.validate(), Ok(()), "workbench invariant");
    }
}

#[cfg(test)]
mod tests;
