//! Floating terminal panel: one shell per workspace, panel geometry and open state.
//!
//! The floating shell uses the same [`TerminalState`] and actions as a docked terminal: while
//! the panel is open that state lives in `State::terms.term` (group [`FLOATING_GROUP`]) and the docked
//! pane's state waits in `State::terms.term_panes`. Closing or switching workspace stashes the shell
//! in the per-workspace map, so it keeps running and its tabs/scrollback come back intact.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{FLOATING_GROUP, TerminalState};
use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

const FILE: &str = "floating-terminal.json";
const MAX_BYTES: u64 = 256 * 1024;
const TITLEBAR_SAFE_TOP: f32 = 36.0;
const PANEL_EDGE_MARGIN: f32 = 8.0;
const DEFAULT_RIGHT_GAP: f32 = 24.0;
const DEFAULT_BOTTOM_GAP: f32 = 84.0;
/// Smallest floating panel: same bounds as the reference floating workspace.
pub(crate) const FLOATING_MIN_W: f32 = 420.0;
pub(crate) const FLOATING_MIN_H: f32 = 280.0;
/// Default floating panel size.
pub(crate) const FLOATING_DEFAULT_W: f32 = 920.0;
pub(crate) const FLOATING_DEFAULT_H: f32 = 560.0;
/// Maximized margin and bottom gap (the status bar stays visible below the panel).
const MAXIMIZED_MARGIN: f32 = 12.0;
const MAXIMIZED_BOTTOM_GAP: f32 = 36.0;

/// Window-space rectangle of the floating panel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloatingBounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for FloatingBounds {
    fn default() -> Self {
        Self {
            left: 16.0,
            top: TITLEBAR_SAFE_TOP,
            width: FLOATING_DEFAULT_W,
            height: FLOATING_DEFAULT_H,
        }
    }
}

/// Persisted panel geometry, keyed by canonical workspace path.
#[derive(Debug, Default, Serialize, Deserialize)]
struct FloatingStore {
    #[serde(default)]
    bounds: BTreeMap<String, FloatingBounds>,
    #[serde(default)]
    maximized: BTreeMap<String, bool>,
}

/// One workspace's floating terminal: its shell state and last maximized flag.
#[derive(Default)]
pub(crate) struct FloatingWorkspace {
    pub(crate) terminal: TerminalState,
}

/// All floating-terminal state owned by the app.
pub(crate) struct FloatingTerminalState {
    pub(crate) sessions: BTreeMap<String, FloatingWorkspace>,
    bounds: BTreeMap<String, FloatingBounds>,
    maximized_by_workspace: BTreeMap<String, bool>,
    pub(crate) active_key: String,
    pub(crate) open: bool,
    pub(crate) maximized: bool,
    path: PathBuf,
}

impl std::fmt::Debug for FloatingTerminalState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloatingTerminalState")
            .field("sessions", &self.sessions.len())
            .field("open", &self.open)
            .field("maximized", &self.maximized)
            .finish_non_exhaustive()
    }
}

impl FloatingTerminalState {
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let store = if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_BYTES) {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<FloatingStore>(&text).ok())
                .unwrap_or_default()
        } else {
            FloatingStore::default()
        };
        Self {
            sessions: BTreeMap::new(),
            bounds: store.bounds,
            maximized_by_workspace: store.maximized,
            active_key: String::new(),
            open: false,
            maximized: false,
            path,
        }
    }

    fn save(&self) {
        let store = FloatingStore {
            bounds: self.bounds.clone(),
            maximized: self.maximized_by_workspace.clone(),
        };
        let Ok(text) = serde_json::to_string_pretty(&store) else {
            return;
        };
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = lumen_core::fsutil::write_atomic(&self.path, text);
    }
}

impl State {
    /// Canonical workspace key for per-workspace floating state.
    pub fn floating_workspace_key(&self) -> String {
        lumen_common::paths::canonicalize(&self.ws.cwd)
            .unwrap_or_else(|_| self.ws.cwd.clone())
            .to_string_lossy()
            .into_owned()
    }

    /// Whether the floating terminal panel is open.
    pub fn floating_terminal_open(&self) -> bool {
        self.terms.floating.open
    }

