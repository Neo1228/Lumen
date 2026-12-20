//! The pointer drag in progress, as one value.
//!
//! A press can start a resize (a sidebar edge or a split seam) or pick up a tab, never both, and a
//! tab drag has two phases: pressed (the pointer has not left the click slop, so a click is still
//! a click) and moving (a drop preview exists). Separate `Option`s and flags for those facts could
//! disagree; this enum cannot.

use lumen_core::dock::{DockDropZone, PRIMARY_GROUP};
use lumen_core::tabs::TabKind;

use crate::types::DragKind;

/// The pointer's distance from the press before a tab press becomes a drag.
pub(crate) const TAB_DRAG_SLOP: f32 = 6.0;

/// What a pressed pointer is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Drag {
    #[default]
    None,
    /// Moving a sidebar edge or a split seam.
    Resize(Resize),
    /// Carrying a tab.
    Tab(TabDrag),
    /// Carrying a workspace card to another place in the list.
    Workspace(WorkspaceDrag),
    /// Carrying a board card to another lane.
    Card(crate::kanban::CardDrag),
    /// Moving or resizing the floating terminal panel.
    Floating {
        edge: FloatingEdge,
        start: (f32, f32),
        origin: crate::FloatingBounds,
    },
}

/// Which part of the floating terminal panel a drag moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatingEdge {
    Move,
    N,
    S,
    E,
    W,
    Nw,
    Ne,
    Sw,
    Se,
}

impl FloatingEdge {
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        match key.strip_prefix("floating.")? {
            "drag" => Some(Self::Move),
            "resize.n" => Some(Self::N),
            "resize.s" => Some(Self::S),
            "resize.e" => Some(Self::E),
            "resize.w" => Some(Self::W),
            "resize.nw" => Some(Self::Nw),
            "resize.ne" => Some(Self::Ne),
            "resize.sw" => Some(Self::Sw),
            "resize.se" => Some(Self::Se),
            _ => None,
        }
    }

    pub(crate) fn is_resize(self) -> bool {
        !matches!(self, Self::Move)
    }
}

/// A workspace card picked up with the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WorkspaceDrag {
    /// Pressed on `path` at `start`; not yet past the drag slop.
    Pressed { path: String, start: (f32, f32) },
    /// Dragging: `over` is the workspace card under the pointer (a reorder target).
    Moving { path: String, over: Option<String> },
}

impl WorkspaceDrag {
    pub(crate) fn path(&self) -> &str {
        match self {
            Self::Pressed { path, .. } | Self::Moving { path, .. } => path,
        }
    }

    pub(crate) fn over(&self) -> Option<&str> {
        match self {
            Self::Pressed { .. } => None,
            Self::Moving { over, .. } => over.as_deref(),
        }
    }
}

/// The edge being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resize {
    LeftSidebar,
    RightSidebar,
    /// The seam of the split node with this id.
    Split(u32),
}

/// A tab picked up with the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TabDrag {
    /// Pressed on `tab` (in `group`) at `start`; not yet moved past [`TAB_DRAG_SLOP`].
    Pressed {
        tab: TabKind,
        group: u32,
        start: (f32, f32),
    },
    /// Dragging: `over` is the tab under the pointer in the same group (a reorder target) and
    /// `zone` the pane or edge a drop would land on.
    Moving {
        tab: TabKind,
        group: u32,
        over: Option<(u32, TabKind)>,
        zone: Option<DockDropZone>,
    },
}

impl Drag {
    /// Which resize drag runs, in the shape the views read.
    pub(crate) fn kind(&self) -> Option<DragKind> {
        match self {
            Self::Resize(Resize::LeftSidebar) => Some(DragKind::LeftSidebar),
            Self::Resize(Resize::RightSidebar) => Some(DragKind::RightSidebar),
            Self::Resize(Resize::Split(_)) => Some(DragKind::Split),
            Self::None
            | Self::Tab(_)
            | Self::Workspace(_)
            | Self::Card(_)
            | Self::Floating { .. } => None,
        }
    }

    /// The split node whose seam is being dragged.
    pub(crate) fn seam(&self) -> Option<u32> {
        match self {
            Self::Resize(Resize::Split(id)) => Some(*id),
            _ => None,
        }
    }

