//! Scroll limits: one source of truth per scrollable region.
//!
//! The view measures what it draws and reports it through [`State::report_scroll_extent`]
//! (and the transcript cells for chat); until a frame reports, limits come from the shared
//! constants in `lumen_core::layout`, never from a free-floating pixel guess.

use std::cell::{Cell, RefCell};

use lumen_core::layout::{
    self, CHAT_COMPOSER_RESERVE_H, CHAT_MAX_WIDTH, CHAT_TRANSCRIPT_PAD_H, INBOX_MAX_PREVIEW_LINES,
    INBOX_SCROLL_STEP, SETTINGS_BASE_CONTENT_H, SETTINGS_ROW_H, VIEWER_BODY_PAD, VIEWER_CHROME_H,
    VIEWER_FOOTER_H,
};

use crate::State;
use crate::model::Session;
use crate::types::ViewerState;
use lumen_editor::code_scan::{Carry, Syntax};

/// Scrollable pages whose extent the view reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollRegion {
    Settings,
    Inbox,
    Tasks,
    PullRequest,
}

/// Last (content height, visible height) the view measured per region.
#[derive(Default)]
pub(crate) struct ScrollExtents {
    settings: Cell<Option<(f32, f32)>>,
    inbox: Cell<Option<(f32, f32)>>,
    tasks: Cell<Option<(f32, f32)>>,
    pull_request: Cell<Option<(f32, f32)>>,
    viewer: RefCell<Option<(String, f32, f32)>>,
    dialog: Cell<Option<(f32, f32)>>,
    dialog_scroll: Cell<f32>,
    /// `(content, visible)` height of a context menu taller than the window.
    menu: Cell<Option<(f32, f32)>>,
    menu_scroll: Cell<f32>,
}

impl ScrollExtents {
    /// A menu opens at its top.
    pub(crate) fn reset_menu(&self) {
        self.menu.set(None);
        self.menu_scroll.set(0.0);
    }
}

impl ScrollExtents {
    pub(crate) fn extent(&self, region: ScrollRegion) -> Option<(f32, f32)> {
        match region {
            ScrollRegion::Settings => self.settings.get(),
            ScrollRegion::Inbox => self.inbox.get(),
            ScrollRegion::Tasks => self.tasks.get(),
            ScrollRegion::PullRequest => self.pull_request.get(),
        }
    }
}

fn valid(content_h: f32, view_h: f32) -> bool {
    content_h.is_finite() && view_h.is_finite() && content_h >= 0.0 && view_h > 0.0
}

/// Average advance of a 13px proportional glyph, used only before the view reports a transcript.
const CHAT_GLYPH_W: f32 = 7.2;
const CHAT_LINE_H: f32 = 20.0;
const CHAT_MESSAGE_GAP: f32 = 16.0;
const CHAT_TOOL_ROW_H: f32 = 28.0;

fn wrapped_lines(text: &str, chars_per_line: usize) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.lines()
        .map(|line| line.chars().count().div_ceil(chars_per_line).max(1))
        .sum()
}

/// Word-wrapped line count of `text` in a `width`-wide column of 13px text, from real glyph metrics.
pub(crate) fn measured_lines(text: &str, size: f32, width: f32) -> usize {
    let limit = width.max(size * 2.0);
    let measure = |s: &str| lumen_input::measure_text(s, size, false, false);
    let mut lines = 0usize;
    for logical in text.lines() {
        lines += 1;
        let mut current = String::new();
        for word in logical.split_whitespace() {
            let mark = current.len();
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
            if measure(&current) <= limit {
                continue;
            }
            current.truncate(mark);
            if !current.is_empty() {
                lines += 1;
                current.clear();
            }
            let word_w = measure(word);
            if word_w <= limit {
                current.push_str(word);
            } else {
                // A word wider than the line breaks across extra rows.
                lines += (word_w / limit).ceil() as usize - 1;
            }
        }
    }
    lines.max(1)
}

impl State {
    /// Identity of the open file's text for view-side caches: changes with the file, its edits
    /// and its reloads, cheap to compute for a large file.
    pub fn viewer_identity(&self) -> u64 {
        self.preview.viewer.as_ref().map_or(0, viewer_fingerprint)
    }