    /// Whether the floating terminal panel is maximized.
    pub fn floating_terminal_maximized(&self) -> bool {
        self.terms.floating.open && self.terms.floating.maximized
    }

    /// Window-space bounds where the floating panel is drawn: maximized or its per-workspace
    /// remembered rectangle, clamped to the current window.
    pub fn floating_terminal_bounds(&self) -> FloatingBounds {
        let viewport = (
            self.layout.viewport.0.max(240.0),
            self.layout.viewport.1.max(240.0),
        );
        if self.terms.floating.maximized {
            return FloatingBounds {
                left: MAXIMIZED_MARGIN,
                top: TITLEBAR_SAFE_TOP,
                width: (viewport.0 - MAXIMIZED_MARGIN * 2.0).max(FLOATING_MIN_W),
                height: (viewport.1 - TITLEBAR_SAFE_TOP - MAXIMIZED_BOTTOM_GAP).max(FLOATING_MIN_H),
            };
        }
        if let Some(&saved) = self
            .terms
            .floating
            .bounds
            .get(&self.terms.floating.active_key)
        {
            return clamp_bounds(saved, viewport);
        }
        default_bounds(viewport)
    }

    /// Toggle the floating terminal panel; its shell keeps running while minimized.
    pub fn toggle_floating_terminal(&mut self) {
        if !self.terms.floating.open && !self.pane_prefs().floating_terminal_enabled {
            self.status =
                StatusMessage::info(crate::i18n::tr("terminal_browser.floating.disabled"));
            return;
        }
        if self.terms.floating.open {
            self.close_floating_terminal();
        } else {
            self.open_floating_terminal();
        }
    }

    /// Show the floating terminal, restoring this workspace's shell or starting one.
    pub fn open_floating_terminal(&mut self) {
        if self.terms.floating.open || !self.pane_prefs().floating_terminal_enabled {
            return;
        }
        self.close_nav_overlay();
        self.frame.context_menu = None;
        self.sync_terminal_pane();
        let dock_group = self.active_terminal_group();
        if self.terminal_tab_open()
            || self.terms.term.session.is_some()
            || !self.terms.term.tabs.is_empty()
        {
            let mut dock = std::mem::take(&mut self.terms.term);
            dock.group = dock_group;
            dock.grid_report.set(None);
            self.terms.term_panes.insert(dock_group, dock);
        }
        let key = self.floating_workspace_key();
        self.terms.floating.active_key = key.clone();
        self.terms.floating.open = true;
        self.terms.floating.maximized = self
            .terms
            .floating
            .maximized_by_workspace
            .get(&key)
            .copied()
            .unwrap_or(false);
        let workspace = self
            .terms
            .floating
            .sessions
            .remove(&key)
            .unwrap_or_default();
        let mut terminal = workspace.terminal;
        terminal.group = FLOATING_GROUP;
        self.terms.term = terminal;
        self.terms.term.grid_report.set(None);
        self.ensure_floating_shell();
        self.set_focus(FocusArea::Terminal);
        self.status = StatusMessage::info(crate::i18n::tr("terminal.floating_opened"));
        self.mark_dirty();
    }

    /// Minimize the floating terminal, keeping its shell and tabs for this workspace.
    pub fn close_floating_terminal(&mut self) {
        if !self.terms.floating.open {
            return;
        }
        let key = self.terms.floating.active_key.clone();
        let mut terminal = std::mem::take(&mut self.terms.term);
        terminal.group = FLOATING_GROUP;
        terminal.grid_report.set(None);
        let maximized = self.terms.floating.maximized;
        self.terms
            .floating
            .sessions
            .insert(key.clone(), FloatingWorkspace { terminal });
        self.terms
            .floating
            .maximized_by_workspace
            .insert(key, maximized);
        self.terms.floating.open = false;
        self.terms.floating.maximized = false;
        let dock_group = self.active_terminal_group();
        let mut dock = self
            .terms
            .term_panes
            .remove(&dock_group)
            .unwrap_or_default();
        if !self.terminal_tab_open() {
            dock.shutdown();
            dock = TerminalState::default();
        }
        dock.group = dock_group;
        self.terms.term = dock;
        self.terms.term.grid_report.set(None);
        self.adopt_orphan_terminal_panes();
        if self.focus() == FocusArea::Terminal {
            self.set_focus(FocusArea::Chat);
        }
        self.status = StatusMessage::info(crate::i18n::tr("terminal.floating_minimized"));
        self.mark_dirty();
    }

