//! The binary split tree: leaves point at tab groups.

use super::{DEFAULT_RATIO, MAX_RATIO, MIN_RATIO, PRIMARY_GROUP, SplitAxis};
use crate::tabs::TabModel;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

fn default_ratio() -> f32 {
    DEFAULT_RATIO
}

pub(super) const fn clamp_ratio(ratio: f32) -> f32 {
    if ratio.is_nan() {
        DEFAULT_RATIO
    } else {
        ratio.clamp(MIN_RATIO, MAX_RATIO)
    }
}

/// Binary split tree. Leaves point at tab groups; group `0` is the primary
/// group held by `State::tabs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DockLayout {
    Leaf {
        group: u32,
    },
    Split {
        id: u32,
        axis: SplitAxis,
        #[serde(default = "default_ratio")]
        ratio: f32,
        first: Box<DockLayout>,
        second: Box<DockLayout>,
    },
}

impl Default for DockLayout {
    fn default() -> Self {
        Self::Leaf {
            group: PRIMARY_GROUP,
        }
    }
}

impl DockLayout {
    fn leaves(&self, out: &mut Vec<u32>) {
        match self {
            Self::Leaf { group } => out.push(*group),
            Self::Split { first, second, .. } => {
                first.leaves(out);
                second.leaves(out);
            }
        }
    }

    pub fn leaf_groups(&self) -> Vec<u32> {
        let mut out = Vec::new();
        self.leaves(&mut out);
        out
    }

    pub(crate) fn contains_group(&self, group: u32) -> bool {
        match self {
            Self::Leaf { group: leaf } => *leaf == group,
            Self::Split { first, second, .. } => {
                first.contains_group(group) || second.contains_group(group)
            }
        }
    }

    pub(super) fn replace_leaf(&mut self, target: u32, replacement: DockLayout) -> bool {
        match self {
            Self::Leaf { group } if *group == target => {
                *self = replacement;
                true
            }
            Self::Leaf { .. } => false,
            Self::Split { first, second, .. } => {
                if first.replace_leaf(target, replacement.clone()) {
                    return true;
                }
                second.replace_leaf(target, replacement)
            }
        }
    }

    pub(super) fn remove_leaf(&mut self, target: u32) -> bool {
        let Self::Split { first, second, .. } = self else {
            return false;
        };
        if matches!(first.as_ref(), Self::Leaf { group } if *group == target) {
            let sibling = second.as_ref().clone();
            *self = sibling;
            return true;
        }
        if matches!(second.as_ref(), Self::Leaf { group } if *group == target) {
            let sibling = first.as_ref().clone();
            *self = sibling;
            return true;
        }
        first.remove_leaf(target) || second.remove_leaf(target)
    }

    /// An id that two split nodes share, if any.
    pub(super) fn duplicate_split_id(&self) -> Option<u32> {
        fn walk(node: &DockLayout, seen: &mut HashSet<u32>) -> Option<u32> {
            let DockLayout::Split {
                id, first, second, ..
            } = node
            else {
                return None;
            };
            if !seen.insert(*id) {
                return Some(*id);
            }
            walk(first, seen).or_else(|| walk(second, seen))
        }
        walk(self, &mut HashSet::new())
    }

    /// The group that should take focus once `closed` goes away:
    /// the leaf of the sibling subtree that touches the freed
    /// edge. An orthogonal split touches the edge with every child, so reading order (first)
    /// breaks the tie. `None` for a layout with one leaf.
    pub fn closed_group_successor(&self, closed: u32) -> Option<u32> {
        fn sibling_of(node: &DockLayout, closed: u32) -> Option<(&DockLayout, SplitAxis, bool)> {
            let DockLayout::Split {
                axis,
                first,
                second,
                ..
            } = node
            else {
                return None;
            };
            if matches!(**first, DockLayout::Leaf { group } if group == closed) {
                return Some((second, *axis, true));
            }
            if matches!(**second, DockLayout::Leaf { group } if group == closed) {
                return Some((first, *axis, false));
            }
            sibling_of(first, closed).or_else(|| sibling_of(second, closed))
        }
        let (mut node, axis, closed_was_first) = sibling_of(self, closed)?;
        loop {
            match node {
                DockLayout::Leaf { group } => return Some(*group),
                DockLayout::Split {
                    axis: node_axis,
                    first,
                    second,
                    ..
                } => {
                    node = if *node_axis == axis && !closed_was_first {
                        second
                    } else {
                        first
                    };
                }
            }
        }
    }

    pub(super) fn ratio_of(&self, split_id: u32) -> Option<f32> {
        match self {
            Self::Leaf { .. } => None,
            Self::Split {
                id,
                ratio,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    Some(clamp_ratio(*ratio))
                } else {
                    first
                        .ratio_of(split_id)
                        .or_else(|| second.ratio_of(split_id))
                }
            }
        }
    }

    pub(super) fn set_ratio(&mut self, split_id: u32, ratio: f32) -> bool {
        match self {
            Self::Leaf { .. } => false,
            Self::Split {
                id,
                ratio: current,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    *current = clamp_ratio(ratio);
                    true
                } else {
                    first.set_ratio(split_id, ratio) || second.set_ratio(split_id, ratio)
                }
            }
        }
    }

    pub(super) fn nearest_split_for(&self, group: u32) -> Option<u32> {
        let Self::Split {
            id, first, second, ..
        } = self
        else {
            return None;
        };
        if first.contains_group(group) {
            return first.nearest_split_for(group).or(Some(*id));
        }
        if second.contains_group(group) {
            return second.nearest_split_for(group).or(Some(*id));
        }
        None
    }

    pub(super) fn toggle_axis(&mut self, split_id: u32) -> bool {
        match self {
            Self::Leaf { .. } => false,
            Self::Split {
                id,
                axis,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    *axis = match axis {
                        SplitAxis::Horizontal => SplitAxis::Vertical,
                        SplitAxis::Vertical => SplitAxis::Horizontal,
                    };
                    true
                } else {
                    first.toggle_axis(split_id) || second.toggle_axis(split_id)
                }
            }
        }
    }

    pub(super) fn max_id(&self) -> u32 {
        match self {
            Self::Leaf { group } => *group,
            Self::Split {
                id, first, second, ..
            } => (*id).max(first.max_id()).max(second.max_id()),
        }
    }
}

pub(super) fn dedupe_split_ids(
    layout: &mut DockLayout,
    seen: &mut HashSet<u32>,
    next_id: &mut u32,
) {
    if let DockLayout::Split {
        id, first, second, ..
    } = layout
    {
        if *id == 0 || !seen.insert(*id) {
            let replacement = *next_id;
            *next_id = replacement.saturating_add(1);
            *id = replacement;
            seen.insert(replacement);
        }
        dedupe_split_ids(first, seen, next_id);
        dedupe_split_ids(second, seen, next_id);
    }
}

pub(super) fn prune_layout(
    layout: DockLayout,
    groups: &BTreeMap<u32, TabModel>,
    seen: &mut HashSet<u32>,
) -> Option<DockLayout> {
    match layout {
        DockLayout::Leaf { group } => {
            let valid = if group == PRIMARY_GROUP {
                true
            } else {
                groups
                    .get(&group)
                    .is_some_and(|model| !model.tabs.is_empty())
            };
            if valid && seen.insert(group) {
                Some(DockLayout::Leaf { group })
            } else {
                None
            }
        }
        DockLayout::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = prune_layout(*first, groups, seen);
            let second = prune_layout(*second, groups, seen);
            match (first, second) {
                (Some(first), Some(second)) => Some(DockLayout::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}