    /// The view reports the content and visible height it laid out for a scrollable page.
    pub fn report_scroll_extent(&self, region: ScrollRegion, content_h: f32, view_h: f32) {
        if !valid(content_h, view_h) {
            return;
        }
        match region {
            ScrollRegion::Settings => self.layout.extents.settings.set(Some((content_h, view_h))),
            ScrollRegion::Inbox => self.layout.extents.inbox.set(Some((content_h, view_h))),
            ScrollRegion::Tasks => self.layout.extents.tasks.set(Some((content_h, view_h))),
            ScrollRegion::PullRequest => {
                self.layout
                    .extents
                    .pull_request
                    .set(Some((content_h, view_h)));
            }
        }
    }

    /// The view starts a frame: no dialog body is on screen until one reports itself. A dialog
    /// that was not there in the previous frame starts at the top.
    pub fn begin_dialog_frame(&self) {
        if self.layout.extents.dialog.take().is_none() {
            self.layout.extents.dialog_scroll.set(0.0);
        }
    }

    /// The view reports the open dialog's body and returns how far it is scrolled.
    pub fn report_dialog_extent(&self, content_h: f32, view_h: f32) -> f32 {
        if !valid(content_h, view_h) {
            return 0.0;
        }
        self.layout.extents.dialog.set(Some((content_h, view_h)));
        let offset = self
            .layout
            .extents
            .dialog_scroll
            .get()
            .clamp(0.0, (content_h - view_h).max(0.0));
        self.layout.extents.dialog_scroll.set(offset);
        offset
    }

    /// The view reports a context menu taller than its room and the `(top, bottom)` of the
    /// keyboard's row in it. Returns how far the menu is scrolled: that row stays in view.
    pub fn report_menu_extent(
        &self,
        content_h: f32,
        view_h: f32,
        active: Option<(f32, f32)>,
    ) -> f32 {
        if !valid(content_h, view_h) {
            return 0.0;
        }
        let max = (content_h - view_h).max(0.0);
        self.layout
            .extents
            .menu
            .set((max > 0.0).then_some((content_h, view_h)));
        let mut offset = self.layout.extents.menu_scroll.get();
        if let Some((top, bottom)) = active {
            offset = offset.min(top).max(bottom - view_h);
        }
        let offset = offset.clamp(0.0, max);
        self.layout.extents.menu_scroll.set(offset);
        offset
    }

    /// Wheel with a tall context menu open. Returns whether it took the wheel.
    pub(crate) fn scroll_menu(&mut self, delta: f32) -> bool {
        let Some((content_h, view_h)) = self.layout.extents.menu.get() else {
            return false;
        };
        if self.frame.context_menu.is_none() {
            return false;
        }
        let offset = (self.layout.extents.menu_scroll.get() - delta).clamp(0.0, content_h - view_h);
        self.layout.extents.menu_scroll.set(offset);
        // The keyboard's row no longer holds the view where it was.
        self.frame.menu.levels = lumen_keymap::menu_nav::MenuLevels::default();
        true
    }

    /// Wheel over an open dialog whose body overflows. Returns whether it took the wheel.
    pub(crate) fn scroll_dialog(&mut self, delta: f32) -> bool {
        let Some((content_h, view_h)) = self.layout.extents.dialog.get() else {
            return false;
        };
        if content_h <= view_h {
            return false;
        }
        let offset =
            (self.layout.extents.dialog_scroll.get() - delta).clamp(0.0, content_h - view_h);
        self.layout.extents.dialog_scroll.set(offset);
        true
    }

    /// The view reports the open file's body: total scrollable height and the visible height.
    pub fn report_viewer_extent(&self, path: &str, content_h: f32, view_h: f32) {
        if !valid(content_h, view_h) || self.preview.viewer.as_ref().is_none_or(|v| v.path != path)
        {
            return;
        }
        let mut slot = self.layout.extents.viewer.borrow_mut();
        match slot.as_mut() {
            // Reported every frame: reuse the path allocation.
            Some((known, content, view)) => {
                path.clone_into(known);
                (*content, *view) = (content_h, view_h);
            }
            None => *slot = Some((path.to_owned(), content_h, view_h)),
        }
    }

    /// Last `(content_h, view_h)` the view reported for the open viewer file.
    pub(crate) fn viewer_reported_extent(&self) -> Option<(f32, f32)> {
        let viewer = self.preview.viewer.as_ref()?;
        let slot = self.layout.extents.viewer.borrow();
        slot.as_ref()
            .filter(|(path, _, _)| path == &viewer.path)
            .map(|(_, content, view)| (*content, *view))
    }