    /// Whether the floating terminal feature is on (Settings › Terminal).
    pub fn floating_terminal_enabled(&self) -> bool {
        self.pane_prefs().floating_terminal_enabled
    }

    /// Put the floating panel back at its default size and place and restore it from maximized,
    /// for every workspace.
    pub fn reset_floating_terminal_layout(&mut self) {
        self.terms.floating.bounds.clear();
        self.terms.floating.maximized = false;
        self.terms.floating.maximized_by_workspace.clear();
        self.terms.floating.save();
        self.status =
            StatusMessage::info(crate::i18n::tr("terminal_browser.floating.layout_reset"));
        self.mark_dirty();
    }

    /// Hide the floating terminal: minimize it and turn the feature off until Settings turns it
    /// back on.
    pub fn hide_floating_terminal(&mut self) {
        self.set_floating_terminal_enabled(false);
        self.status = StatusMessage::info(crate::i18n::tr("terminal_browser.floating.hidden"));
    }

    /// Maximize or restore the floating panel; remembers the choice per workspace.
    pub fn toggle_floating_terminal_maximized(&mut self) {
        if !self.terms.floating.open {
            return;
        }
        self.terms.floating.maximized = !self.terms.floating.maximized;
        self.terms.floating.maximized_by_workspace.insert(
            self.terms.floating.active_key.clone(),
            self.terms.floating.maximized,
        );
        self.terms.floating.save();
        self.mark_dirty();
    }

    fn ensure_floating_shell(&mut self) {
        if self.terms.term.session.is_some()
            || !self.terms.term.tabs.is_empty()
            || self.terms.term.restored.is_some()
        {
            return;
        }
        let (rows, cols) = self.terminal_grid_size();
        match self.open_configured_shell(rows, cols) {
            Ok(session) => {
                self.terms.term.session = Some(session);
                self.terms.term.grid = (rows, cols);
                self.terms.term.dirty = true;
                self.terms.terminal_error = None;
            }
            Err(err) => self.terms.terminal_error = Some(crate::error_text::localize(&err)),
        }
    }

    /// Stash the current workspace's floating shell and restore the new workspace's shell.
    pub(crate) fn floating_switch_workspace(&mut self, previous_key: &str) {
        if !self.terms.floating.open {
            return;
        }
        let mut current = std::mem::take(&mut self.terms.term);
        current.group = FLOATING_GROUP;
        current.grid_report.set(None);
        let maximized = self.terms.floating.maximized;
        self.terms.floating.sessions.insert(
            previous_key.to_owned(),
            FloatingWorkspace { terminal: current },
        );
        self.terms
            .floating
            .maximized_by_workspace
            .insert(previous_key.to_owned(), maximized);
        let key = self.floating_workspace_key();
        self.terms.floating.active_key = key.clone();
        self.terms.floating.maximized = self
            .terms
            .floating
            .maximized_by_workspace
            .get(&key)
            .copied()
            .unwrap_or(false);
        let workspace = self
            .terms
            .floating
            .sessions
            .remove(&key)
            .unwrap_or_default();
        let mut terminal = workspace.terminal;
        terminal.group = FLOATING_GROUP;
        self.terms.term = terminal;
        self.terms.term.grid_report.set(None);
        self.ensure_floating_shell();
    }

    /// Live bounds while dragging/resizing: replace the active workspace rectangle.
    pub(crate) fn set_floating_live_bounds(&mut self, bounds: FloatingBounds) {
        self.terms
            .floating
            .bounds
            .insert(self.terms.floating.active_key.clone(), bounds);
    }

    /// Commit a drag/resize: persist the rectangle for this workspace.
    pub(crate) fn commit_floating_bounds(&mut self) {
        self.terms.floating.save();
    }
    /// Deterministic scene: floating panel open over the chat with no PTY started.
    pub(crate) fn scene_floating_terminal(&mut self) {
        self.show_in_primary_terminal_for_scene();
        self.terms.floating.active_key = self.floating_workspace_key();
        self.terms.floating.open = true;
        self.terms.floating.maximized = false;
        self.terms.term = TerminalState {
            group: FLOATING_GROUP,
            ..TerminalState::default()
        };
        self.terms.term.grid_report.set(None);
        self.set_focus(FocusArea::Terminal);
    }

