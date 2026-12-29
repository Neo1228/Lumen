//! Window size, panes, tabs, focus, drags and list scroll offsets.

use crate::DEFAULT_SIZE;
use crate::persist::{default_inspector_width, default_sidebar_width};
use lumen_core::workbench::Workbench;

use crate::drag::Drag;
use crate::extents;
use crate::kanban;
use crate::types::FocusedSeam;

/// Window size, panes, tabs, focus, drags and list scroll offsets.
pub(crate) struct Layout {
    pub(crate) extents: extents::ScrollExtents,
    pub(crate) viewport: (f32, f32),
    pub(crate) sidebar_open: bool,
    /// The user opened the sidebar in a window narrow enough to fold it.
    sidebar_peek: bool,
    /// The inspector drawer of a window too narrow for an inspector column is showing.
    inspector_peek: bool,
    pub(crate) inspector_open: bool,
    pub(crate) inspector_wide: bool,
    pub(crate) sidebar_width: f32,
    pub(crate) inspector_width: f32,
    pub(crate) sidebar_scroll: usize,
    /// The pointer drag in progress: a resize or a carried tab.
    pub(crate) drag: Drag,
    /// Lane and card keys the views registered for board drags.
    pub(crate) board_spots: kanban::BoardSpots,
    /// Every tab, pane and focus fact in one value; the centre view is derived from it.
    pub(crate) bench: Workbench,
    pub(crate) focused_seam: Option<FocusedSeam>,
    /// Key of the element a shortcut asks the window to focus (`AppSpec::focus_request`).
    pub(crate) pending_focus_key: Option<String>,
    /// Expanded split pane, drawn over the whole dock card until collapsed.
    pub(crate) expanded_group: Option<u32>,
    pub(crate) pending_window_command: Option<lumen_input::WindowCommand>,
    pub(crate) files_scroll: usize,
    pub(crate) settings_scroll: f32,
    pub(crate) inbox_scroll: usize,
}

impl Layout {
    pub(crate) fn new() -> Self {
        Self {
            extents: extents::ScrollExtents::default(),
            viewport: DEFAULT_SIZE,
            sidebar_open: true,
            sidebar_peek: false,
            inspector_peek: false,
            inspector_open: true,
            inspector_wide: false,
            sidebar_width: default_sidebar_width(),
            inspector_width: default_inspector_width(),
            sidebar_scroll: 0,
            drag: Drag::None,
            board_spots: kanban::BoardSpots::default(),
            bench: Workbench::empty(),
            focused_seam: None,
            pending_focus_key: None,
            expanded_group: None,
            pending_window_command: None,
            files_scroll: 0,
            settings_scroll: 0.0,
            inbox_scroll: 0,
        }
    }

    /// The sidebar button and chord: a first press on a window narrow enough to fold the
    /// sidebar shows it, later presses open and close it.
    pub(crate) fn toggle_sidebar(&mut self) {
        if self.sidebar_open && self.viewport.0 < 760.0 && !self.sidebar_peek {
            // Folded by the narrow window: the first press shows it.
            self.sidebar_peek = true;
        } else {
            self.sidebar_open = !self.sidebar_open;
            self.sidebar_peek = self.sidebar_open;
        }
    }

    /// The user asked for the sidebar in a window narrow enough to fold it.
    pub(crate) fn sidebar_peeked(&self) -> bool {
        self.sidebar_peek
    }

    /// Open the inspector: its column, or the drawer when the window is too narrow for one.
    pub(crate) fn reveal_inspector(&mut self) {
        self.inspector_open = true;
        self.inspector_peek = true;
    }

    pub(crate) fn close_inspector_drawer(&mut self) {
        self.inspector_peek = false;
    }

    /// Whether the drawer of a window without an inspector column was opened.
    pub(crate) fn inspector_peeked(&self) -> bool {
        self.inspector_peek
    }
}
