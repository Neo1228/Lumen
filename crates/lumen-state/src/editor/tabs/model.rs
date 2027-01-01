//! Editor tab records and the live tab strip.

use super::budget::Dropped;
use super::*;

/// One tab as the view paints it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorTabInfo {
    pub index: usize,
    pub path: String,
    pub title: String,
    pub dirty: bool,
    pub editing: bool,
    pub active: bool,
    /// Pinned tabs sit left, stay compact and survive "close others".
    pub pinned: bool,
    /// A preview tab (italic title) is reused by the next single-click file open.
    pub preview: bool,
}

/// A saved open buffer for session restore: path, scroll offset and caret byte offset.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct OpenBufferRecord {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub scroll: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub editing: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
}

/// `editor.tab.N` (not the close or dirty sub-keys) parsed as the tab index.
pub(super) fn parse_tab_key(key: &str) -> Option<usize> {
    let rest = key.strip_prefix("editor.tab.")?;
    if rest.contains('.') {
        return None;
    }
    rest.parse().ok()
}

/// A buffer moved out of the foreground fields.
pub(crate) struct StashedBuffer {
    pub(crate) viewer: ViewerState,
    pub(crate) editor: Option<EditorState>,
    pub(crate) edit_mode: bool,
    pub(crate) scroll: f32,
    pub(crate) field: TextField,
    /// Vim marks are offsets into this buffer's text.
    pub(crate) vim_marks: lumen_editor::vim::Marks,
    pub(crate) folded_lines: Vec<usize>,
    pub(crate) fold_path: String,
    /// Content signature and the moment it was first seen, for the resting-tab auto-save.
    pub(crate) autosave_seen: crate::editor::bg_autosave::AutosaveSeen,
    /// Cached line/wrap index of the stashed buffer (reused on restore).
    pub(crate) metrics: EditorMetrics,
    /// Set when the text was given up to stay within the tab text limit.
    pub(crate) dropped: Option<Dropped>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PendingRestore {
    pub(crate) scroll: f32,
    pub(crate) cursor: Option<usize>,
    pub(crate) editing: bool,
    pub(crate) pinned: bool,
    pub(crate) preview: bool,
}

pub(crate) struct TabSlot {
    pub(crate) id: u64,
    pub(crate) path: String,
    pub(crate) payload: Option<StashedBuffer>,
    pub(crate) pinned: bool,
    pub(crate) preview: bool,
}

pub(crate) struct ClosedTab {
    pub(crate) payload: StashedBuffer,
    pub(crate) index: usize,
    pub(crate) pinned: bool,
    pub(crate) preview: bool,
}

/// Every open buffer and the split pane.
#[derive(Default)]
pub(crate) struct EditorTabs {
    pub(crate) slots: Vec<TabSlot>,
    pub(crate) active: usize,
    /// When the resting tabs were last scanned for auto-save and disk changes.
    pub(crate) bg_scanned: Option<std::time::Instant>,
    pub(crate) next_id: u64,
    pub(crate) closed: Vec<ClosedTab>,
    pub(crate) split: Option<SplitPane>,
    /// A restored split waiting for its file to open.
    pub(crate) pending_split: Option<SplitRecord>,
    /// Recently focused buffer paths, newest first.
    pub(crate) recent_buffers: Vec<String>,
    /// Saved scroll/caret to apply when a buffer finishes loading from a restored session.
    pub(crate) pending_restore: HashMap<String, PendingRestore>,
    /// Buffers still to reopen in order after a session restore.
    pub(crate) restore_queue: Vec<OpenBufferRecord>,
    /// The buffer the restored session wants in front once the queue drains.
    pub(crate) restore_active: Option<String>,
    /// True once `restore_queue` has been seeded.
    pub(crate) restoring: bool,
    /// Tab drag in progress: source index and the x where the press started.
    pub(crate) tab_drag: Option<(usize, f32)>,
    /// The next file open requested a preview tab (single click in the file tree).
    pub(crate) open_preview: bool,
    /// The in-flight async open is a preview (consumed when it lands).
    pub(crate) pending_preview_intent: bool,
    /// While the landing open is in flight: the new tab is a preview.
    pub(crate) pending_new_preview: bool,
    /// Slot index where a reused preview tab's replacement lands.
    pub(crate) replace_preview_index: Option<usize>,
    /// While set, bringing a buffer forward leaves the centre strip's choice alone (restore).
    pub(crate) quiet_centre: bool,
}

pub(super) fn file_title(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}
