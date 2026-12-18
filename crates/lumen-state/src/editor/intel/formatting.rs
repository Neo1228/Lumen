//! Language-server formatting requests and the fallback to the external formatter.

use serde_json::{Value, json};

use lumen_editor::lsp::Kind;
use lumen_editor::lsp::apply_edits;
use lumen_editor::lsp::results::{TextEdit, parse_text_edit};

use super::model::{FORMAT_WAIT, FormatWait};
use crate::State;
use crate::status::StatusMessage;

impl State {
    // ---- formatting ----------------------------------------------------------------------------

    pub(crate) fn lsp_can_format(&self) -> bool {
        self.lsp_caps().is_some_and(|c| c.formatting)
    }

    /// `/lsp format`.
    pub(crate) fn lsp_format_command(&mut self) {
        if self.lsp_require("formatting", |c| c.formatting).is_some() {
            self.lsp_format(None);
        }
    }

    /// Ask the server to format; the answer (or the deadline) finishes a pending save.
    pub(crate) fn lsp_format(&mut self, save_after: Option<bool>) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let token = self.rev_token();
        let width = self.tools.indent.width(4);
        let options = json!({"tabSize": width, "insertSpaces": self.tools.indent != lumen_editor::indent::IndentStyle::Tabs});
        if let Some(session) = self.tools.lsp.as_mut() {
            session.request(Kind::Format, &path, 0, options, token);
        }
        self.tools.lsp_format_wait = Some(FormatWait {
            token,
            save_after,
            deadline: self.store.clock.now() + FORMAT_WAIT,
        });
        self.status = StatusMessage::info("Formatting…");
    }

    /// The server did not answer in time: carry on with the external formatter.
    pub(crate) fn poll_lsp_format_deadline(&mut self) -> bool {
        let Some(wait) = self.tools.lsp_format_wait else {
            return false;
        };
        if self.store.clock.now() < wait.deadline {
            return false;
        }
        self.tools.lsp_format_wait = None;
        if let Some(session) = self.tools.lsp.as_mut() {
            session.cancel_kind(Kind::Format);
        }
        self.status = StatusMessage::info(
            "The language server did not answer formatting · using the formatter command",
        );
        self.start_external_format(wait.save_after);
        true
    }

    pub(super) fn finish_lsp_format(&mut self, token: u64, value: &Value) {
        let Some(wait) = self.tools.lsp_format_wait.take() else {
            return;
        };
        if wait.token != token || token != self.rev_token() {
            self.status = StatusMessage::from(if wait.save_after.is_some() {
                "Save cancelled · buffer changed while formatting".to_owned()
            } else {
                "LSP format discarded · buffer changed".to_owned()
            });
            return;
        }
        let edits: Vec<TextEdit> = value
            .as_array()
            .map(|list| list.iter().filter_map(parse_text_edit).collect())
            .unwrap_or_default();
        if !edits.is_empty() {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            match apply_edits(&editor.text, &edits, self.tools.lsp_encoding) {
                Ok(new_text) if new_text != editor.text => {
                    let (len, caret) = (editor.text.len(), editor.cursor);
                    self.replace_range(0..len, &new_text);
                    self.set_caret(caret.min(new_text.len()));
                    self.status = StatusMessage::info("LSP formatted");
                }
                Ok(_) => self.status = StatusMessage::info("LSP already formatted"),
                Err(err) => {
                    self.status = StatusMessage::error(format!("LSP format failed: {err}"));
                    self.start_external_format(wait.save_after);
                    return;
                }
            }
        } else {
            self.status = StatusMessage::info("LSP already formatted");
        }
        if let Some(force) = wait.save_after {
            self.save_editor_now(force);
        }
    }
}
