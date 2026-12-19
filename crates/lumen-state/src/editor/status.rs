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

impl State {
    /// The picker currently open above the editor footer.
    pub fn editor_status_picker(&self) -> Option<EditorStatusPicker> {
        self.tools.status_picker
    }

    /// Encoding label of the open editor buffer (`UTF-8`, `UTF-16 LE`, ...).
    pub fn editor_encoding_label(&self) -> Option<&'static str> {
        self.editor.as_ref().map(|editor| editor.encoding.label())
    }

    /// Toggle one status picker; choosing the open one closes it.
    pub fn toggle_editor_status_picker(&mut self, picker: EditorStatusPicker) {
        self.tools.status_picker = if self.tools.status_picker == Some(picker) {
            None
        } else {
            Some(picker)
        };
    }

    /// Close the status picker bar.
    pub fn close_editor_status_picker(&mut self) {
        self.tools.status_picker = None;
    }

    /// Set the buffer's line ending; the next save writes it that way.
    pub fn editor_set_eol(&mut self, eol: Eol) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.eol = eol;
        editor.dirty = true;
        self.tools.status_picker = None;
        self.status = StatusMessage::info(format!(
            "Line ending set to {} (saved on next save)", // i18n-ignore
            eol.label()
        ));
    }

    /// Set the buffer's on-disk encoding; the next save writes it that way.
    pub fn editor_set_encoding(&mut self, encoding: Encoding) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.encoding = encoding;
        editor.dirty = true;
        self.tools.status_picker = None;
        self.status = StatusMessage::info(format!(
            "Encoding set to {} (saved on next save)", // i18n-ignore
            encoding.label()
        ));
    }

    /// Set the indentation style used for new edits in this buffer.
    pub fn editor_set_indent(&mut self, indent: IndentStyle) {
        self.tools.indent = indent;
        self.tools.status_picker = None;
        let label = match indent {
            IndentStyle::Tabs => "Tabs".to_owned(),
            IndentStyle::Spaces(n) => format!("Spaces: {n}"),
        };
        self.status = StatusMessage::info(format!("Indentation set to {label}")); // i18n-ignore
    }

    /// Options for the open picker: `(label, active)` pairs in display order.
    pub fn editor_status_picker_options(&self) -> Vec<(String, bool)> {
        let Some(picker) = self.tools.status_picker else {
            return Vec::new();
        };
        match picker {
            EditorStatusPicker::Eol => {
                let current = self.editor.as_ref().map(|editor| editor.eol);
                [Eol::Lf, Eol::Crlf, Eol::Cr]
                    .into_iter()
                    .map(|eol| (eol.label().to_owned(), current == Some(eol)))
                    .collect()
            }
            EditorStatusPicker::Encoding => {
                let current = self.editor.as_ref().map(|editor| editor.encoding);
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
                let current = self.tools.indent;
                [
                    IndentStyle::Tabs,
                    IndentStyle::Spaces(2),
                    IndentStyle::Spaces(4),
                    IndentStyle::Spaces(8),
                ]
                .into_iter()
                .map(|style| {
                    let label = match style {
                        IndentStyle::Tabs => "Tabs".to_owned(),
                        IndentStyle::Spaces(n) => format!("Spaces: {n}"),
                    };
                    (label, current == style)
                })
                .collect()
            }
        }
    }

    /// Choose option `index` of the open status picker.
    pub fn editor_status_picker_pick(&mut self, index: usize) {
        let Some(picker) = self.tools.status_picker else {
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
        state.cwd = dir.clone();
        let editor =
            lumen_editor::editor::load(&dir, "notes.rs", 1024 * 1024).expect("load notes file");
        state.editor = Some(editor);
        state.edit_mode = true;
        state.viewer = Some(ViewerState {
            rev: 0,
            path: "notes.rs".into(),
            is_binary: false,
            size: 29,
            lines: vec!["fn main() {".into(), "    let x = 1;".into(), "}".into()],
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
    fn pickers_change_eol_encoding_and_indent_and_close() {
        let (mut state, dir) = state_with_file();
        assert!(state.editor_status_picker().is_none());
        state.toggle_editor_status_picker(EditorStatusPicker::Eol);
        let options = state.editor_status_picker_options();
        assert_eq!(options.len(), 3);
        assert!(options[0].1, "LF is active");
        assert!(!options[1].1);
        state.editor_status_picker_pick(1);
        assert!(state.editor_status_picker().is_none());
        assert_eq!(
            state.editor.as_ref().map(|editor| editor.eol),
            Some(Eol::Crlf)
        );
        assert!(state.editor.as_ref().is_some_and(|editor| editor.dirty));
        // Selecting the open picker again closes it without changing the buffer.
        state.toggle_editor_status_picker(EditorStatusPicker::Encoding);
        state.toggle_editor_status_picker(EditorStatusPicker::Encoding);
        assert!(state.editor_status_picker().is_none());
        state.toggle_editor_status_picker(EditorStatusPicker::Encoding);
        let options = state.editor_status_picker_options();
        assert_eq!(options.len(), 4);
        assert!(options[0].1);
        state.editor_status_picker_pick(2);
        assert_eq!(
            state.editor.as_ref().map(|editor| editor.encoding),
            Some(Encoding::Utf16Le)
        );
        // Indent picker changes the buffer's indent style used by new edits.
        state.toggle_editor_status_picker(EditorStatusPicker::Indent);
        let options = state.editor_status_picker_options();
        assert!(options.len() >= 3);
        state.editor_status_picker_pick(2);
        assert_eq!(
            state.tools.indent,
            IndentStyle::Spaces(4),
            "third option is Spaces: 4"
        );
        state.close_editor_status_picker();
        assert!(state.editor_status_picker().is_none());
        let _ = std::fs::remove_dir_all(&dir);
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
