//! Mouse in the editor viewer: click, shift-click, drag.

use lumen_core::textfield::boundary;

use crate::State;
use crate::types::FocusArea;

impl State {
    // ---- pointer ------------------------------------------------------------------------------

    /// Byte offset for a click on an editor row. `key` is `edit.<line>.<first char>.<end char>`
    /// (the row's character range within its line), `x` the pointer x.
    pub(super) fn editor_offset_at(&self, key: &str, x: f32) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        let mut parts = key.strip_prefix("edit.")?.split('.');
        let line: usize = parts.next()?.parse().ok()?;
        let first: usize = parts.next()?.parse().ok()?;
        let last: usize = parts.next()?.parse().ok()?;
        let text = &editor.text;
        let mut start = 0usize;
        for _ in 0..line {
            start += text[start..].find('\n').map(|at| at + 1)?;
        }
        let end = boundary::line_end(text, start);
        let row = &text[start..end];
        let chars: Vec<(usize, char)> = row.char_indices().collect();
        let first = first.min(chars.len());
        let last = last.clamp(first, chars.len());
        let left = self.inspector_text_left();
        let font_size = self.app.settings_ui.prefs.editor_font_size();
        let mut best = first;
        let mut prev_w = 0.0_f32;
        let first_byte = chars.get(first).map_or(row.len(), |(at, _)| *at);
        for col in first..last {
            let end_byte = chars.get(col + 1).map_or(row.len(), |(at, _)| *at);
            let w = lumen_input::measure_text(&row[first_byte..end_byte], font_size, true, false);
            if x - left < (prev_w + w) / 2.0 {
                break;
            }
            prev_w = w;
            best = col + 1;
        }
        let byte = chars.get(best).map_or(row.len(), |(at, _)| *at);
        Some(boundary::floor(text, start + byte))
    }

    /// Left edge of editor code text: inspector x, 10 px row padding, 40 px line numbers.
    pub(super) fn inspector_text_left(&self) -> f32 {
        self.viewer_pane().0 + self.editor_pane_dx() + 50.0
    }

    /// A press on an editor row. `true` when it placed the caret.
    pub(crate) fn editor_pointer_down(&mut self, key: &str, x: f32, shift: bool) -> bool {
        if !self.code.edit_mode || !key.starts_with("edit.") {
            return false;
        }
        if let Some(line) = key.strip_prefix("edit.gutter.") {
            if let Ok(line) = line.parse::<usize>() {
                self.set_focus(FocusArea::Viewer);
                self.toggle_breakpoint(line);
            }
            return true;
        }
        let Some(offset) = self.editor_offset_at(key, x) else {
            return false;
        };
        let clicks = self.composer.fields.register_click(x, 0.0);
        self.set_focus(FocusArea::Viewer);
        let alt = std::mem::take(&mut self.code.tools.alt_click);
        if alt && shift {
            self.multi_start_box_selection(offset);
            self.composer.fields.drag = Some(crate::composer_field::FieldDrag::Editor);
            return true;
        }
        if alt {
            self.multi_add_cursor_at(offset);
            return true;
        }
        self.clear_box_selection();
        if std::mem::take(&mut self.code.tools.cmd_click) {
            // Cmd+click: put the caret there and go to its definition.
            self.set_caret(offset);
            self.lsp_definition_at(offset);
            return true;
        }
        self.edit_buffer(|field| match clicks {
            2 => {
                let text = field.text();
                let start = boundary::word_left(text, boundary::next(text, offset));
                let end = boundary::word_right(text, start);
                field.select(start.min(offset)..end.max(offset));
            }
            3 => {
                let text = field.text();
                let start = boundary::line_start(text, offset);
                let next = boundary::line_end(text, offset);
                field.select(start..next);
            }
            _ => field.move_to(offset, shift),
        });
        self.composer.fields.drag =
            (clicks == 1).then_some(crate::composer_field::FieldDrag::Editor);
        true
    }

    /// Drag-extend the editor selection to the hovered row. `true` when it changed.
    pub(crate) fn editor_pointer_drag(&mut self, x: f32) -> bool {
        if self.composer.fields.drag != Some(crate::composer_field::FieldDrag::Editor) {
            return false;
        }
        let Some(key) = self
            .frame
            .hovered
            .clone()
            .filter(|key| key.starts_with("edit."))
        else {
            return false;
        };
        let Some(offset) = self.editor_offset_at(&key, x) else {
            return false;
        };
        if self.code.tools.multi.block.is_some() {
            return self.multi_extend_box_selection(offset);
        }
        let before = self.code.editor.as_ref().map(|e| (e.cursor, e.anchor));
        self.edit_buffer(|field| field.move_to(offset, true));
        before != self.code.editor.as_ref().map(|e| (e.cursor, e.anchor))
    }
}
