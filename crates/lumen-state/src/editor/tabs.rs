//! Open editor buffers: the tab strip's state, switching, closing, reopening, reordering, the
//! recent-buffer list and the side-by-side split pane. The active buffer keeps living in the
//! state's regular viewer/editor fields; inactive buffers rest here with their text, undo
//! history, scroll and folds.

use std::collections::HashMap;

use lumen_core::textfield::TextField;
use lumen_editor::editor::EditorState;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::editor::metrics::EditorMetrics;
use crate::status::StatusMessage;
use crate::types::{FocusArea, ViewerState};

/// Closed buffers remembered for reopen.
const CLOSED_BUFFERS_MAX: usize = 10;
/// Recent buffer paths remembered for the recent list, separate from the file picker's list.
const RECENT_BUFFERS_MAX: usize = 24;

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
    #[serde(default, skip_serializing_if = "is_false")]
    pub editing: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub preview: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// `editor.tab.N` (not the close or dirty sub-keys) parsed as the tab index.
fn parse_tab_key(key: &str) -> Option<usize> {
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
    pub(crate) autosave_seen: super::bg_autosave::AutosaveSeen,
    /// Cached line/wrap index of the stashed buffer (reused on restore).
    pub(crate) metrics: EditorMetrics,
}

#[derive(Clone, Copy, Debug, Default)]
struct PendingRestore {
    scroll: f32,
    cursor: Option<usize>,
    editing: bool,
    pinned: bool,
    preview: bool,
}

pub(super) struct TabSlot {
    pub(super) id: u64,
    pub(super) path: String,
    pub(super) payload: Option<StashedBuffer>,
    pinned: bool,
    preview: bool,
}

struct ClosedTab {
    payload: StashedBuffer,
    index: usize,
    pinned: bool,
    preview: bool,
}

/// The second editor pane: a read-only view of a buffer beside the primary pane, with its own
/// scroll offset.
pub(crate) struct SplitPane {
    pub(crate) viewer: ViewerState,
    pub(crate) scroll: f32,
    pub(crate) focused: bool,
    /// Both panes scroll together while on.
    pub(crate) scroll_sync: bool,
    /// The editable buffer sits in the right-hand pane (a click in the split pane swapped the
    /// two buffers but each content stays on its side).
    pub(crate) editor_right: bool,
    /// Height the view last reported for the split body, for scroll limits.
    pub(crate) view_h: std::cell::Cell<f32>,
}

/// Read-only view of the split pane for the view.
#[derive(Clone, Copy, Debug)]
pub struct SplitView<'a> {
    pub path: &'a str,
    pub lines: &'a [String],
    pub scroll: f32,
    pub focused: bool,
    /// Caret (line, column) when the pane shows the buffer being edited.
    pub caret: Option<(usize, usize)>,
    /// The editable buffer sits in the right-hand pane.
    pub editor_right: bool,
}

/// Every open buffer and the split pane.
#[derive(Default)]
pub(crate) struct EditorTabs {
    pub(super) slots: Vec<TabSlot>,
    active: usize,
    /// When the resting tabs were last scanned for auto-save and disk changes.
    pub(super) bg_scanned: Option<std::time::Instant>,
    next_id: u64,
    closed: Vec<ClosedTab>,
    pub(crate) split: Option<SplitPane>,
    /// Recently focused buffer paths, newest first.
    recent_buffers: Vec<String>,
    /// Saved scroll/caret to apply when a buffer finishes loading from a restored session.
    pending_restore: HashMap<String, PendingRestore>,
    /// Buffers still to reopen in order after a session restore.
    restore_queue: Vec<OpenBufferRecord>,
    /// The buffer the restored session wants in front once the queue drains.
    restore_active: Option<String>,
    /// True once `restore_queue` has been seeded.
    restoring: bool,
    /// Tab drag in progress: source index and the x where the press started.
    tab_drag: Option<(usize, f32)>,
    /// The next file open requested a preview tab (single click in the file tree).
    pub(crate) open_preview: bool,
    /// The in-flight async open is a preview (consumed when it lands).
    pub(crate) pending_preview_intent: bool,
    /// While the landing open is in flight: the new tab is a preview.
    pub(crate) pending_new_preview: bool,
    /// Slot index where a reused preview tab's replacement lands.
    replace_preview_index: Option<usize>,
    /// While set, bringing a buffer forward leaves the centre strip's choice alone (restore).
    pub(crate) quiet_centre: bool,
}

