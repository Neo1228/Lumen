//! Stashing, closing, reopening and restoring buffers.

use super::*;

impl State {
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

    pub(super) fn stash_active_buffer(&mut self) {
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
            viewer.lines = std::sync::Arc::default();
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
            dropped: None,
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
        self.trim_resting_sources();
    }

    pub(super) fn restore_buffer_into_active(&mut self, index: usize) -> bool {
        let Some(mut payload) = self
            .code
            .tools
            .tabs
            .slots
            .get_mut(index)
            .and_then(|slot| slot.payload.take())
        else {
            return false;
        };
        self.reload_dropped(&mut payload);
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
            viewer.lines =
                std::sync::Arc::new(lumen_editor::metrics::editor_plain_lines(&editor.text));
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
        self.trim_tab_text();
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
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.viewing_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(viewer.path))),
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
        let dropped = self.code.tools.tabs.slots.iter().position(|slot| {
            slot.payload
                .as_ref()
                .is_some_and(|p| p.viewer.path == path && p.dropped.is_some())
        });
        if let Some(index) = dropped
            && let Some(mut payload) = self.code.tools.tabs.slots[index].payload.take()
        {
            self.reload_dropped(&mut payload);
            self.code.tools.tabs.slots[index].payload = Some(payload);
        }
        for slot in &mut self.code.tools.tabs.slots {
            if let Some(payload) = slot.payload.as_mut()
                && payload.viewer.path == path
                && payload.viewer.lines.is_empty()
                && let Some(editor) = payload.editor.as_ref()
            {
                payload.viewer.lines =
                    std::sync::Arc::new(lumen_editor::metrics::editor_plain_lines(&editor.text));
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

    pub(super) fn close_editor_tab_confirmed_inner(&mut self, index: usize) {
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

    pub(super) fn close_active_tab_now(&mut self) {
        self.close_active_tab_now_inner();
        self.sync_centre_tabs();
    }

    pub(super) fn close_active_tab_now_inner(&mut self) {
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
                dropped: None,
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
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.closed_buffer"));
            self.save();
            return;
        }
        let next = active.min(self.code.tools.tabs.slots.len() - 1);
        self.code.tools.tabs.active = next;
        self.restore_buffer_into_active(next);
        if self.preview.viewer.is_none() {
            self.reset_editor_tabs();
        }
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.closed_buffer"));
        self.save();
    }

    pub(super) fn remember_closed(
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
        self.trim_resting_sources();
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

    pub(super) fn close_other_editor_tabs_inner(&mut self, keep: usize) {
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

    /// True when a closed editor buffer is waiting to be reopened.
    pub fn can_reopen_editor_buffer(&self) -> bool {
        !self.code.tools.tabs.closed.is_empty()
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
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.reopened_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
            )],
        ));
        self.save();
        true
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
                    cursor: payload.cursor(),
                    editing: payload.editing(),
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
                self.apply_pending_split();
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
