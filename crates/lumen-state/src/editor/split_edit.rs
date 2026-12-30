//! Editing through the split pane: a click in either pane puts the caret there. Both panes show
//! one shared buffer when they hold the same file; with two different files the clicked pane's
//! buffer becomes the editable one and each content keeps its side of the divider.

use lumen_core::textfield::boundary;

use crate::State;
use crate::types::FocusArea;

/// Row padding (10) plus the line-number column (40) in front of the split pane's text, as in
/// the primary pane.
const SPLIT_TEXT_INSET: f32 = 50.0;

impl State {
    /// Widths of the left and right panes for a split body `width` wide (divider excluded).
    pub fn split_pane_widths(&self, width: f32) -> (f32, f32) {
        let right = ((width - 1.0) / 2.0).floor().max(80.0);
        let left = (width - 1.0 - right).max(80.0);
        (left, right)
    }

    /// Whether the editable buffer sits in the right-hand pane of the open split.
    pub fn split_editor_on_right(&self) -> bool {
        self.code
            .tools
            .tabs
            .split
            .as_ref()
            .is_some_and(|split| split.editor_right)
    }

    /// Left offset of the editable pane inside the viewer (0 unless the split put it on the right).
    pub(super) fn editor_pane_dx(&self) -> f32 {
        if !self.split_editor_on_right() {
            return 0.0;
        }
        let (left, _) = self.split_pane_widths(self.viewer_pane().1);
        left + 1.0
    }

    /// Screen x where text starts in the split (non-editable) pane.
    fn split_text_left(&self) -> f32 {
        let (left, _) = self.split_pane_widths(self.viewer_pane().1);
        let dx = if self.split_editor_on_right() {
            0.0
        } else {
            left + 1.0
        };
        self.viewer_pane().0 + dx + SPLIT_TEXT_INSET
    }

    /// Caret (line, column) when `path` is the buffer being edited, for the split's caret mark.
    pub(super) fn split_caret_for(&self, path: &str) -> Option<(usize, usize)> {
        if !self.code.edit_mode {
            return None;
        }
        let editor = self
            .code
            .editor
            .as_ref()
            .filter(|editor| editor.path == path)?;
        let caret = boundary::floor(&editor.text, editor.cursor);
        let before = &editor.text[..caret];
        let line = before.matches('\n').count();
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        Some((line, before[start..].chars().count()))
    }

    /// Swap the split pane's buffer into the editable slot. `false` when both panes already hold
    /// the same file or the split buffer is not an open tab.
    fn swap_split_with_primary(&mut self) -> bool {
        let Some((split_path, split_scroll, sync, right)) =
            self.code.tools.tabs.split.as_ref().map(|split| {
                (
                    split.viewer.path.clone(),
                    split.scroll,
                    split.scroll_sync,
                    split.editor_right,
                )
            })
        else {
            return false;
        };
        let Some(prev_path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            return false;
        };
        if prev_path == split_path {
            return false;
        }
        let Some(index) = self.editor_tab_for_path(&split_path) else {
            return false;
        };
        let prev_scroll = self.preview.viewer_scroll;
        let shown_scroll = if sync { prev_scroll } else { split_scroll };
        self.switch_editor_tab(index);
        if self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str())
            != Some(split_path.as_str())
        {
            return false;
        }
        self.split_show_path(&prev_path);
        let max = self.max_viewer_scroll();
        self.preview.viewer_scroll = shown_scroll.clamp(0.0, max);
        if let Some(split) = self.code.tools.tabs.split.as_mut() {
            split.scroll = prev_scroll;
            split.focused = false;
            split.editor_right = !right;
        }
        true
    }

    /// Give the split pane the keyboard: its buffer becomes the editable one.
    pub fn activate_split_pane(&mut self) {
        if !self.swap_split_with_primary() {
            self.focus_split_pane();
        }
        self.set_focus(FocusArea::Viewer);
        self.mark_dirty();
    }

    /// A press on line `line` of the split pane: focus it and, while editing, put the caret under
    /// the pointer.
    pub fn split_line_press(&mut self, line: usize) {
        let rel = self.frame.pointer.0 - self.split_text_left();
        let font_size = self.app.settings_ui.prefs.editor_font_size();
        self.activate_split_pane();
        if !self.code.edit_mode {
            return;
        }
        let Some(offset) = self
            .code
            .editor
            .as_ref()
            .and_then(|editor| offset_in_line(&editor.text, line, rel, font_size))
        else {
            return;
        };
        self.edit_buffer(|field| field.move_to(offset, false));
    }

    /// While the split pane has the keyboard on the shared buffer, keep the caret row visible there.
    pub(super) fn split_follow_caret(&mut self) {
        let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            return;
        };
        let focused_same = self
            .code
            .tools
            .tabs
            .split
            .as_ref()
            .is_some_and(|split| split.focused && split.viewer.path == path);
        if !focused_same {
            return;
        }
        let Some((line, _)) = self.split_caret_for(&path) else {
            return;
        };
        let row = self.split_row_height();
        let max = self.max_split_scroll();
        let sync = self
            .code
            .tools
            .tabs
            .split
            .as_ref()
            .is_some_and(|split| split.scroll_sync);
        let Some(split) = self.code.tools.tabs.split.as_mut() else {
            return;
        };
        let view_h = split.view_h.get().max(row);
        let top = line as f32 * row;
        if sync {
            return;
        }
        if top < split.scroll {
            split.scroll = top.clamp(0.0, max);
        } else if top + row > split.scroll + view_h {
            split.scroll = (top + row - view_h).clamp(0.0, max);
        }
    }
}

/// Byte offset in `text` of the character under `rel` px from the start of line `line`'s text.
fn offset_in_line(text: &str, line: usize, rel: f32, font_size: f32) -> Option<usize> {
    let mut start = 0usize;
    for _ in 0..line {
        start += text[start..].find('\n').map(|at| at + 1)?;
    }
    let end = boundary::line_end(text, start);
    let row = text[start..end]
        .strip_suffix('\r')
        .unwrap_or(&text[start..end]);
    let mut best = 0usize;
    let mut prev_w = 0.0_f32;
    for (at, ch) in row.char_indices() {
        let next = at + ch.len_utf8();
        let w = lumen_input::measure_text(&row[at..next], font_size, true, false);
        if rel < prev_w + w / 2.0 {
            break;
        }
        prev_w += w;
        best = next;
    }
    Some(boundary::floor(text, start + best))
}

#[cfg(test)]
mod tests {
    use super::offset_in_line;

    #[test]
    fn click_offset_lands_on_the_right_line_and_clamps() {
        let text = "alpha\nbeta\n\ngamma";
        let cases = [
            (0, -10.0, Some(0)),
            (0, 10_000.0, Some(5)),
            (1, 10_000.0, Some(10)),
            (2, 3.0, Some(11)),
            (3, 10_000.0, Some(text.len())),
            (4, 0.0, None),
        ];
        for (line, rel, want) in cases {
            assert_eq!(
                offset_in_line(text, line, rel, 13.0),
                want,
                "line {line} rel {rel}"
            );
        }
    }
}