fn file_title(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

impl State {
    /// Every open buffer, in tab order.
    pub fn editor_tabs(&self) -> Vec<EditorTabInfo> {
        let mut out = Vec::new();
        for (index, slot) in self.code.tools.tabs.slots.iter().enumerate() {
            if slot.id == 0 {
                continue;
            }
            if slot.payload.is_none() {
                let Some(viewer) = self.preview.viewer.as_ref() else {
                    continue;
                };
                out.push(EditorTabInfo {
                    index,
                    path: viewer.path.clone(),
                    title: file_title(&viewer.path),
                    dirty: self.code.editor.as_ref().is_some_and(|editor| editor.dirty),
                    editing: self.code.edit_mode,
                    active: index == self.code.tools.tabs.active,
                    pinned: slot.pinned,
                    preview: slot.preview && self.app.settings_ui.prefs.preview_tabs,
                });
            } else if let Some(payload) = slot.payload.as_ref() {
                out.push(EditorTabInfo {
                    index,
                    path: payload.viewer.path.clone(),
                    title: file_title(&payload.viewer.path),
                    dirty: payload.editor.as_ref().is_some_and(|editor| editor.dirty),
                    editing: payload.edit_mode,
                    active: false,
                    pinned: slot.pinned,
                    preview: slot.preview && self.app.settings_ui.prefs.preview_tabs,
                });
            }
        }
        out
    }

    /// Index of the open buffer showing `path`.
    pub fn editor_tab_for_path(&self, path: &str) -> Option<usize> {
        for (index, slot) in self.code.tools.tabs.slots.iter().enumerate() {
            if slot.id == 0 {
                continue;
            }
            let slot_path = if slot.payload.is_none() {
                self.preview
                    .viewer
                    .as_ref()
                    .map(|viewer| viewer.path.as_str())
            } else {
                slot.payload.as_ref().map(|p| p.viewer.path.as_str())
            };
            if slot_path == Some(path) {
                return Some(index);
            }
        }
        None
    }

    /// Open tab showing a path as the user requested it (relative, "./x", or absolute under the
    /// workspace).
    pub(crate) fn editor_tab_for_request(&self, requested: &str) -> Option<usize> {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(index) = self.editor_tab_for_path(trimmed) {
            return Some(index);
        }
        let target = if std::path::Path::new(trimmed).is_absolute() {
            std::path::PathBuf::from(trimmed)
        } else {
            self.ws.cwd.join(trimmed)
        };
        let target = lumen_common::paths::canonicalize(&target).ok()?;
        for (index, slot) in self.code.tools.tabs.slots.iter().enumerate() {
            if slot.id == 0 {
                continue;
            }
            let path = if slot.payload.is_none() {
                self.preview
                    .viewer
                    .as_ref()
                    .map(|viewer| viewer.path.as_str())
            } else {
                slot.payload.as_ref().map(|p| p.viewer.path.as_str())
            };
            let Some(path) = path else {
                continue;
            };
            let candidate = if std::path::Path::new(path).is_absolute() {
                std::path::PathBuf::from(path)
            } else {
                self.ws.cwd.join(path)
            };
            if lumen_common::paths::canonicalize(&candidate).ok().as_ref() == Some(&target) {
                return Some(index);
            }
        }
        None
    }

    /// Paths of recently focused buffers, newest first.
    pub fn recent_buffers(&self) -> &[String] {
        &self.code.tools.tabs.recent_buffers
    }

    pub(crate) fn remember_buffer(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        self.code
            .tools
            .tabs
            .recent_buffers
            .retain(|entry| entry != path);
        self.code
            .tools
            .tabs
            .recent_buffers
            .insert(0, path.to_owned());
        self.code
            .tools
            .tabs
            .recent_buffers
            .truncate(RECENT_BUFFERS_MAX);
    }

    /// Open `raw_path` as a preview tab when the Preview tabs setting is on (single click in
    /// the file tree). A double-click, edit, pin or move makes a preview tab permanent.
    pub fn open_file_preview(&mut self, raw_path: &str) {
        self.code.tools.tabs.open_preview = self.app.settings_ui.prefs.preview_tabs;
        self.open_file(raw_path);
        self.code.tools.tabs.open_preview = false;
    }

    /// Whether the slot at `index` is pinned.
    pub fn editor_tab_pinned(&self, index: usize) -> bool {
        self.code
            .tools
            .tabs
            .slots
            .get(index)
            .is_some_and(|slot| slot.id != 0 && slot.pinned)
    }

    /// The preview slot a single click may reuse: unpinned, undirtied and not in editing.
    fn preview_slot_index(&self) -> Option<usize> {
        let active = self.code.tools.tabs.active;
        self.code
            .tools
            .tabs
            .slots
            .iter()
            .enumerate()
            .find_map(|(index, slot)| {
                if slot.id == 0 || !slot.preview || slot.pinned {
                    return None;
                }
                let dirty = if index == active && slot.payload.is_none() {
                    self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
                        || self.code.edit_mode
                } else {
                    slot.payload
                        .as_ref()
                        .is_some_and(|payload| payload.edit_mode && payload.editor.is_some())
                };
                (!dirty).then_some(index)
            })
    }

    /// Index where the next pinned tab goes (end of the pinned prefix).
    fn pinned_insert_index(&self) -> usize {
        self.code
            .tools
            .tabs
            .slots
            .iter()
            .take_while(|slot| slot.id != 0 && slot.pinned)
            .count()
    }

    /// Clear the foreground buffer fields without remembering it.
    fn clear_live_viewer_fields(&mut self) {
        self.lsp_close_editor();
        self.preview.viewer = None;
        self.code.editor = None;
        self.code.edit_mode = false;
        self.code.tools.field = TextField::default();
        self.code.tools.vim_marks.clear();
        self.code.tools.multi.clear();
        self.code.tools.bar = None;
        self.code.tools.prompt = None;
        self.code.tools.metrics = std::cell::RefCell::new(EditorMetrics::default());
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
        self.code.tools.folded_lines.clear();
        self.code.tools.fold_path.clear();
        self.preview.viewer_scroll = 0.0;
    }

    /// Turn the active tab from a preview into a permanent tab (on edit, double-click or pin).
    pub(crate) fn promote_preview_active(&mut self) {
        let active = self.code.tools.tabs.active;
        if let Some(slot) = self.code.tools.tabs.slots.get_mut(active)
            && slot.preview
        {
            slot.preview = false;
            self.save();
        }
    }

    /// Double-click on a preview tab makes it permanent.
    pub fn make_editor_tab_permanent(&mut self, index: usize) {
        if let Some(slot) = self.code.tools.tabs.slots.get_mut(index)
            && slot.id != 0
            && slot.preview
        {
            slot.preview = false;
            self.save();
        }
    }

    /// Pin the tab at `index`: it moves to the end of the pinned group and stays open through
    /// "close others".
    pub fn pin_editor_tab(&mut self, index: usize) {
        self.set_editor_tab_pinned(index, true);
    }

    /// Pin or unpin the tab at `index`.
    pub fn toggle_pin_editor_tab(&mut self, index: usize) {
        let pinned = self.editor_tab_pinned(index);
        self.set_editor_tab_pinned(index, !pinned);
    }

    fn set_editor_tab_pinned(&mut self, index: usize, pinned: bool) {
        self.set_editor_tab_pinned_inner(index, pinned);
        self.sync_centre_tabs();
    }

    fn set_editor_tab_pinned_inner(&mut self, index: usize, pinned: bool) {
        if self
            .code
            .tools
            .tabs
            .slots
            .get(index)
            .is_none_or(|slot| slot.id == 0 || slot.pinned == pinned)
        {
            return;
        }
        let active_id = self
            .code
            .tools
            .tabs
            .slots
            .get(self.code.tools.tabs.active)
            .map(|slot| slot.id);
        let mut slot = self.code.tools.tabs.slots.remove(index);
        slot.pinned = pinned;
        if pinned {
            slot.preview = false;
        }
        let insert_at = self.pinned_insert_index();
        self.code.tools.tabs.slots.insert(insert_at, slot);
        if let Some(active_id) = active_id
            && let Some(active) = self
                .code
                .tools
                .tabs
                .slots
                .iter()
                .position(|slot| slot.id == active_id)
        {
            self.code.tools.tabs.active = active;
        }
        self.save();
    }

    /// Before a freshly opened file becomes the active buffer: reuse a preview tab or stash the
    /// current buffer in its tab and add a new active slot. Called from the file-open path.
    pub(crate) fn begin_opened_tab(&mut self) {
        // A file read anew starts at the same revision as before: the caches keyed on it must
        // not answer for the old text.
        self.code.tools.fold_cache.borrow_mut().forget();
        self.code.tools.outline.forget();
        let preview_enabled = self.app.settings_ui.prefs.preview_tabs;
        let preview_intent =
            std::mem::take(&mut self.code.tools.tabs.pending_preview_intent) && preview_enabled;
        self.code.tools.tabs.pending_new_preview = false;
        self.code.tools.tabs.replace_preview_index = None;
        let mut live_dropped = false;
        if preview_intent {
            if let Some(index) = self.preview_slot_index() {
                let was_active = index == self.code.tools.tabs.active;
                self.code.tools.tabs.slots.remove(index);
                self.code.tools.tabs.replace_preview_index =
                    Some(index.min(self.code.tools.tabs.slots.len()));
                self.code.tools.tabs.pending_new_preview = true;
                if was_active {
                    self.clear_live_viewer_fields();
                    self.code.tools.tabs.active = self
                        .code
                        .tools
                        .tabs
                        .replace_preview_index
                        .unwrap_or(0)
                        .min(self.code.tools.tabs.slots.len().saturating_sub(1));
                    live_dropped = true;
                } else if index < self.code.tools.tabs.active {
                    self.code.tools.tabs.active -= 1;
                }
            } else {
                self.code.tools.tabs.pending_new_preview = true;
            }
        }
        if live_dropped {
            return;
        }
        let active = self.code.tools.tabs.active;
        let active_valid = self
            .code
            .tools
            .tabs
            .slots
            .get(active)
            .is_some_and(|slot| slot.id != 0);
        if active_valid && self.preview.viewer.is_some() {
            self.stash_active_buffer();
        } else {
            // No real tab yet (first file, or a viewer set directly): drop placeholders.
            self.code.tools.tabs.slots.retain(|slot| slot.id != 0);
            self.code.tools.tabs.active = 0;
        }
        self.clear_live_viewer_fields();
    }

    /// After the viewer fields were filled with a freshly read file: name the active slot and
    /// apply restored scroll/caret, then note it in the recent list.
    pub(crate) fn finish_opened_tab(&mut self) {
        let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            return;
        };
        let preview_enabled = self.app.settings_ui.prefs.preview_tabs;
        let preview_intent = std::mem::take(&mut self.code.tools.tabs.pending_new_preview);
        let restore = self.code.tools.tabs.pending_restore.remove(&path);
        let pinned = restore.is_some_and(|restore| restore.pinned);
        let restored_preview = restore.is_some_and(|restore| restore.preview);
        let preview = if pinned {
            false
        } else if restored_preview {
            preview_enabled
        } else {
            preview_intent && preview_enabled
        };
        self.code.tools.tabs.next_id = self.code.tools.tabs.next_id.saturating_add(1);
        let id = self.code.tools.tabs.next_id;
        // A reused preview keeps its place; a new pinned tab joins the pinned group; any other
        // tab takes the slot right after the previously active one, and becomes active.
        let insert_at = if let Some(at) = self.code.tools.tabs.replace_preview_index.take() {
            at.min(self.code.tools.tabs.slots.len())
        } else if pinned {
            self.pinned_insert_index()
        } else if self.code.tools.tabs.slots.is_empty() {
            0
        } else {
            (self.code.tools.tabs.active + 1).min(self.code.tools.tabs.slots.len())
        };
        self.code.tools.tabs.slots.insert(
            insert_at,
            TabSlot {
                id,
                path: path.clone(),
                payload: None,
                pinned,
                preview,
            },
        );
        self.code.tools.tabs.active = insert_at;
        if let Some(restore) = restore {
            if restore.editing {
                self.enter_edit_mode();
            }
            if let Some(cursor) = restore.cursor
                && let Some(editor) = self.code.editor.as_mut()
            {
                let cursor = lumen_core::textfield::boundary::floor(&editor.text, cursor);
                editor.cursor = cursor;
                editor.anchor = None;
                self.code.tools.field = TextField::default();
            }
            let max = self.viewer_content_bound();
            self.preview.viewer_scroll = restore.scroll.max(0.0).clamp(0.0, max);
            if restore.editing {
                self.ensure_editor_caret_visible();
            }
        }
        if self.code.tools.tabs.split.is_some() {
            self.refresh_split_for_active();
        }
        self.sync_table_view_path();
        self.remember_buffer(&path);
    }

    /// Keep the split pane's copy current before the active buffer leaves the foreground.
    fn sync_split_from_active(&mut self) {
        let same = self
            .code
            .tools
            .tabs
            .split
            .as_ref()
            .zip(self.preview.viewer.as_ref())
            .is_some_and(|(split, viewer)| split.viewer.path == viewer.path);
        if same {
            self.refresh_split_for_active();
        }
    }

    /// Copy the active viewer into the split pane when both show the same buffer.
    pub(super) fn refresh_split_for_active(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return;
        };
        let Some(split) = self.code.tools.tabs.split.as_mut() else {
            return;
        };
        if split.viewer.path == viewer.path {
            let mut copy = viewer.clone();
            copy.rev = copy.rev.wrapping_add(1);
            copy.search.clear();
            copy.search_matches.clear();
            copy.search_index = 0;
            split.viewer = copy;
        }
    }

    fn stash_active_buffer(&mut self) {
        self.sync_split_from_active();
        let Some(viewer) = self.preview.viewer.take() else {
            return;
        };
        let active = self.code.tools.tabs.active;
        if self.code.tools.tabs.slots.is_empty() {
            self.code.tools.tabs.slots.push(TabSlot {
                id: 0,
                path: String::new(),
                payload: None,
                pinned: false,
                preview: false,
            });
            self.code.tools.tabs.active = 0;
        }
        let index = active.min(self.code.tools.tabs.slots.len() - 1);
        // Keep the tab's document open on its language server: switching back reuses the
        // server and the synced text instead of a didClose/didOpen round-trip.
        let mut viewer = viewer;
        if self.code.edit_mode && self.code.editor.is_some() {
            // `editor.text` owns the buffer while it is stashed; do not keep a second line copy.
            viewer.lines = std::sync::Arc::new(Vec::new());
        }
        let payload = StashedBuffer {
            viewer,
            editor: self.code.editor.take(),
            edit_mode: self.code.edit_mode,
            scroll: self.preview.viewer_scroll,
            field: std::mem::take(&mut self.code.tools.field),
            vim_marks: std::mem::take(&mut self.code.tools.vim_marks),
            folded_lines: std::mem::take(&mut self.code.tools.folded_lines),
            fold_path: std::mem::take(&mut self.code.tools.fold_path),
            autosave_seen: None,
            metrics: self.code.tools.metrics.replace(EditorMetrics::default()),
        };
        // Cursors and `U` belong to the buffer that is leaving.
        self.code.tools.multi.clear();
        self.code.tools.vim.reset_history();
        self.code.tools.tabs.slots[index].path = payload.viewer.path.clone();
        self.code.tools.tabs.slots[index].payload = Some(payload);
        self.code.edit_mode = false;
        self.preview.viewer_scroll = 0.0;
        self.code.tools.bar = None;
        self.code.tools.metrics = std::cell::RefCell::new(EditorMetrics::default());
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
    }

    fn restore_buffer_into_active(&mut self, index: usize) -> bool {
        let Some(payload) = self
            .code
            .tools
            .tabs
            .slots
            .get_mut(index)
            .and_then(|slot| slot.payload.take())
        else {
            return false;
        };
        let path = payload.viewer.path.clone();
        self.code.tools.tabs.active = index;
        self.code.tools.tabs.slots[index].path = path;
        self.preview.viewer = Some(payload.viewer);
        self.code.editor = payload.editor;
        self.code.edit_mode = payload.edit_mode && self.code.editor.is_some();
        if self.code.edit_mode
            && let (Some(viewer), Some(editor)) =
                (self.preview.viewer.as_mut(), self.code.editor.as_ref())
            && viewer.lines.is_empty()
        {
            viewer.lines = std::sync::Arc::new(super::editor_plain_lines(&editor.text));
        }
        self.preview.viewer_scroll = payload.scroll;
        self.code.tools.field = payload.field;
        self.code.tools.vim_marks = payload.vim_marks;
        self.code.tools.folded_lines = payload.folded_lines;
        self.code.tools.fold_path = payload.fold_path;
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
        let mut metrics = payload.metrics;
        metrics.rebase_editor_rev(self.code.tools.text_rev);
        self.code.tools.metrics = std::cell::RefCell::new(metrics);
        self.code.tools.bar = None;
        self.code.tools.prompt = None;
        self.code.tools.bracket_cache.set(None);
        if self.code.edit_mode {
            self.lsp_open_editor();
        }
        self.sync_table_view_path();
        self.remember_buffer(&self.code.tools.tabs.slots[index].path.clone());
        self.save();
        true
    }

    /// Switch the foreground to the buffer at `index` in the tab strip.
    pub fn switch_editor_tab(&mut self, index: usize) {
        if index >= self.code.tools.tabs.slots.len() || index == self.code.tools.tabs.active {
            return;
        }
        if self.code.tools.tabs.slots[index].id == 0 {
            return;
        }
        if self.preview.viewer.is_some() {
            self.stash_active_buffer();
            if !self.restore_buffer_into_active(index) {
                return;
            }
        } else {
            if !self.restore_buffer_into_active(index) {
                return;
            }
        }
        if !self.editor_in_centre() {
            self.reveal_inspector();
        }
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        let group = self
            .preview
            .viewer
            .as_ref()
            .and_then(|viewer| {
                self.layout
                    .bench
                    .group_of(&lumen_core::tabs::TabKind::Editor(viewer.path.clone()))
            })
            .unwrap_or(lumen_core::dock::PRIMARY_GROUP);
        self.set_focused_group(group);
        if let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        {
            self.show_editor_centre(&path);
        }
        if let Some(viewer) = self.preview.viewer.as_ref() {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.viewing_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(viewer.path))),
                )],
            ));
        }
    }

    /// Make the buffer `path` the live one without moving focus or the layout: a pane that
    /// shows it took the keyboard, or the live one left the screen.
    pub(crate) fn bring_buffer_forward(&mut self, path: &str) {
        let Some(index) = self.editor_tab_for_path(path) else {
            return;
        };
        if index == self.code.tools.tabs.active || self.code.tools.tabs.slots[index].id == 0 {
            return;
        }
        if self.preview.viewer.is_some() {
            self.stash_active_buffer();
        }
        if self.restore_buffer_into_active(index) {
            self.preview.viewer_preview = false;
        }
    }

    /// What a pane draws for the open buffer `path` while another buffer is the live one.
    pub fn editor_peek(&self, path: &str) -> Option<crate::panes::PeekView<'_>> {
        let payload = self
            .code
            .tools
            .tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .find(|payload| payload.viewer.path == path)?;
        Some(crate::panes::PeekView {
            lines: &payload.viewer.lines,
            scroll: payload.scroll,
            dirty: payload.editor.as_ref().is_some_and(|editor| editor.dirty),
        })
    }

    /// Scroll a pane whose buffer is not the live one; the buffer keeps the place.
    pub(crate) fn scroll_peek(&mut self, path: &str, delta: f32) {
        let row_h = self.editor_row_height();
        let mut moved = false;
        for slot in &mut self.code.tools.tabs.slots {
            if let Some(payload) = slot.payload.as_mut()
                && payload.viewer.path == path
            {
                let max = (payload.viewer.lines.len() as f32 - 1.0).max(0.0) * row_h;
                let next = (payload.scroll - delta).clamp(0.0, max);
                moved = (next - payload.scroll).abs() > f32::EPSILON;
                payload.scroll = next;
            }
        }
        if moved {
            self.mark_dirty();
        }
    }

    /// Give a stashed buffer that was being edited its lines back, for a pane that draws it.
    pub(crate) fn fill_stashed_lines(&mut self, path: &str) {
        for slot in &mut self.code.tools.tabs.slots {
            if let Some(payload) = slot.payload.as_mut()
                && payload.viewer.path == path
                && payload.viewer.lines.is_empty()
                && let Some(editor) = payload.editor.as_ref()
            {
                payload.viewer.lines = std::sync::Arc::new(super::editor_plain_lines(&editor.text));
            }
        }
    }

    /// Close the tab at `index`. A pinned tab asks first when the setting is on; a dirty buffer
    /// asks next; the closed buffer can be reopened.
    pub fn close_editor_tab(&mut self, index: usize) {
        let Some(slot) = self.code.tools.tabs.slots.get(index) else {
            return;
        };
        if slot.id == 0 {
            return;
        }
        if slot.pinned && self.app.settings_ui.prefs.confirm_close_pinned {
            let label = file_title(&slot.path.clone());
            self.open_confirm_close_pinned_tab(&format!("editor.tab.{index}"), &label);
            return;
        }
        self.close_editor_tab_confirmed(index);
    }

    /// Close the editor tab `key` (`editor.tab.N`) after its pinned-tab confirmation.
    pub(crate) fn close_pinned_editor_tab_key(&mut self, key: &str) -> bool {
        let Some(index) = key
            .strip_prefix("editor.tab.")
            .and_then(|rest| rest.parse::<usize>().ok())
        else {
            return false;
        };
        if self
            .code
            .tools
            .tabs
            .slots
            .get(index)
            .is_none_or(|slot| slot.id == 0)
        {
            return false;
        }
        self.close_editor_tab_confirmed(index);
        true
    }

    pub(crate) fn close_editor_tab_confirmed(&mut self, index: usize) {
        self.close_editor_tab_confirmed_inner(index);
        self.sync_centre_tabs();
    }

    fn close_editor_tab_confirmed_inner(&mut self, index: usize) {
        if index >= self.code.tools.tabs.slots.len() || self.code.tools.tabs.slots[index].id == 0 {
            return;
        }
        let active = self.code.tools.tabs.active;
        if index != active {
            let dirty = self.code.tools.tabs.slots[index]
                .payload
                .as_ref()
                .and_then(|payload| payload.editor.as_ref())
                .is_some_and(|editor| editor.dirty);
            if dirty {
                // Bring it forward so the usual Save/Discard/Cancel prompt has one buffer to act on.
                self.switch_editor_tab(index);
                if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
                    self.guard_unsaved(crate::editor::PendingAction::CloseTab(index));
                    return;
                }
            }
            let removed = self.code.tools.tabs.slots.remove(index);
            let pinned = removed.pinned;
            let preview = removed.preview;
            if let Some(payload) = removed.payload {
                self.remember_closed(payload, index, pinned, preview);
            }
            let active = if index < active {
                active.saturating_sub(1)
            } else {
                active
            };
            self.code.tools.tabs.active =
                active.min(self.code.tools.tabs.slots.len().saturating_sub(1));
            self.save();
            return;
        }
        if self.guard_unsaved(crate::editor::PendingAction::CloseTab(index)) {
            return;
        }
        self.close_active_tab_now();
    }

    fn close_active_tab_now(&mut self) {
        self.close_active_tab_now_inner();
        self.sync_centre_tabs();
    }

    fn close_active_tab_now_inner(&mut self) {
        let active = self
            .code
            .tools
            .tabs
            .active
            .min(self.code.tools.tabs.slots.len().saturating_sub(1));
        if self.code.tools.tabs.slots.get(active).is_none() {
            self.reset_editor_tabs();
            return;
        }
        if self.code.edit_mode {
            self.lsp_close_editor();
        }
        let removed = self.code.tools.tabs.slots.remove(active);
        let pinned = removed.pinned;
        let preview = removed.preview;
        // The active slot holds the live buffer; move it into the closed stack.
        let mut closed_now: Option<StashedBuffer> = removed.payload;
        if let Some(viewer) = self.preview.viewer.take() {
            self.code.tools.multi.clear();
            self.code.tools.vim.reset_history();
            closed_now = Some(StashedBuffer {
                viewer,
                editor: self.code.editor.take(),
                edit_mode: self.code.edit_mode,
                scroll: self.preview.viewer_scroll,
                field: std::mem::take(&mut self.code.tools.field),
                vim_marks: std::mem::take(&mut self.code.tools.vim_marks),
                folded_lines: std::mem::take(&mut self.code.tools.folded_lines),
                fold_path: std::mem::take(&mut self.code.tools.fold_path),
                autosave_seen: None,
                metrics: self.code.tools.metrics.replace(EditorMetrics::default()),
            });
        }
        self.code.edit_mode = false;
        self.preview.viewer_scroll = 0.0;
        self.code.tools.bar = None;
        self.code.tools.prompt = None;
        self.code.tools.metrics = std::cell::RefCell::new(EditorMetrics::default());
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
        if let Some(payload) = closed_now {
            self.remember_closed(payload, active, pinned, preview);
        }
        self.code.tools.tabs.slots.retain(|slot| slot.id != 0);
        if self.code.tools.tabs.slots.is_empty() {
            self.reset_editor_tabs();
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.closed_buffer"));
            self.save();
            return;
        }
        let next = active.min(self.code.tools.tabs.slots.len() - 1);
        self.code.tools.tabs.active = next;
        self.restore_buffer_into_active(next);
        if self.preview.viewer.is_none() {
            self.reset_editor_tabs();
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.closed_buffer"));
        self.save();
    }

    fn remember_closed(
        &mut self,
        payload: StashedBuffer,
        index: usize,
        pinned: bool,
        preview: bool,
    ) {
        self.code.tools.tabs.closed.push(ClosedTab {
            payload,
            index,
            pinned,
            preview,
        });
        if self.code.tools.tabs.closed.len() > CLOSED_BUFFERS_MAX {
            self.code.tools.tabs.closed.remove(0);
        }
    }

    /// Close the foreground buffer.
    pub fn close_active_editor_tab(&mut self) {
        let active = self.code.tools.tabs.active;
        if self
            .code
            .tools
            .tabs
            .slots
            .get(active)
            .is_some_and(|slot| slot.id != 0)
        {
            self.close_editor_tab(active);
        } else {
            self.close_viewer();
        }
    }

    /// Close every buffer except the tab at `keep` and every pinned tab.
    pub fn close_other_editor_tabs(&mut self, keep: usize) {
        self.close_other_editor_tabs_inner(keep);
        self.sync_centre_tabs();
    }

    fn close_other_editor_tabs_inner(&mut self, keep: usize) {
        let len = self.code.tools.tabs.slots.len();
        if keep >= len || self.code.tools.tabs.slots[keep].id == 0 {
            return;
        }
        let targets: Vec<usize> = self
            .code
            .tools
            .tabs
            .slots
            .iter()
            .enumerate()
            .filter(|(index, slot)| slot.id != 0 && *index != keep && !slot.pinned)
            .map(|(index, _)| index)
            .collect();
        if targets.is_empty() {
            return;
        }
        // Make the kept tab active so its live buffer is never dropped with the others.
        if targets.contains(&self.code.tools.tabs.active) {
            let active_dirty = self.code.editor.as_ref().is_some_and(|editor| editor.dirty);
            if active_dirty {
                return;
            }
            self.switch_editor_tab(keep);
        }
        for index in targets.into_iter().rev() {
            if index >= self.code.tools.tabs.slots.len() {
                continue;
            }
            let slot = &self.code.tools.tabs.slots[index];
            if slot.id == 0 || slot.pinned {
                continue;
            }
            let dirty = slot
                .payload
                .as_ref()
                .and_then(|payload| payload.editor.as_ref())
                .is_some_and(|editor| editor.dirty);
            if dirty || index == self.code.tools.tabs.active {
                continue;
            }
            let removed = self.code.tools.tabs.slots.remove(index);
            if index < self.code.tools.tabs.active {
                self.code.tools.tabs.active -= 1;
            }
            if let Some(payload) = removed.payload {
                self.remember_closed(payload, index, removed.pinned, removed.preview);
            }
        }
        self.save();
    }

    /// End preview mode on every tab (the Preview tabs setting was turned off).
    pub(crate) fn clear_preview_flags(&mut self) {
        for slot in self.code.tools.tabs.slots.iter_mut() {
            slot.preview = false;
        }
    }

    /// True when a closed editor buffer is waiting to be reopened.
    pub fn can_reopen_editor_buffer(&self) -> bool {
        !self.code.tools.tabs.closed.is_empty()
    }

    /// Slot index of the active editor tab (when a real buffer is in front).
    pub fn active_editor_tab_index(&self) -> Option<usize> {
        let active = self.code.tools.tabs.active;
        self.code
            .tools
            .tabs
            .slots
            .get(active)
            .is_some_and(|slot| slot.id != 0)
            .then_some(active)
    }

    /// Open editor tabs in cycling order: most-recent for `TabOrder::MostRecent`, strip order
    /// otherwise.
    fn editor_tab_cycle_order(&self) -> Vec<usize> {
        let slots = &self.code.tools.tabs.slots;
        if self.app.settings_ui.prefs.tab_order != crate::TabOrder::MostRecent {
            return slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.id != 0)
                .map(|(index, _)| index)
                .collect();
        }
        let path_of = |index: usize| -> Option<&str> {
            let slot = slots.get(index)?;
            if slot.id == 0 {
                return None;
            }
            if slot.payload.is_none() {
                self.preview
                    .viewer
                    .as_ref()
                    .map(|viewer| viewer.path.as_str())
            } else {
                slot.payload.as_ref().map(|p| p.viewer.path.as_str())
            }
        };
        let mut order = Vec::new();
        for path in &self.code.tools.tabs.recent_buffers {
            if let Some(index) = slots.iter().enumerate().find_map(|(index, slot)| {
                (slot.id != 0 && path_of(index) == Some(path.as_str())).then_some(index)
            }) && !order.contains(&index)
            {
                order.push(index);
            }
        }
        for (index, slot) in slots.iter().enumerate() {
            if slot.id != 0 && !order.contains(&index) {
                order.push(index);
            }
        }
        order
    }

    /// Ctrl+Tab over the editor tab strip: step in recency or strip order and show the switcher.
    pub fn cycle_editor_tab(&mut self, delta: i32) {
        let order = self.editor_tab_cycle_order();
        let len = order.len();
        if len <= 1 {
            return;
        }
        let current = order
            .iter()
            .position(|index| *index == self.code.tools.tabs.active)
            .unwrap_or(0);
        let next_pos = ((current as i32 + delta).rem_euclid(len as i32)) as usize;
        let Some(&target) = order.get(next_pos) else {
            return;
        };
        self.switch_editor_tab(target);
        let slots = &self.code.tools.tabs.slots;
        let items: Vec<crate::TabSwitcherItem> = order
            .iter()
            .map(|&index| {
                let slot = &slots[index];
                let (path, dirty) = if slot.payload.is_none() {
                    (
                        self.preview
                            .viewer
                            .as_ref()
                            .map(|v| v.path.clone())
                            .unwrap_or_default(),
                        self.code.editor.as_ref().is_some_and(|editor| editor.dirty),
                    )
                } else {
                    let payload = slot.payload.as_ref();
                    (
                        payload.map(|p| p.viewer.path.clone()).unwrap_or_default(),
                        payload
                            .and_then(|p| p.editor.as_ref())
                            .is_some_and(|editor| editor.dirty),
                    )
                };
                crate::TabSwitcherItem {
                    label: file_title(&path),
                    detail: path,
                    active: index == target,
                    dirty,
                    pinned: slot.pinned,
                    preview: slot.preview && self.app.settings_ui.prefs.preview_tabs,
                }
            })
            .collect();
        self.show_tab_switcher(items, next_pos);
    }

    /// Bring back the most recently closed buffer in its tab position.
    pub fn reopen_closed_buffer(&mut self) -> bool {
        let Some(closed) = self.code.tools.tabs.closed.pop() else {
            return false;
        };
        let path = closed.payload.viewer.path.clone();
        // A buffer that is already open is just brought forward.
        if let Some(index) = self.editor_tab_for_path(&path) {
            self.switch_editor_tab(index);
            return true;
        }
        if self.preview.viewer.is_some() {
            self.stash_active_buffer();
        } else {
            self.code.tools.tabs.slots.retain(|slot| slot.id != 0);
        }
        self.code.tools.tabs.next_id = self.code.tools.tabs.next_id.saturating_add(1);
        let id = self.code.tools.tabs.next_id;
        let pinned = closed.pinned && !closed.preview;
        let pinned_count = self.pinned_insert_index();
        let index = if pinned {
            closed.index.min(pinned_count)
        } else {
            closed
                .index
                .clamp(pinned_count, self.code.tools.tabs.slots.len())
        };
        self.code.tools.tabs.slots.insert(
            index,
            TabSlot {
                id,
                path: path.clone(),
                payload: Some(closed.payload),
                pinned,
                preview: closed.preview && !pinned,
            },
        );
        self.code.tools.tabs.active = index;
        self.restore_buffer_into_active(index);
        if !self.editor_in_centre() {
            self.reveal_inspector();
        }
        self.set_focus(FocusArea::Viewer);
        self.show_editor_centre(&path);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.reopened_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
            )],
        ));
        self.save();
        true
    }

    /// Middle-click closes the tab under the pointer without switching to it: `editor.tab.N`
    /// closes a buffer, and the shell tab keys (`tab.*`, `dock.<n>.tab.*`) close that tab.
    /// Pinned tabs never close on middle-click.
    pub fn handle_middle_click(&mut self, key: Option<&str>) -> bool {
        if let Some(rest) = key.and_then(|key| key.strip_prefix("editor.tab.")) {
            if let Ok(index) = rest.parse::<usize>()
                && self.editor_tabs().iter().any(|tab| tab.index == index)
            {
                if self.editor_tab_pinned(index) {
                    return false;
                }
                self.close_editor_tab(index);
                return true;
            }
            return false;
        }
        self.handle_tab_middle_click(key)
    }

    /// Move the tab at `from` so it sits at index `to` (both clamped into the strip and the
    /// tab's pin group). Moving makes a preview tab permanent.
    pub fn move_editor_tab(&mut self, from: usize, to: usize) -> bool {
        let len = self.code.tools.tabs.slots.len();
        if from >= len || len < 2 || self.code.tools.tabs.slots[from].id == 0 {
            return false;
        }
        let pinned_count = self.pinned_insert_index();
        let slot_pinned = self.code.tools.tabs.slots[from].pinned;
        let (lo, hi) = if slot_pinned {
            (0, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, len - 1)
        };
        let to = to.clamp(lo, hi);
        if from == to {
            return false;
        }
        let active_id = self
            .code
            .tools
            .tabs
            .slots
            .get(self.code.tools.tabs.active)
            .map(|slot| slot.id);
        let mut slot = self.code.tools.tabs.slots.remove(from);
        slot.preview = false;
        self.code.tools.tabs.slots.insert(to, slot);
        if let Some(active_id) = active_id
            && let Some(index) = self
                .code
                .tools
                .tabs
                .slots
                .iter()
                .position(|slot| slot.id == active_id)
        {
            self.code.tools.tabs.active = index;
        }
        self.save();
        true
    }

    /// A press on a tab (`editor.tab.N`) may become a drag reorder.
    pub(crate) fn editor_tab_drag_start(&mut self, key: Option<&str>, x: f32) {
        let Some(index) = key.and_then(parse_tab_key) else {
            self.code.tools.tabs.tab_drag = None;
            return;
        };
        self.code.tools.tabs.tab_drag = Some((index, x));
    }

    /// While dragging, hovering over another tab moves the held tab to that position.
    pub(crate) fn editor_tab_drag_over(&mut self, key: Option<&str>) {
        let Some((from, start_x)) = self.code.tools.tabs.tab_drag else {
            return;
        };
        let _ = start_x;
        let Some(to) = key.and_then(parse_tab_key) else {
            return;
        };
        if to == from || to >= self.code.tools.tabs.slots.len() {
            return;
        }
        if self.move_editor_tab(from, to) {
            self.code.tools.tabs.tab_drag = Some((to, start_x));
        }
    }

    /// Release ends a tab drag.
    pub(crate) fn editor_tab_drag_end(&mut self) {
        self.code.tools.tabs.tab_drag = None;
    }

    /// Drop every tab and buffer; used when leaving the viewer for the file list.
    pub(crate) fn reset_editor_tabs(&mut self) {
        self.reset_editor_tabs_inner();
        self.sync_centre_tabs();
    }

    fn reset_editor_tabs_inner(&mut self) {
        self.code.tools.table_reset();
        self.code.tools.tabs.slots.clear();
        self.code.tools.tabs.active = 0;
        self.code.tools.tabs.split = None;
        self.code.tools.tabs.pending_restore.clear();
        self.code.tools.tabs.restore_queue.clear();
        self.code.tools.tabs.restoring = false;
        self.code.tools.tabs.restore_active = None;
        self.code.tools.tabs.open_preview = false;
        self.code.tools.tabs.pending_preview_intent = false;
        self.code.tools.tabs.pending_new_preview = false;
        self.code.tools.tabs.replace_preview_index = None;
        self.code.tools.tabs.tab_drag = None;
    }

    // ---- split pane --------------------------------------------------------------------------

    /// Whether the split editor pane is open.
    pub fn split_editor_open(&self) -> bool {
        self.code.tools.tabs.split.is_some()
    }

    /// Whether the two panes scroll in lockstep.
    pub fn split_scroll_sync(&self) -> bool {
        self.code
            .tools
            .tabs
            .split
            .as_ref()
            .is_some_and(|split| split.scroll_sync)
    }

    /// Turn scroll sync on (aligning the split pane to the primary scroll) or off (leaving the
    /// split pane at the shared offset).
    pub fn toggle_split_scroll_sync(&mut self) {
        let primary = self.preview.viewer_scroll;
        let max_split = self.max_split_scroll();
        let Some(split) = self.code.tools.tabs.split.as_mut() else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.open_the_split_editor_to_sync_scrolling",
            ));
            return;
        };
        split.scroll_sync = !split.scroll_sync;
        split.scroll = if split.scroll_sync {
            primary
        } else {
            primary.clamp(0.0, max_split)
        };
        let on = split.scroll_sync;
        self.status = StatusMessage::info(if on {
            crate::i18n::tr("state.msg.split_scroll_sync_on")
        } else {
            crate::i18n::tr("state.msg.split_scroll_sync_off")
        });
        self.mark_dirty();
    }

    /// Split view for the side pane; `lines` follows the live buffer when both panes show the
    /// same file.
    pub fn split_editor_view(&self) -> Option<SplitView<'_>> {
        let split = self.code.tools.tabs.split.as_ref()?;
        let lines: &[String] = match self.preview.viewer.as_ref() {
            Some(viewer) if viewer.path == split.viewer.path => &viewer.lines,
            _ => &split.viewer.lines,
        };
        let scroll = if split.scroll_sync {
            self.preview.viewer_scroll
        } else {
            split.scroll
        };
        Some(SplitView {
            path: &split.viewer.path,
            lines,
            scroll,
            focused: split.focused,
            caret: self.split_caret_for(&split.viewer.path),
            editor_right: split.editor_right,
        })
    }

    /// Open the split pane with the active buffer, or close it when already open.
    pub fn toggle_split_editor(&mut self) {
        if self.code.tools.tabs.split.is_some() {
            self.code.tools.tabs.split = None;
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.split_closed"));
            self.mark_dirty();
            return;
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_open_file_to_split"));
            return;
        };
        let mut copy = viewer.clone();
        copy.rev = copy.rev.wrapping_add(1);
        copy.search.clear();
        copy.search_matches.clear();
        copy.search_index = 0;
        copy.selected_line = None;
        self.code.tools.tabs.split = Some(SplitPane {
            viewer: copy,
            scroll: self.preview.viewer_scroll,
            focused: false,
            scroll_sync: false,
            editor_right: false,
            view_h: std::cell::Cell::new(0.0),
        });
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.split_editor_two_panes"));
        self.mark_dirty();
    }

    /// Put another open buffer into the split pane; `None` when no buffer matches.
    pub fn split_show_path(&mut self, path: &str) -> bool {
        if self.split_editor_open()
            && self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == path)
        {
            self.focus_primary_pane();
            return true;
        }
        let Some(index) = self.editor_tab_for_path(path) else {
            return false;
        };
        let viewer = if index == self.code.tools.tabs.active {
            self.preview.viewer.clone()
        } else {
            self.code.tools.tabs.slots[index]
                .payload
                .as_ref()
                .map(|payload| payload.viewer.clone())
        };
        let Some(mut viewer) = viewer else {
            return false;
        };
        viewer.rev = viewer.rev.wrapping_add(1);
        viewer.search.clear();
        viewer.search_matches.clear();
        viewer.search_index = 0;
        viewer.selected_line = None;
        match self.code.tools.tabs.split.as_mut() {
            Some(split) => {
                split.viewer = viewer;
                split.scroll = 0.0;
                split.focused = true;
                split.view_h.set(0.0);
            }
            None => {
                self.code.tools.tabs.split = Some(SplitPane {
                    viewer,
                    scroll: 0.0,
                    focused: true,
                    scroll_sync: false,
                    editor_right: false,
                    view_h: std::cell::Cell::new(0.0),
                });
            }
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.split_pane_switched_buffer"));
        self.mark_dirty();
        true
    }

    /// Give the split pane keyboard scrolling.
    pub fn focus_split_pane(&mut self) {
        if let Some(split) = self.code.tools.tabs.split.as_mut() {
            split.focused = true;
            self.mark_dirty();
        }
    }

    /// Give the primary pane keyboard scrolling.
    pub fn focus_primary_pane(&mut self) {
        if let Some(split) = self.code.tools.tabs.split.as_mut() {
            split.focused = false;
            self.mark_dirty();
        }
    }

    /// Height the view reported for the split body.
    pub fn report_split_view_height(&self, height: f32) {
        if let Some(split) = self.code.tools.tabs.split.as_ref() {
            split.view_h.set(height.max(1.0));
        }
    }

    /// Largest scroll offset of the split pane.
    pub fn max_split_scroll(&self) -> f32 {
        let Some(split) = self.code.tools.tabs.split.as_ref() else {
            return 0.0;
        };
        let lines = self.split_editor_view().map_or(0, |view| view.lines.len());
        let row_h = self.editor_row_height();
        let view_h = split.view_h.get();
        let view_h = if view_h > 1.0 {
            view_h
        } else {
            (self.layout.viewport.1 - 120.0).max(80.0)
        };
        (lines as f32 * row_h - view_h).max(0.0)
    }

    /// Row height used by the split pane's plain rows.
    pub fn split_row_height(&self) -> f32 {
        self.editor_row_height()
    }

    /// Keys that scroll the split pane when it owns the keyboard.
    pub(crate) fn split_key_scroll(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        let Some(split) = self.code.tools.tabs.split.as_ref() else {
            return false;
        };
        if !split.focused || self.code.edit_mode || self.chats.searching {
            return false;
        }
        let row = self.split_row_height();
        let view_h = {
            let reported = split.view_h.get();
            if reported > 1.0 {
                reported
            } else {
                (self.layout.viewport.1 - 120.0).max(80.0)
            }
        };
        let page = ((view_h / row).floor() - 1.0).max(1.0) * row;
        let max = self.max_split_scroll();
        let next = match key {
            KeyInput::Up => split.scroll - row,
            KeyInput::Down => split.scroll + row,
            KeyInput::PageUp => split.scroll - page,
            KeyInput::PageDown => split.scroll + page,
            KeyInput::Home => 0.0,
            KeyInput::End => max,
            _ => return false,
        };
        let mut synced: Option<f32> = None;
        if let Some(split) = self.code.tools.tabs.split.as_mut() {
            split.scroll = next.clamp(0.0, max);
            if split.scroll_sync {
                synced = Some(split.scroll);
            }
        }
        if let Some(value) = synced {
            let primary_max = self.max_viewer_scroll();
            self.preview.viewer_scroll = value.clamp(0.0, primary_max);
        }
        self.mark_dirty();
        true
    }

    /// Scroll the focused viewer pane (split when it has the keyboard, otherwise primary) by
    /// `delta` pixels. Negative scrolls up, matching wheel deltas.
    pub(crate) fn scroll_viewer_wheel(&mut self, delta: f32) {
        if self
            .code
            .tools
            .tabs
            .split
            .as_ref()
            .is_some_and(|split| split.focused)
        {
            let max = self.max_split_scroll();
            let mut synced: Option<f32> = None;
            if let Some(split) = self.code.tools.tabs.split.as_mut() {
                let base = if split.scroll_sync {
                    self.preview.viewer_scroll
                } else {
                    split.scroll
                };
                split.scroll = (base - delta).clamp(0.0, max);
                if split.scroll_sync {
                    synced = Some(split.scroll);
                }
            }
            if let Some(value) = synced {
                let primary_max = self.max_viewer_scroll();
                self.preview.viewer_scroll = value.clamp(0.0, primary_max);
            }
            self.mark_dirty();
            return;
        }
        let max = self.max_viewer_scroll();
        let mut base = self.preview.viewer_scroll.min(max);
        if self.viewer_pdf_active() && self.pdf_bottom_pending() {
            base = max;
            self.pdf_clear_bottom_pending();
        }
        let want = base - delta;
        if self.viewer_pdf_active()
            && !self.inspector().edit_mode
            && self.inspector().viewer.is_some()
        {
            if want > max + 0.5 && delta < 0.0 && self.pdf_next_from_bottom() {
                return;
            }
            if want < -0.5 && delta > 0.0 && self.pdf_prev_at_bottom() {
                return;
            }
        }
        self.preview.viewer_scroll = want.clamp(0.0, max);
        self.mark_dirty();
    }

    // ---- session restore ---------------------------------------------------------------------

    /// Open buffers with their scroll and cursor positions for the session store.
    pub(crate) fn open_buffer_records(&self) -> Vec<OpenBufferRecord> {
        let mut out: Vec<OpenBufferRecord> = Vec::new();
        let active = self.code.tools.tabs.active;
        for (index, slot) in self.code.tools.tabs.slots.iter().enumerate() {
            if slot.id == 0 {
                continue;
            }
            if slot.payload.is_none() {
                let Some(viewer) = self.preview.viewer.as_ref() else {
                    continue;
                };
                out.push(OpenBufferRecord {
                    path: viewer.path.clone(),
                    scroll: self.preview.viewer_scroll.max(0.0),
                    cursor: self.code.editor.as_ref().map(|editor| editor.cursor),
                    editing: self.code.edit_mode && self.code.editor.is_some(),
                    active: index == active,
                    pinned: slot.pinned,
                    preview: slot.preview,
                });
            } else if let Some(payload) = slot.payload.as_ref() {
                out.push(OpenBufferRecord {
                    path: payload.viewer.path.clone(),
                    scroll: payload.scroll.max(0.0),
                    cursor: payload.editor.as_ref().map(|editor| editor.cursor),
                    editing: payload.edit_mode && payload.editor.is_some(),
                    active: false,
                    pinned: slot.pinned,
                    preview: slot.preview,
                });
            }
        }
        out
    }

    /// Seed the restore queue from saved open buffers. The active buffer is opened last so it
    /// ends up in front.
    pub(crate) fn seed_restore_buffers(
        &mut self,
        records: Vec<OpenBufferRecord>,
        active_cursor: Option<usize>,
    ) {
        let records: Vec<OpenBufferRecord> = records
            .into_iter()
            .filter(|record| !record.path.is_empty())
            .collect();
        if records.is_empty() {
            if let Some(path) = self
                .preview
                .viewer
                .as_ref()
                .map(|viewer| viewer.path.clone())
            {
                self.code.tools.tabs.pending_restore.insert(
                    path,
                    PendingRestore {
                        scroll: self.preview.viewer_scroll.max(0.0),
                        cursor: active_cursor.filter(|c| *c > 0),
                        editing: false,
                        pinned: false,
                        preview: false,
                    },
                );
            }
            return;
        }
        let active = records
            .iter()
            .find(|record| record.active)
            .map(|record| record.path.clone());
        self.code.tools.tabs.restore_active = active;
        for record in &records {
            let cursor = if record.active && record.cursor.is_none() {
                active_cursor
            } else {
                record.cursor
            };
            self.code.tools.tabs.pending_restore.insert(
                record.path.clone(),
                PendingRestore {
                    scroll: record.scroll,
                    cursor: cursor.filter(|c| *c > 0),
                    editing: record.editing,
                    pinned: record.pinned,
                    preview: record.preview,
                },
            );
        }
        self.code.tools.tabs.restore_queue = records;
        self.code.tools.tabs.restoring = true;
    }

    /// Next buffer path to open for a restored session, if any.
    pub(crate) fn take_restore_next(&mut self) -> Option<String> {
        if self.code.tools.tabs.restore_queue.is_empty() {
            if self.code.tools.tabs.restoring {
                self.code.tools.tabs.restoring = false;
                let wanted = self.code.tools.tabs.restore_active.take();
                if let Some(path) = wanted
                    && let Some(index) = self.editor_tab_for_path(&path)
                    && index != self.code.tools.tabs.active
                {
                    self.code.tools.tabs.quiet_centre = true;
                    self.switch_editor_tab(index);
                    self.code.tools.tabs.quiet_centre = false;
                }
                self.sync_centre_tabs();
            }
            return None;
        }
        let next = self.code.tools.tabs.restore_queue.remove(0);
        Some(next.path)
    }

    /// True when a restored session seeded buffers to open.
    pub(crate) fn has_restore_seed(&self) -> bool {
        self.code.tools.tabs.restoring || !self.code.tools.tabs.restore_queue.is_empty()
    }

    /// True while a restored session still has buffers to open.
    pub(crate) fn restoring_buffers(&self) -> bool {
        self.code.tools.tabs.restoring || !self.code.tools.tabs.restore_queue.is_empty()
    }
}
