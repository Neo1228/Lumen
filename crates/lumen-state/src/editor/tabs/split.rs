//! The read-only split pane.

use super::*;

use serde::{Deserialize, Serialize};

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

/// The split pane as the session store keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SplitRecord {
    pub(crate) path: String,
    pub(crate) scroll: f32,
    /// The editable buffer sits in the right-hand pane.
    pub(crate) right: bool,
    pub(crate) sync: bool,
}

/// Read-only view of the split pane for the view.
#[derive(Clone, Copy, Debug)]
pub struct SplitView<'a> {
    pub path: &'a str,
    pub lines: &'a lumen_core::textlines::TextLines,
    pub scroll: f32,
    pub focused: bool,
    /// Caret (line, column) when the pane shows the buffer being edited.
    pub caret: Option<(usize, usize)>,
    /// The editable buffer sits in the right-hand pane.
    pub editor_right: bool,
}

impl State {
    /// Keep the split pane's copy current before the active buffer leaves the foreground.
    pub(super) fn sync_split_from_active(&mut self) {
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
    pub(crate) fn refresh_split_for_active(&mut self) {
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

    // ---- split pane --------------------------------------------------------------------------

    /// The split pane for the session store: the open one, or the one still to come back.
    pub(crate) fn split_editor_record(&self) -> Option<SplitRecord> {
        let tabs = &self.code.tools.tabs;
        match tabs.split.as_ref() {
            Some(split) => Some(SplitRecord {
                path: split.viewer.path.clone(),
                scroll: split.scroll.max(0.0),
                right: split.editor_right,
                sync: split.scroll_sync,
            }),
            None => tabs.pending_split.clone(),
        }
    }

    /// Bring a saved split back once the restored buffers are open.
    pub(crate) fn restore_split_editor(&mut self, record: Option<SplitRecord>) {
        self.code.tools.tabs.pending_split = record;
    }

    /// Open the waiting split, if its file came back.
    pub(super) fn apply_pending_split(&mut self) {
        let Some(record) = self.code.tools.tabs.pending_split.take() else {
            return;
        };
        let status = self.status.clone();
        if self.split_show_path(&record.path)
            && let Some(split) = self.code.tools.tabs.split.as_mut()
        {
            split.scroll = record.scroll.max(0.0);
            split.scroll_sync = record.sync;
            split.editor_right = record.right;
            split.focused = false;
        }
        self.status = status;
    }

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
            self.status = StatusMessage::info(lumen_i18n::tr(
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
            lumen_i18n::tr("state.msg.split_scroll_sync_on")
        } else {
            lumen_i18n::tr("state.msg.split_scroll_sync_off")
        });
        self.mark_dirty();
    }

    /// Split view for the side pane; `lines` follows the live buffer when both panes show the
    /// same file.
    pub fn split_editor_view(&self) -> Option<SplitView<'_>> {
        let split = self.code.tools.tabs.split.as_ref()?;
        let lines: &lumen_core::textlines::TextLines = match self.preview.viewer.as_ref() {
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
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.split_closed"));
            self.mark_dirty();
            return;
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_open_file_to_split"));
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
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.split_editor_two_panes"));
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
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.split_pane_switched_buffer"));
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
}
