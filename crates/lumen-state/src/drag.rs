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
    /// Dragging: `over` is the workspace card under the pointer and `zone` the part of it the
    /// pointer is on (a reorder or nest target).
    Moving {
        path: String,
        over: Option<String>,
        zone: WorkspaceDropZone,
    },
    /// Pressed on the header of the project at `root`; not yet past the drag slop.
    ProjectPressed { root: String, start: (f32, f32) },
    /// Dragging a project header: `over` is the project header under the pointer and whether the
    /// drop lands behind it (`true`) or in front of it.
    ProjectMoving {
        root: String,
        over: Option<(String, bool)>,
    },
}

/// Where on a workspace card a drop lands: just above it, nested under it or just below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceDropZone {
    /// The top gutter: put the dragged card in front of the target.
    #[default]
    Before,
    /// The card body: make the dragged worktree a child of the target.
    Nest,
    /// The bottom gutter: put the dragged card behind the target.
    After,
}

impl WorkspaceDrag {
    pub(crate) fn path(&self) -> &str {
        match self {
            Self::Pressed { path, .. } | Self::Moving { path, .. } => path,
            Self::ProjectPressed { root, .. } | Self::ProjectMoving { root, .. } => root,
        }
    }

    /// The workspace card under the pointer (a project drag has none).
    pub(crate) fn over(&self) -> Option<&str> {
        match self {
            Self::Moving { over, .. } => over.as_deref(),
            Self::Pressed { .. } | Self::ProjectPressed { .. } | Self::ProjectMoving { .. } => None,
        }
    }

    pub(crate) fn zone(&self) -> WorkspaceDropZone {
        match self {
            Self::Moving { zone, .. } => *zone,
            Self::Pressed { .. } | Self::ProjectPressed { .. } | Self::ProjectMoving { .. } => {
                WorkspaceDropZone::Before
            }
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
        self.layout.drag.tab().map(|drag| drag.tab().clone())
    }

    /// True when the picked-up tab came from a split pane.
    pub(crate) fn tab_drag_secondary(&self) -> bool {
        self.layout
            .drag
            .tab()
            .is_some_and(|drag| drag.group() != PRIMARY_GROUP)
    }

    /// The pane or edge a drop would land on.
    pub(crate) fn dock_drop(&self) -> Option<DockDropZone> {
        self.layout.drag.tab().and_then(TabDrag::zone)
    }
}
