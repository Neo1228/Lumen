//! Serde wire format (with the legacy two-group migration) and repair of
//! untrusted layouts.

use super::split_dock::SplitDock;
use super::tree::{DockLayout, clamp_ratio, dedupe_split_ids, prune_layout};
use super::{DEFAULT_RATIO, PRIMARY_GROUP, SplitAxis};
use crate::tabs::{TabKind, TabModel};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize)]
struct SplitDockSer<'a> {
    layout: &'a DockLayout,
    groups: &'a BTreeMap<u32, TabModel>,
    next_id: u32,
}

#[derive(Deserialize)]
struct SplitDockDe {
    #[serde(default)]
    layout: Option<DockLayout>,
    #[serde(default)]
    groups: BTreeMap<u32, TabModel>,
    #[serde(default)]
    next_id: u32,
    // Legacy two-group format.
    #[serde(default)]
    secondary: Option<TabModel>,
    #[serde(default)]
    axis: Option<SplitAxis>,
    #[serde(default)]
    ratio: Option<f32>,
}

impl Serialize for SplitDock {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SplitDockSer {
            layout: &self.layout,
            groups: &self.groups,
            next_id: self.next_id,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SplitDock {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = SplitDockDe::deserialize(deserializer)?;
        let mut dock = if let Some(layout) = wire.layout {
            Self {
                layout,
                groups: wire.groups,
                next_id: wire.next_id.max(1),
            }
        } else if let Some(secondary) = wire.secondary.filter(|group| !group.tabs.is_empty()) {
            let mut groups = BTreeMap::new();
            groups.insert(1, secondary);
            Self {
                layout: DockLayout::Split {
                    id: 2,
                    axis: wire.axis.unwrap_or_default(),
                    ratio: clamp_ratio(wire.ratio.unwrap_or(DEFAULT_RATIO)),
                    first: Box::new(DockLayout::Leaf { group: 0 }),
                    second: Box::new(DockLayout::Leaf { group: 1 }),
                },
                groups,
                next_id: 3,
            }
        } else {
            Self::default()
        };
        dock.sanitize();
        let max_id = dock
            .layout
            .max_id()
            .max(dock.groups.keys().copied().max().unwrap_or(0));
        dock.next_id = dock.next_id.max(max_id.saturating_add(1));
        Ok(dock)
    }
}

impl SplitDock {
    /// Strip leaves missing/empty backing groups, dedupe repeated leaves,
    /// drop orphaned groups, and make sure the primary leaf is present.
    pub(super) fn sanitize(&mut self) {
        self.groups.remove(&PRIMARY_GROUP);
        self.repair_group_tabs();
        loop {
            let layout = std::mem::take(&mut self.layout);
            let mut seen = HashSet::new();
            self.layout = prune_layout(layout, &self.groups, &mut seen).unwrap_or_default();
            if !self.layout.contains_group(PRIMARY_GROUP) {
                // A malformed tree without primary: rebuild a horizontal root
                // containing primary first and all surviving groups after it.
                let mut ids = self.layout.leaf_groups();
                ids.retain(|id| *id != PRIMARY_GROUP);
                let mut layout = DockLayout::Leaf {
                    group: PRIMARY_GROUP,
                };
                for id in ids {
                    let split_id = self.allocate_id();
                    layout = DockLayout::Split {
                        id: split_id,
                        axis: SplitAxis::Horizontal,
                        ratio: DEFAULT_RATIO,
                        first: Box::new(layout),
                        second: Box::new(DockLayout::Leaf { group: id }),
                    };
                }
                self.layout = layout;
            }
            let mut seen_ids = HashSet::new();
            let max_seen = self
                .layout
                .max_id()
                .max(self.groups.keys().copied().max().unwrap_or(0));
            let mut next_id = self.next_id.max(max_seen.saturating_add(1));
            dedupe_split_ids(&mut self.layout, &mut seen_ids, &mut next_id);
            self.next_id = self.next_id.max(next_id);
            let referenced: HashSet<u32> = self.layout.leaf_groups().into_iter().collect();
            let orphans: Vec<u32> = self
                .groups
                .keys()
                .copied()
                .filter(|id| !referenced.contains(id))
                .collect();
            if orphans.is_empty() {
                break;
            }
            for id in orphans {
                self.groups.remove(&id);
            }
        }
    }

    /// A tab lives in one group only (lowest id wins) and every group's `active` is one of its
    /// tabs; persisted state can break both, which would show one tab in two panes.
    fn repair_group_tabs(&mut self) {
        let mut seen: Vec<TabKind> = Vec::new();
        for model in self.groups.values_mut() {
            let mut kept = Vec::with_capacity(model.tabs.len());
            for tab in model.tabs.drain(..) {
                if !seen.contains(&tab) {
                    seen.push(tab.clone());
                    kept.push(tab);
                }
            }
            model.tabs = kept;
            if !model.tabs.contains(&model.active)
                && let Some(first) = model.tabs.first()
            {
                model.active = first.clone();
            }
        }
    }
}