    pub(crate) fn tab(&self) -> Option<&TabDrag> {
        match self {
            Self::Tab(drag) => Some(drag),
            _ => None,
        }
    }

    pub(crate) fn workspace(&self) -> Option<&WorkspaceDrag> {
        match self {
            Self::Workspace(drag) => Some(drag),
            _ => None,
        }
    }
}

impl TabDrag {
    pub(crate) fn tab(&self) -> &TabKind {
        match self {
            Self::Pressed { tab, .. } | Self::Moving { tab, .. } => tab,
        }
    }

    /// The group the tab was picked up from.
    pub(crate) fn group(&self) -> u32 {
        match self {
            Self::Pressed { group, .. } | Self::Moving { group, .. } => *group,
        }
    }

    #[cfg(test)]
    pub(crate) fn is_moving(&self) -> bool {
        matches!(self, Self::Moving { .. })
    }

    pub(crate) fn zone(&self) -> Option<DockDropZone> {
        match self {
            Self::Moving { zone, .. } => *zone,
            Self::Pressed { .. } => None,
        }
    }

    /// The reorder target under the pointer.
    pub(crate) fn over(&self) -> Option<&(u32, TabKind)> {
        match self {
            Self::Moving { over, .. } => over.as_ref(),
            Self::Pressed { .. } => None,
        }
    }

    /// The group of the reorder target (the primary strip when there is none).
    pub(crate) fn over_group(&self) -> u32 {
        self.over().map_or(PRIMARY_GROUP, |(group, _)| *group)
    }
}

#[cfg(test)]
impl crate::State {
    /// The tab a press picked up (still pressed or moving).
    pub(crate) fn tab_drag_tab(&self) -> Option<TabKind> {
        self.drag.tab().map(|drag| drag.tab().clone())
    }

    /// True when the picked-up tab came from a split pane.
    pub(crate) fn tab_drag_secondary(&self) -> bool {
        self.drag
            .tab()
            .is_some_and(|drag| drag.group() != PRIMARY_GROUP)
    }

    /// The tab the dragged one would be dropped before.
    pub(crate) fn tab_drop_tab(&self) -> Option<TabKind> {
        self.drag
            .tab()
            .and_then(TabDrag::over)
            .map(|(_, tab)| tab.clone())
    }

    /// The pane or edge a drop would land on.
    pub(crate) fn dock_drop(&self) -> Option<DockDropZone> {
        self.drag.tab().and_then(TabDrag::zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resize_reports_its_kind_and_seam_and_a_tab_drag_neither() {
        assert_eq!(Drag::None.kind(), None);
        assert_eq!(
            Drag::Resize(Resize::LeftSidebar).kind(),
            Some(DragKind::LeftSidebar)
        );
        assert_eq!(
            Drag::Resize(Resize::RightSidebar).kind(),
            Some(DragKind::RightSidebar)
        );
        let seam = Drag::Resize(Resize::Split(7));
        assert_eq!((seam.kind(), seam.seam()), (Some(DragKind::Split), Some(7)));
        let tab = Drag::Tab(TabDrag::Pressed {
            tab: TabKind::Settings,
            group: 2,
            start: (1.0, 2.0),
        });
        assert_eq!((tab.kind(), tab.seam()), (None, None));
        assert_eq!(tab.tab().map(TabDrag::group), Some(2));
    }

    #[test]
    fn only_a_moving_tab_has_a_drop_preview() {
        let pressed = TabDrag::Pressed {
            tab: TabKind::Inbox,
            group: 0,
            start: (0.0, 0.0),
        };
        assert!(!pressed.is_moving() && pressed.zone().is_none() && pressed.over().is_none());
        let moving = TabDrag::Moving {
            tab: TabKind::Inbox,
            group: 0,
            over: Some((3, TabKind::Terminal)),
            zone: Some(DockDropZone::Center(3)),
        };
        assert!(moving.is_moving());
        assert_eq!(moving.zone(), Some(DockDropZone::Center(3)));
        assert_eq!(moving.over_group(), 3);
        assert_eq!(pressed.over_group(), PRIMARY_GROUP);
    }
}
