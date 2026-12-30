//! `SplitDock`: tab groups plus the split tree, and the operations on them.

use super::geometry::layout_geometry;
use super::tree::{DockLayout, clamp_ratio};
use super::{DEFAULT_RATIO, DockEdge, DockGeometry, DockRect, PRIMARY_GROUP, SplitAxis};
use crate::tabs::{TabKind, TabModel};
use std::collections::BTreeMap;

/// Nested split dock state.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitDock {
    pub(super) layout: DockLayout,
    pub(super) groups: BTreeMap<u32, TabModel>,
    pub(super) next_id: u32,
}

impl Default for SplitDock {
    fn default() -> Self {
        Self {
            layout: DockLayout::default(),
            groups: BTreeMap::new(),
            next_id: 1,
        }
    }
}

/// Remove `tab` from the primary model. An empty-session placeholder that is
/// the primary's only tab is left in place.
fn detach_primary(primary: &mut TabModel, tab: &TabKind) {
    let is_empty_placeholder = matches!(tab, TabKind::Session(id) if id.is_empty());
    if is_empty_placeholder && primary.tabs.len() <= 1 {
        return;
    }
    while primary.tabs.contains(tab) {
        primary.close(tab);
    }
}

/// A structural fault [`SplitDock::validate`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockFault {
    /// A layout leaf names a group that has no tabs model.
    MissingGroup(u32),
    /// A tabs model no layout leaf points at.
    OrphanGroup(u32),
    /// Two leaves point at one group.
    DuplicateLeaf(u32),
    /// A split pane with no tabs (it should have been removed).
    EmptyGroup(u32),
    /// A group's active tab is not one of its tabs.
    ActiveNotOpen(u32),
    /// One tab is open in two groups.
    SharedTab(TabKind),
    /// Two split nodes share an id.
    DuplicateSplitId(u32),
    /// The primary group has no leaf.
    NoPrimaryLeaf,
}

impl SplitDock {
    /// Check every structural invariant of the layout and its groups.
    ///
    /// # Errors
    /// The first fault found.
    pub fn validate(&self) -> Result<(), DockFault> {
        let leaves = self.layout.leaf_groups();
        if !leaves.contains(&PRIMARY_GROUP) {
            return Err(DockFault::NoPrimaryLeaf);
        }
        let mut seen_leaf = std::collections::HashSet::new();
        for leaf in &leaves {
            if !seen_leaf.insert(*leaf) {
                return Err(DockFault::DuplicateLeaf(*leaf));
            }
            if *leaf != PRIMARY_GROUP && !self.groups.contains_key(leaf) {
                return Err(DockFault::MissingGroup(*leaf));
            }
        }
        let mut seen_tabs: Vec<&TabKind> = Vec::new();
        for (id, model) in &self.groups {
            if !seen_leaf.contains(id) {
                return Err(DockFault::OrphanGroup(*id));
            }
            if model.tabs.is_empty() {
                return Err(DockFault::EmptyGroup(*id));
            }
            if !model.tabs.contains(&model.active) {
                return Err(DockFault::ActiveNotOpen(*id));
            }
            for tab in &model.tabs {
                if seen_tabs.contains(&tab) {
                    return Err(DockFault::SharedTab(tab.clone()));
                }
                seen_tabs.push(tab);
            }
        }
        if let Some(id) = self.layout.duplicate_split_id() {
            return Err(DockFault::DuplicateSplitId(id));
        }
        Ok(())
    }

    /// Repair a layout read from an untrusted source (the same repair deserialising runs).
    pub fn repair(&mut self) {
        self.sanitize();
    }

    /// Drop from every split group the tabs `primary` already shows (the primary wins), then
    /// prune the groups that emptied.
    pub(crate) fn evict_tabs_shown_by(&mut self, primary: &TabModel) {
        for model in self.groups.values_mut() {
            model.tabs.retain(|tab| !primary.tabs.contains(tab));
            if !model.tabs.contains(&model.active)
                && let Some(first) = model.tabs.first()
            {
                model.active = first.clone();
            }
        }
        self.sanitize();
    }

    /// The first non-primary group (reading order), if the dock is split.
    #[cfg(test)]
    pub(crate) fn first_secondary(&self) -> Option<u32> {
        self.layout
            .leaf_groups()
            .into_iter()
            .find(|group| *group != PRIMARY_GROUP)
    }

    pub fn is_split(&self) -> bool {
        self.layout.leaf_groups().len() > 1
    }

