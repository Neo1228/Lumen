//! Open editor buffers: the tab strip's state, switching, closing, reopening, reordering, the
//! recent-buffer list and the side-by-side split pane. The active buffer keeps living in the
//! state's regular viewer/editor fields; inactive buffers rest here with their text, undo
//! history, scroll and folds.

mod buffers;
mod drag;
mod model;
mod split;
pub use self::model::EditorTabInfo;
pub(super) use self::model::TabSlot;
use self::model::{ClosedTab, PendingRestore, file_title, parse_tab_key};
pub(crate) use self::model::{EditorTabs, OpenBufferRecord, StashedBuffer};
pub use self::split::SplitView;
pub(crate) use self::split::{SplitPane, SplitRecord};

use std::collections::HashMap;

use lumen_core::textfield::TextField;
use lumen_editor::editor::EditorState;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use crate::types::{FocusArea, ViewerState};
use lumen_editor::metrics::EditorMetrics;

/// Closed buffers remembered for reopen.
const CLOSED_BUFFERS_MAX: usize = 10;
/// Recent buffer paths remembered for the recent list, separate from the file picker's list.
const RECENT_BUFFERS_MAX: usize = 24;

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

    /// End preview mode on every tab (the Preview tabs setting was turned off).
    pub(crate) fn clear_preview_flags(&mut self) {
        for slot in &mut self.code.tools.tabs.slots {
            slot.preview = false;
        }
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
}