    /// Wrapped rows the source view lays out at `max_chars` per row, from the cached row index
    /// (rebuilt only when the file, the width or the edit revision changes). `extra_row` adds the
    /// empty caret row after a trailing line break.
    pub fn viewer_total_rows(&self, max_chars: usize, extra_row: bool) -> usize {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return 0;
        };
        let editor_rev =
            (self.code.edit_mode && self.code.editor.is_some()).then_some(self.code.tools.text_rev);
        let mut metrics = self.code.tools.metrics.borrow_mut();
        metrics.sync_viewer(
            viewer_fingerprint(viewer),
            editor_rev,
            &viewer.lines,
            max_chars.max(1),
        );
        let rows = if viewer.lines.is_empty() {
            0
        } else {
            let hidden: usize = self
                .viewer_folds(viewer.lines.len())
                .into_iter()
                .map(|(first, last)| {
                    metrics
                        .row_of_line(last + 1)
                        .saturating_sub(metrics.row_of_line(first))
                        .saturating_sub(1)
                })
                .sum();
            metrics.total_rows().saturating_sub(hidden)
        };
        rows + usize::from(extra_row)
    }

    /// Characters of the longest line of `lines`, the viewer's, from the line cache.
    pub fn viewer_widest_line(&self, lines: &lumen_core::textlines::TextLines) -> usize {
        self.code.tools.metrics.borrow_mut().widest_line(lines)
    }

    /// The comment and string state the viewer's line `line` starts in.
    pub fn viewer_carry(
        &self,
        syntax: Syntax,
        lines: &lumen_core::textlines::TextLines,
        line: usize,
    ) -> Carry {
        self.code
            .tools
            .metrics
            .borrow_mut()
            .carry_before(syntax, lines, line)
    }

    /// Closed folds clipped to the file's lines.
    fn viewer_folds(&self, line_count: usize) -> Vec<(usize, usize)> {
        if line_count == 0 {
            return Vec::new();
        }
        self.editor_folds()
            .into_iter()
            .filter(|(first, _)| *first < line_count)
            .map(|(first, last)| (first, last.min(line_count - 1)))
            .filter(|(first, last)| last > first)
            .collect()
    }

    /// Wrapped row where source line `line` (0-based) starts in the index synced by the last
    /// [`State::viewer_total_rows`] call (used by the scrollbar markers).
    pub fn viewer_row_for_line(&self, line: usize) -> usize {
        self.code.tools.metrics.borrow().row_of_line(line)
    }

    /// Scroll offset that puts source line `line` (0-based) at the top of the file view, from the
    /// wrapped-row index at the inspector's width: lines above it that wrap count every row.
    pub(super) fn viewer_scroll_for_line(&self, line: usize) -> f32 {
        let width = self.viewer_pane_width();
        self.viewer_total_rows(lumen_core::textfield::code::max_chars_for(width), false);
        let row = self.code.tools.metrics.borrow().row_of_line(line);
        row as f32 * self.editor_row_height()
    }

    /// The logical line owning wrapped `row` and the row that line starts on, from the index the
    /// last [`State::viewer_total_rows`] call synced. A row past the file lands on the empty
    /// caret row (`line == lines.len()`).
    pub fn viewer_line_at_row(&self, row: usize) -> (usize, usize) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return (0, 0);
        };
        let metrics = self.code.tools.metrics.borrow();
        let folds = if viewer.lines.is_empty() {
            Vec::new()
        } else {
            self.viewer_folds(viewer.lines.len())
        };
        let hidden: usize = folds
            .iter()
            .map(|&(first, last)| {
                metrics
                    .row_of_line(last + 1)
                    .saturating_sub(metrics.row_of_line(first))
                    .saturating_sub(1)
            })
            .sum();
        let indexed = if viewer.lines.is_empty() {
            0
        } else {
            metrics.total_rows().saturating_sub(hidden)
        };
        if row >= indexed {
            return (viewer.lines.len(), indexed);
        }
        let mut skipped = 0usize;
        for (first, last) in folds {
            let start = metrics.row_of_line(first).saturating_sub(skipped);
            if row < start {
                break;
            }
            if row == start {
                return (first, start);
            }
            skipped += metrics
                .row_of_line(last + 1)
                .saturating_sub(metrics.row_of_line(first))
                .saturating_sub(1);
        }
        let unfolded = row + skipped;
        let line = metrics.line_at_row(unfolded);
        (line, metrics.row_of_line(line).saturating_sub(skipped))
    }

    /// Visible height of the file body the view last reported, if it matches the open file.
    pub(crate) fn viewer_view_height(&self) -> Option<f32> {
        let viewer = self.preview.viewer.as_ref()?;
        let known = self.layout.extents.viewer.borrow();
        known
            .as_ref()
            .filter(|(path, _, _)| *path == viewer.path)
            .map(|(_, _, view)| *view)
    }

    /// Keys that scroll the focused file viewer by whole rows: Up/Down one row, PageUp/PageDown
    /// a screen less one row, Home/End the ends. `false` leaves the key to its other handlers.
    pub(crate) fn viewer_key_scroll(&mut self, key: &lumen_input::KeyInput) -> bool {
        use crate::types::{CenterTab, FocusArea};
        use lumen_input::KeyInput;
        if self.preview.viewer.is_none()
            || self.focus() != FocusArea::Viewer
            || self.code.edit_mode
            || self.chats.searching
            || matches!(self.center_tab(), CenterTab::Settings | CenterTab::Inbox)
        {
            return false;
        }
        if self.split_key_scroll(key) {
            return true;
        }
        let row = self.editor_row_height();
        let view_h = self
            .viewer_view_height()
            .unwrap_or_else(|| self.viewer_estimate().1);
        let page = ((view_h / row).floor() - 1.0).max(1.0) * row;
        let max = self.max_viewer_scroll();
        let next = match key {
            KeyInput::Up => self.preview.viewer_scroll - row,
            KeyInput::Down => self.preview.viewer_scroll + row,
            KeyInput::PageUp => self.preview.viewer_scroll - page,
            KeyInput::PageDown => self.preview.viewer_scroll + page,
            KeyInput::Home => 0.0,
            KeyInput::End => max,
            _ => return false,
        };
        self.preview.viewer_scroll = next.clamp(0.0, max);
        self.mark_dirty();
        true
    }

    /// Farthest the Settings page scrolls, in pixels.
    pub(super) fn max_settings_scroll(&self) -> f32 {
        if let Some((content, view)) = self.layout.extents.settings.get() {
            return (content - view).max(0.0);
        }
        let rows = self.ext.plugins.len()
            + self.automation.automations.items.len()
            + self.ws.projects.projects.len();
        let content = SETTINGS_BASE_CONTENT_H + rows as f32 * SETTINGS_ROW_H;
        (content - self.page_view_h()).max(0.0)
    }

    /// Preview lines an Inbox row will wrap to (at most two), from real glyph metrics.
    fn inbox_preview_lines(&self, body: &str, main_w: f32) -> usize {
        let body = body.trim();
        if body.is_empty() {
            return 0;
        }
        let content_w = layout::page_content_width(main_w);
        let text_w = (content_w - layout::INBOX_ROW_PAD * 2.0 - 16.0 - 6.0).max(40.0);
        measured_lines(body, 13.0, text_w).min(INBOX_MAX_PREVIEW_LINES)
    }

    /// Farthest the Inbox page scrolls, in `INBOX_SCROLL_STEP` steps.
    pub(super) fn max_inbox_scroll(&self) -> usize {
        if let Some((content, view)) = self.layout.extents.inbox.get()
            && !self.attention.inbox.is_empty()
        {
            return layout::scroll_steps(content, view, INBOX_SCROLL_STEP);
        }
        if self.attention.inbox.is_empty() {
            return 0;
        }
        let main_w = self.layout_widths().main;
        let content = layout::inbox_content_height(
            self.attention
                .inbox
                .iter()
                .map(|entry| self.inbox_preview_lines(&entry.body, main_w)),
        );
        layout::scroll_steps(content, self.page_view_h(), INBOX_SCROLL_STEP)
    }

    fn viewer_estimate(&self) -> (f32, f32) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return (0.0, 0.0);
        };
        let width = self.viewer_pane_width();
        let max_chars = (((width - 64.0) / (13.0 * 0.605)).max(16.0)) as usize;
        let notebook = self.viewer_notebook_lines();
        let markdown = self.preview.viewer_preview
            && !viewer.is_binary
            && (notebook.is_some()
                || viewer.path.to_lowercase().ends_with(".md")
                || viewer.path.to_lowercase().ends_with(".markdown"));
        let row_h = self.editor_row_height();
        let total_h = if markdown {
            let text = notebook.map_or_else(|| viewer.lines.join("\n"), |lines| lines.join("\n"));
            let blocks = lumen_core::markdown::parse_blocks(&text);
            blocks
                .iter()
                .map(|block| {
                    let plain = lumen_core::markdown::block_plain(block);
                    wrapped_lines(&plain, max_chars).max(1) as f32 * row_h + 10.0
                })
                .sum()
        } else {
            let rows: usize = viewer
                .lines
                .iter()
                .map(|line| line.chars().count().div_ceil(max_chars).max(1))
                .sum();
            let footer_h = if viewer.truncated {
                VIEWER_FOOTER_H
            } else {
                0.0
            };
            rows as f32 * row_h + footer_h
        };
        let view_h = (self.page_view_h() - VIEWER_CHROME_H - VIEWER_BODY_PAD).max(40.0);
        (total_h, view_h)
    }

    /// Upper bound for a scroll offset set before the view has laid the file out (restore, jump to
    /// line): the file's whole content height. The view clamps the drawn offset to the real range.
    pub(super) fn viewer_content_bound(&self) -> f32 {
        self.viewer_estimate().0
    }

    /// Farthest the file viewer scrolls: content beyond the visible window, in pixels.
    pub(super) fn max_viewer_scroll(&self) -> f32 {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return 0.0;
        };
        if let Some((path, content, view)) = self.layout.extents.viewer.borrow().as_ref()
            && *path == viewer.path
        {
            return (content - view).max(0.0);
        }
        let (total, view) = self.viewer_estimate();
        (total - view).max(0.0)
    }

    fn chat_estimate(&self, session: &Session) -> (f32, f32) {
        let widths = self.layout_widths();
        let chat_w = (widths.main - 10.0).clamp(160.0, CHAT_MAX_WIDTH);
        let chars_per_line = ((chat_w / CHAT_GLYPH_W) as usize).max(16);
        let mut total = CHAT_TRANSCRIPT_PAD_H;
        for msg in &session.messages {
            let lines = wrapped_lines(&msg.text, chars_per_line)
                + wrapped_lines(&msg.thought, chars_per_line);
            total += lines.max(1) as f32 * CHAT_LINE_H
                + msg.tools.len() as f32 * CHAT_TOOL_ROW_H
                + CHAT_MESSAGE_GAP;
        }
        let height = (self.page_view_h() - CHAT_COMPOSER_RESERVE_H).max(120.0);
        (total, (height - CHAT_TRANSCRIPT_PAD_H).max(80.0))
    }

    /// Farthest the transcript scrolls back from the newest message, in pixels. Uses the height the
    /// view measured for this session; estimates from line counts until the first frame.
    pub(super) fn max_chat_scroll(&self) -> f32 {
        let Some(session) = self.active_session() else {
            return 0.0;
        };
        // The last frame's measure: every wheel event follows a render of the visible transcript.
        let (total, view) = if self.transcript.transcript_last_view.get() > 0.0 {
            (
                self.transcript.transcript_last_total.get(),
                self.transcript.transcript_last_view.get(),
            )
        } else {
            self.chat_estimate(session)
        };
        (total - view).max(0.0)
    }
}

/// Identity of the open file's lines for the row index: the revision counter plus what the
/// callers that replace `lines` without bumping it still change (path, size, length, buffer
/// address and an excerpt of the text), so one file's rows are never read for another's.
fn viewer_fingerprint(viewer: &ViewerState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    viewer.rev.hash(&mut hasher);
    viewer.path.hash(&mut hasher);
    viewer.size.hash(&mut hasher);
    viewer.lines.len().hash(&mut hasher);
    (viewer.lines.joined().as_ptr() as usize).hash(&mut hasher);
    let step = (viewer.lines.len() / 32).max(1);
    for line in viewer.lines.iter().step_by(step) {
        line.len().hash(&mut hasher);
        line.as_bytes()[..line.len().min(64)].hash(&mut hasher);
    }
    hasher.finish()
}