    pub fn layout(&self) -> &DockLayout {
        &self.layout
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn groups(&self) -> &BTreeMap<u32, TabModel> {
        &self.groups
    }

    pub fn group(&self, id: u32) -> Option<&TabModel> {
        self.groups.get(&id)
    }

    pub fn group_mut(&mut self, id: u32) -> Option<&mut TabModel> {
        self.groups.get_mut(&id)
    }

    pub fn leaf_groups(&self) -> Vec<u32> {
        self.layout.leaf_groups()
    }

    pub fn group_rects(&self, rect: DockRect, gap: f32) -> DockGeometry {
        let mut geometry = DockGeometry::default();
        layout_geometry(&self.layout, rect, gap, &mut geometry);
        geometry
    }

    /// Find which group currently holds `tab` (`0` for primary).
    pub fn group_of_tab(&self, primary: &TabModel, tab: &TabKind) -> Option<u32> {
        if primary.tabs.contains(tab) {
            return Some(PRIMARY_GROUP);
        }
        self.groups
            .iter()
            .find(|(_, model)| model.tabs.contains(tab))
            .map(|(id, _)| *id)
    }

    pub(super) fn allocate_id(&mut self) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        id
    }

    fn renew_id(&mut self, id: u32) {
        self.next_id = self.next_id.max(id.saturating_add(1));
    }

    fn detach_tab(
        &mut self,
        primary: &mut TabModel,
        tab: &TabKind,
        preserve_group: Option<u32>,
    ) -> Option<u32> {
        if primary.tabs.contains(tab) {
            detach_primary(primary, tab);
            return Some(PRIMARY_GROUP);
        }
        let source = self
            .groups
            .iter()
            .find(|(_, model)| model.tabs.contains(tab))
            .map(|(id, _)| *id)?;
        if let Some(model) = self.groups.get_mut(&source) {
            while model.tabs.contains(tab) {
                model.close(tab);
            }
            if model.tabs.is_empty() && preserve_group != Some(source) {
                self.groups.remove(&source);
                if !self.layout.remove_leaf(source) {
                    self.layout = DockLayout::default();
                }
            }
        }
        Some(source)
    }

    fn set_group_active(&mut self, primary: &mut TabModel, group: u32, tab: TabKind) -> bool {
        if group == PRIMARY_GROUP {
            primary.set_active(tab);
            return true;
        }
        if !self.layout.contains_group(group) {
            return false;
        }
        let model = self.groups.entry(group).or_default();
        model.set_active(tab);
        true
    }

    /// Move `tab` into an existing group and activate it there.
    pub fn move_tab_to_group(
        &mut self,
        tab: &TabKind,
        primary: &mut TabModel,
        target_group: u32,
    ) -> bool {
        if target_group != PRIMARY_GROUP
            && (!self.groups.contains_key(&target_group)
                || !self.layout.contains_group(target_group))
        {
            return false;
        }
        match self.group_of_tab(primary, tab) {
            None => return false,
            Some(group) if group == target_group => {
                return self.set_group_active(primary, target_group, tab.clone());
            }
            Some(_) => {}
        }
        self.detach_tab(primary, tab, Some(target_group));
        self.set_group_active(primary, target_group, tab.clone())
    }

    /// Split `target_group` on `edge` and place `tab` in the new group.
    /// Leaves `target_group` in place even when its last tab moved out.
    pub fn split_group(
        &mut self,
        tab: TabKind,
        primary: &mut TabModel,
        target_group: u32,
        edge: DockEdge,
    ) -> Option<u32> {
        let target_exists = target_group == PRIMARY_GROUP
            || (self.groups.contains_key(&target_group)
                && self.layout.contains_group(target_group));
        if !target_exists || !self.layout.contains_group(target_group) {
            return None;
        }
        self.detach_tab(primary, &tab, Some(target_group));
        if !self.layout.contains_group(target_group) {
            return None;
        }
        let new_group = self.allocate_id();
        let split_id = self.allocate_id();
        let mut model = TabModel::default();
        model.set_active(tab);
        self.groups.insert(new_group, model);
        let new_leaf = DockLayout::Leaf { group: new_group };
        let target_leaf = DockLayout::Leaf {
            group: target_group,
        };
        let (first, second) = if edge.new_group_first() {
            (new_leaf, target_leaf)
        } else {
            (target_leaf, new_leaf)
        };
        let replacement = DockLayout::Split {
            id: split_id,
            axis: edge.axis(),
            ratio: DEFAULT_RATIO,
            first: Box::new(first),
            second: Box::new(second),
        };
        if !self.layout.replace_leaf(target_group, replacement) {
            self.groups.remove(&new_group);
            return None;
        }
        Some(new_group)
    }

    /// Close a non-primary group, merging its tabs into primary in order.
    pub fn close_group(&mut self, group: u32, primary: &mut TabModel) -> bool {
        if group == PRIMARY_GROUP {
            return false;
        }
        let Some(model) = self.groups.remove(&group) else {
            return false;
        };
        let primary_was_empty = primary.tabs.is_empty();
        let mut first_merged: Option<TabKind> = None;
        for tab in model.tabs {
            if !primary.tabs.contains(&tab) {
                if first_merged.is_none() {
                    first_merged = Some(tab.clone());
                }
                primary.tabs.push(tab);
            }
        }
        if primary_was_empty && let Some(tab) = first_merged {
            primary.active = tab;
        }
        if !self.layout.remove_leaf(group) {
            self.layout = DockLayout::default();
        }
        self.sanitize();
        true
    }

