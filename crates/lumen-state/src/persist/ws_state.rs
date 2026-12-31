//! Per-workspace session snapshots: the tabs, split dock, open editor buffers, viewer position
//! and inspector tab of workspaces that are not active right now.
//!
//! The active workspace stays in the top-level fields of the store (so the format and its
//! golden bytes are unchanged for a single-workspace session). Switching workspaces captures
//! the current one here and restores the target's snapshot; switching back — or restarting and
//! switching back — brings its tabs and buffers back.

use std::collections::HashMap;

use lumen_core::dock::SplitDock;
use lumen_core::tabs::{TabKind, TabModel};
use serde::{Deserialize, Serialize};

use crate::editor::OpenBufferRecord;
use crate::types::FocusArea;
use crate::{State, git::InspectorTab};

/// One workspace's restorable session state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WorkspaceSession {
    /// Primary tab strip; `None` when the workspace never had one.
    pub(crate) tabs: Option<TabModel>,
    /// Split layout (non-primary groups and ratios).
    pub(crate) dock: Option<SplitDock>,
    /// The diff a split pane showed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) split_diff: Option<crate::panes::SplitDiff>,
    /// The editor's split pane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) split_editor: Option<crate::editor::SplitRecord>,
    /// Open editor buffers with their scroll and caret positions.
    pub(crate) open_buffers: Vec<OpenBufferRecord>,
    /// Viewer file relative to the workspace, when one was open.
    pub(crate) viewer_path: String,
    pub(crate) viewer_scroll: f32,
    /// Right inspector visibility and selected tab.
    pub(crate) inspector_open: bool,
    pub(crate) inspector_tab: String,
    /// Focus area (`Chat`, `Files`, `Viewer`, `Terminal`).
    pub(crate) focus: String,
}

fn focus_name(area: FocusArea) -> &'static str {
    match area {
        FocusArea::Chat => "Chat",
        FocusArea::Files => "Files",
        FocusArea::Viewer => "Viewer",
        FocusArea::Terminal => "Terminal",
    }
}

fn focus_from_name(name: &str) -> FocusArea {
    match name {
        "Files" => FocusArea::Files,
        "Viewer" => FocusArea::Viewer,
        "Terminal" => FocusArea::Terminal,
        _ => FocusArea::Chat,
    }
}

/// Canonical key of a workspace in the snapshot map.
pub(crate) fn key(path: &std::path::Path) -> String {
    lumen_common::paths::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

impl WorkspaceSession {
    /// Capture the current workspace's restorable state.
    pub(crate) fn capture(state: &State) -> Self {
        let viewer_path = state
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str())
            .filter(|path| !path.starts_with("git diff") && !path.starts_with("git status"))
            .unwrap_or_default()
            .to_owned();
        Self {
            tabs: Some(state.tabs().clone()),
            dock: Some(state.dock().clone()),
            split_diff: state.split_diff_record(),
            split_editor: state.split_editor_record(),
            open_buffers: state.open_buffer_records(),
            viewer_path,
            viewer_scroll: state.preview.viewer_scroll.max(0.0),
            inspector_open: state.layout.inspector_open,
            inspector_tab: state.scm.tab.key().to_owned(),
            focus: focus_name(state.focus()).to_owned(),
        }
    }

    /// Put this snapshot back into `state` (after its per-workspace fields were reset).
    pub(crate) fn restore(self, state: &mut State) {
        let active_id = state
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let mut primary = self
            .tabs
            .unwrap_or_else(|| TabModel::new(active_id.clone()));
        // A diff and a browser page do not survive a workspace switch, like a restart.
        primary
            .tabs
            .retain(|tab| !matches!(tab, TabKind::Diff | TabKind::Browser));
        primary
            .pinned
            .retain(|tab| !matches!(tab, TabKind::Diff | TabKind::Browser));
        let dock = self.dock.unwrap_or_default();
        let session_ids: Vec<String> = state
            .sessions()
            .iter()
            .map(|session| session.id.clone())
            .collect();
        state.layout.bench = lumen_core::workbench::Workbench::restore(
            primary,
            dock,
            focus_from_name(&self.focus),
            &session_ids,
        );
        state.drop_destination_tabs();
        state.restore_split_diff(self.split_diff);
        state.sync_browser_pane();
        state.layout.inspector_open = self.inspector_open;
        if let Some(tab) = InspectorTab::parse(&self.inspector_tab) {
            state.scm.tab = tab;
        }
        state.preview.viewer_scroll = self.viewer_scroll.max(0.0);
        state.ws.restore_scroll = Some(state.preview.viewer_scroll);
        if !self.viewer_path.is_empty() {
            state.files.tree.viewer_restore_path = self.viewer_path;
        }
        if !self.open_buffers.is_empty() {
            state.seed_restore_buffers(self.open_buffers, None);
        }
        state.restore_split_editor(self.split_editor);
    }
}

/// The snapshot map without the active workspace (that one lives in the top-level fields).
pub(crate) fn map_without_active<'a>(
    map: &'a HashMap<String, WorkspaceSession>,
    cwd: &std::path::Path,
) -> std::borrow::Cow<'a, HashMap<String, WorkspaceSession>> {
    let current = key(cwd);
    if map.contains_key(&current) {
        let mut copy = map.clone();
        copy.remove(&current);
        std::borrow::Cow::Owned(copy)
    } else {
        std::borrow::Cow::Borrowed(map)
    }
}