    fn show_in_primary_terminal_for_scene(&mut self) {
        self.layout
            .bench
            .show_in_primary(lumen_core::tabs::TabKind::Terminal);
        self.apply_active_tab();
    }
}

fn default_bounds(viewport: (f32, f32)) -> FloatingBounds {
    let width = FLOATING_DEFAULT_W.min((viewport.0 - 48.0).max(FLOATING_MIN_W));
    let height = FLOATING_DEFAULT_H.min((viewport.1 - 96.0).max(FLOATING_MIN_H));
    FloatingBounds {
        left: (viewport.0 - width - DEFAULT_RIGHT_GAP).max(16.0),
        top: (viewport.1 - height - DEFAULT_BOTTOM_GAP).max(TITLEBAR_SAFE_TOP),
        width,
        height,
    }
}

fn clamp_bounds(bounds: FloatingBounds, viewport: (f32, f32)) -> FloatingBounds {
    let width = bounds.width.clamp(
        FLOATING_MIN_W,
        (viewport.0 - PANEL_EDGE_MARGIN * 2.0).max(FLOATING_MIN_W),
    );
    let height = bounds.height.clamp(
        FLOATING_MIN_H,
        (viewport.1 - TITLEBAR_SAFE_TOP - PANEL_EDGE_MARGIN).max(FLOATING_MIN_H),
    );
    let max_left = (viewport.0 - width - PANEL_EDGE_MARGIN).max(PANEL_EDGE_MARGIN);
    let max_top = (viewport.1 - height - PANEL_EDGE_MARGIN).max(TITLEBAR_SAFE_TOP);
    FloatingBounds {
        left: bounds.left.clamp(PANEL_EDGE_MARGIN, max_left),
        top: bounds.top.clamp(TITLEBAR_SAFE_TOP, max_top),
        width,
        height,
    }
}

/// Apply a pointer drag/resize to the panel rectangle before clamping to the window.
pub(crate) fn drag_bounds(
    origin: FloatingBounds,
    edge: crate::drag::FloatingEdge,
    dx: f32,
    dy: f32,
    viewport: (f32, f32),
) -> FloatingBounds {
    let mut b = origin;
    match edge {
        crate::drag::FloatingEdge::Move => {
            b.left += dx;
            b.top += dy;
        }
        crate::drag::FloatingEdge::N => {
            b.top += dy;
            b.height -= dy;
        }
        crate::drag::FloatingEdge::S => b.height += dy,
        crate::drag::FloatingEdge::W => {
            b.left += dx;
            b.width -= dx;
        }
        crate::drag::FloatingEdge::E => b.width += dx,
        crate::drag::FloatingEdge::Nw => {
            b.left += dx;
            b.top += dy;
            b.width -= dx;
            b.height -= dy;
        }
        crate::drag::FloatingEdge::Ne => {
            b.top += dy;
            b.width += dx;
            b.height -= dy;
        }
        crate::drag::FloatingEdge::Sw => {
            b.left += dx;
            b.width -= dx;
            b.height += dy;
        }
        crate::drag::FloatingEdge::Se => {
            b.width += dx;
            b.height += dy;
        }
    }
    if b.width < FLOATING_MIN_W {
        if matches!(
            edge,
            crate::drag::FloatingEdge::W
                | crate::drag::FloatingEdge::Nw
                | crate::drag::FloatingEdge::Sw
        ) {
            b.left = origin.left + origin.width - FLOATING_MIN_W;
        }
        b.width = FLOATING_MIN_W;
    }
    if b.height < FLOATING_MIN_H {
        if matches!(
            edge,
            crate::drag::FloatingEdge::N
                | crate::drag::FloatingEdge::Nw
                | crate::drag::FloatingEdge::Ne
        ) {
            b.top = origin.top + origin.height - FLOATING_MIN_H;
        }
        b.height = FLOATING_MIN_H;
    }
    clamp_bounds(b, viewport)
}