    /// Close a tab in a specific group. Drops a non-primary group when its
    /// last tab closes.
    pub fn close_tab_in_group(
        &mut self,
        group: u32,
        tab: &TabKind,
        primary: &mut TabModel,
    ) -> bool {
        if group == PRIMARY_GROUP {
            if !primary.tabs.contains(tab) {
                return false;
            }
            primary.close(tab);
            return true;
        }
        let Some(model) = self.groups.get_mut(&group) else {
            return false;
        };
        if !model.tabs.contains(tab) {
            return false;
        }
        model.close(tab);
        if model.tabs.is_empty() {
            self.groups.remove(&group);
            if !self.layout.remove_leaf(group) {
                self.layout = DockLayout::default();
            }
            self.sanitize();
        }
        true
    }

    pub fn select_tab_in_group(
        &mut self,
        group: u32,
        tab: &TabKind,
        primary: &mut TabModel,
    ) -> bool {
        if group == PRIMARY_GROUP {
            if !primary.tabs.contains(tab) {
                return false;
            }
            primary.select(tab);
            return true;
        }
        let Some(model) = self.groups.get_mut(&group) else {
            return false;
        };
        if !model.tabs.contains(tab) {
            return false;
        }
        model.select(tab);
        true
    }

    pub fn set_split_ratio(&mut self, split_id: u32, ratio: f32) -> bool {
        self.layout.set_ratio(split_id, ratio)
    }

    pub fn split_ratio(&self, split_id: u32) -> Option<f32> {
        self.layout.ratio_of(split_id)
    }

    pub fn parent_split(&self, group: u32) -> Option<(u32, SplitAxis)> {
        fn deepest(layout: &DockLayout, group: u32) -> Option<(u32, SplitAxis)> {
            let DockLayout::Split {
                id,
                axis,
                first,
                second,
                ..
            } = layout
            else {
                return None;
            };
            if matches!(first.as_ref(), DockLayout::Leaf { group: g } if *g == group)
                || matches!(second.as_ref(), DockLayout::Leaf { group: g } if *g == group)
            {
                return Some((*id, *axis));
            }
            deepest(first, group).or_else(|| deepest(second, group))
        }
        deepest(&self.layout, group)
    }

    pub fn parent_axis(&self, group: u32) -> Option<SplitAxis> {
        self.parent_split(group).map(|(_, axis)| axis)
    }

    pub fn toggle_parent_axis(&mut self, group: u32) -> Option<u32> {
        let split_id = self.layout.nearest_split_for(group)?;
        if !self.layout.toggle_axis(split_id) {
            return None;
        }
        self.renew_id(split_id);
        Some(split_id)
    }

    /// Prune invalid session tabs from every non-primary group and remove
    /// groups/leaves that become empty.
    pub fn sync_sessions(&mut self, valid_ids: &[String]) {
        for model in self.groups.values_mut() {
            model.sync_sessions(valid_ids);
        }
        self.sanitize();
    }

    /// Compatibility wrappers for the earlier two-group API.
    pub fn open_secondary(&mut self, tab: TabKind, primary: &mut TabModel) {
        let existing = self.leaf_groups();
        if let Some(group) = existing.into_iter().find(|group| *group != PRIMARY_GROUP)
            && self.groups.contains_key(&group)
        {
            let _ = self.move_tab_to_group(&tab, primary, group);
            return;
        }
        self.detach_tab(primary, &tab, None);
        let new_group = self.allocate_id();
        let split_id = self.allocate_id();
        let mut model = TabModel::default();
        model.set_active(tab);
        self.groups.insert(new_group, model);
        let replacement = DockLayout::Split {
            id: split_id,
            axis: SplitAxis::Horizontal,
            ratio: DEFAULT_RATIO,
            first: Box::new(DockLayout::Leaf {
                group: PRIMARY_GROUP,
            }),
            second: Box::new(DockLayout::Leaf { group: new_group }),
        };
        self.layout.replace_leaf(PRIMARY_GROUP, replacement);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn secondary(&self) -> Option<&TabModel> {
        self.layout
            .leaf_groups()
            .into_iter()
            .find(|group| *group != PRIMARY_GROUP)
            .and_then(|group| self.groups.get(&group))
    }

    pub fn close_secondary(&mut self, primary: &mut TabModel) {
        let groups: Vec<u32> = self
            .layout
            .leaf_groups()
            .into_iter()
            .filter(|group| *group != PRIMARY_GROUP)
            .collect();
        for group in groups {
            self.close_group(group, primary);
        }
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        if let DockLayout::Split { id, .. } = &self.layout {
            let id = *id;
            self.layout.set_ratio(id, ratio);
        }
    }

    pub fn root_ratio(&self) -> f32 {
        match &self.layout {
            DockLayout::Split { ratio, .. } => clamp_ratio(*ratio),
            DockLayout::Leaf { .. } => DEFAULT_RATIO,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn root_axis(&self) -> SplitAxis {
        match &self.layout {
            DockLayout::Split { axis, .. } => *axis,
            DockLayout::Leaf { .. } => SplitAxis::Horizontal,
        }
    }
}
