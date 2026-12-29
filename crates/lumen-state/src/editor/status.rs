//! Encoding, line ending and indentation pickers opened from the editor status segments.

use lumen_editor::editor::{Encoding, Eol};
use lumen_editor::indent::IndentStyle;

use crate::State;
use crate::status::StatusMessage;

/// Which status-segment picker is open above the footer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorStatusPicker {
    Eol,
    Encoding,
    Indent,
}

/// The footer's and the picker's words for an indentation style.
pub(super) fn indent_label(style: IndentStyle) -> String {
    match style {
        IndentStyle::Tabs => crate::i18n::tr("editor_files.indent_tabs"),
        IndentStyle::Spaces(n) => crate::i18n::tr_args(
            "editor_files.indent_spaces",
            &[("n", crate::i18n::Arg::Str(&n.to_string()))],
        ),
    }
}

impl State {
    /// The picker currently open above the editor footer.
    pub fn editor_status_picker(&self) -> Option<EditorStatusPicker> {
        self.code.tools.status_picker
    }

    /// Encoding label of the open editor buffer (`UTF-8`, `UTF-16 LE`, ...).
    pub fn editor_encoding_label(&self) -> Option<&'static str> {
        self.code
            .editor
            .as_ref()
            .map(|editor| editor.encoding.label())
    }

    /// Toggle one status picker; choosing the open one closes it.
    pub fn toggle_editor_status_picker(&mut self, picker: EditorStatusPicker) {
        self.code.tools.status_picker = if self.code.tools.status_picker == Some(picker) {
            None
        } else {
            Some(picker)
        };
    }

    /// Close the status picker bar.
    pub fn close_editor_status_picker(&mut self) {
        self.code.tools.status_picker = None;
    }

    /// Set the buffer's line ending; the next save writes it that way.
    pub fn editor_set_eol(&mut self, eol: Eol) {
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        editor.eol = eol;
        editor.dirty = true;
        self.code.tools.status_picker = None;
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "korean.msg.line_ending_set_to_saved_on_next_save",
            &[(
                "a1",
                &(
                    // i18n-ignore
                    eol.label()
                ),
            )],
        ));
    }

    /// Set the buffer's on-disk encoding; the next save writes it that way.
    pub fn editor_set_encoding(&mut self, encoding: Encoding) {
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        editor.encoding = encoding;
        editor.dirty = true;
        self.code.tools.status_picker = None;
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "korean.msg.encoding_set_to_saved_on_next_save",
            &[(
                "a1",
                &(
                    // i18n-ignore
                    encoding.label()
                ),
            )],
        ));
    }

    /// Set the indentation style used for new edits in this buffer.
    pub fn editor_set_indent(&mut self, indent: IndentStyle) {
        self.code.tools.indent = indent;
        self.code.tools.status_picker = None;
        let label = indent_label(indent);
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "korean.msg.indentation_set_to",
            &[("label", &label)],
        )); // i18n-ignore
    }

    /// Options for the open picker: `(label, active)` pairs in display order.
    pub fn editor_status_picker_options(&self) -> Vec<(String, bool)> {
        let Some(picker) = self.code.tools.status_picker else {
            return Vec::new();
        };
        match picker {
            EditorStatusPicker::Eol => {
                let current = self.code.editor.as_ref().map(|editor| editor.eol);
                [Eol::Lf, Eol::Crlf, Eol::Cr]
                    .into_iter()
                    .map(|eol| (eol.label().to_owned(), current == Some(eol)))
                    .collect()
            }
            EditorStatusPicker::Encoding => {
                let current = self.code.editor.as_ref().map(|editor| editor.encoding);
                [
                    Encoding::Utf8,
                    Encoding::Utf8Bom,
                    Encoding::Utf16Le,
                    Encoding::Utf16Be,
                ]
                .into_iter()
                .map(|encoding| (encoding.label().to_owned(), current == Some(encoding)))
                .collect()
            }
            EditorStatusPicker::Indent => {
                let current = self.code.tools.indent;
                [
                    IndentStyle::Tabs,
                    IndentStyle::Spaces(2),
                    IndentStyle::Spaces(4),
                    IndentStyle::Spaces(8),
                ]
                .into_iter()
                .map(|style| {
                    let label = indent_label(style);
                    (label, current == style)
                })
                .collect()
            }
        }
    }

    /// Choose option `index` of the open status picker.
    pub fn editor_status_picker_pick(&mut self, index: usize) {
        let Some(picker) = self.code.tools.status_picker else {
            return;
        };
        match picker {
            EditorStatusPicker::Eol => match index {
                0 => self.editor_set_eol(Eol::Lf),
                1 => self.editor_set_eol(Eol::Crlf),
                2 => self.editor_set_eol(Eol::Cr),
                _ => {}
            },
            EditorStatusPicker::Encoding => match index {
                0 => self.editor_set_encoding(Encoding::Utf8),
                1 => self.editor_set_encoding(Encoding::Utf8Bom),
                2 => self.editor_set_encoding(Encoding::Utf16Le),
                3 => self.editor_set_encoding(Encoding::Utf16Be),
                _ => {}
            },
            EditorStatusPicker::Indent => match index {
                0 => self.editor_set_indent(IndentStyle::Tabs),
                1 => self.editor_set_indent(IndentStyle::Spaces(2)),
                2 => self.editor_set_indent(IndentStyle::Spaces(4)),
                3 => self.editor_set_indent(IndentStyle::Spaces(8)),
                _ => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ViewerState;

    fn state_with_file() -> (State, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "lumen-editor-status-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("notes.rs");
        std::fs::write(&path, "fn main() {\n    let x = 1;\n}\n").ok();
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.ws.cwd = dir.clone();
        let editor =
            lumen_editor::editor::load(&dir, "notes.rs", 1024 * 1024).expect("load notes file");
        state.code.editor = Some(editor);
        state.code.edit_mode = true;
        state.preview.viewer = Some(ViewerState {
            rev: 0,
            path: "notes.rs".into(),
            is_binary: false,
            size: 29,
            lines: std::sync::Arc::new(vec![
                "fn main() {".into(),
                "    let x = 1;".into(),
                "}".into(),
            ]),
            image_png: None,
            encoding: Some("UTF-8"),
            eol: Some("LF"),
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        (state, dir)
    }

    #[test]
    fn chosen_eol_and_encoding_are_written_on_save() {
        let (mut state, dir) = state_with_file();
        state.editor_set_eol(Eol::Crlf);
        state.editor_set_encoding(Encoding::Utf16Le);
        state.save_editor_now(false);
        let bytes = std::fs::read(dir.join("notes.rs")).expect("saved file");
        assert_eq!(&bytes[..2], &[0xFF, 0xFE], "UTF-16 LE BOM");
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16(&units).expect("utf16");
        assert_eq!(text, "fn main() {\r\n    let x = 1;\r\n}\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
