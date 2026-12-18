//! Formatter jobs: run off the UI thread, applied only while the buffer is unchanged.

use std::path::{Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};

use super::*;
use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;

impl State {
    /// Start formatting the editor buffer on a worker thread. The result is applied by
    /// `poll_format_job` once it arrives, and only if the buffer is unchanged by then.
    pub(crate) fn format_editor_buffer(&mut self) {
        self.start_format_job(None);
    }

    pub(super) fn start_format_job(&mut self, save_after: Option<bool>) {
        if self.lsp_can_format() {
            self.lsp_format(save_after);
            return;
        }
        self.start_external_format(save_after);
    }

    /// The formatter command (rustfmt, prettier, ...) on a worker thread.
    pub(crate) fn start_external_format(&mut self, save_after: Option<bool>) {
        let Some(editor) = self.editor.as_ref() else {
            self.status = StatusMessage::info("Nothing to format");
            return;
        };
        if self.tools.format_job.is_some() {
            self.status = StatusMessage::info("Formatting…");
            return;
        }
        let path = editor.path.clone();
        let text = editor.text.clone();
        let full = if Path::new(&path).is_absolute() {
            PathBuf::from(&path)
        } else {
            self.cwd.join(&path)
        };
        let runner = self.tools.format_runner;
        let timeout = self.tools.tool_timeout;
        let snapshot = text.clone();
        self.status = StatusMessage::info("Formatting…");
        self.tools.format_job = Some(FormatJob {
            job: Job::spawn(move || runner(&full, &snapshot, timeout)),
            path,
            text,
            save_after,
        });
    }

    pub(crate) fn poll_format_job(&mut self) -> bool {
        let Some(pending) = self.tools.format_job.as_ref() else {
            return false;
        };
        let result = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(result) => result,
            JobPoll::Lost => Err("formatter stopped unexpectedly".into()),
        };
        let Some(done) = self.tools.format_job.take() else {
            return false;
        };
        let current = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == done.path && editor.text == done.text);
        if !current {
            self.status = StatusMessage::info(if done.save_after.is_some() {
                "Save cancelled · buffer changed while formatting".to_owned()
            } else if self.editor.is_some() {
                "Format discarded · buffer changed".to_owned()
            } else {
                "Format discarded · editor closed".to_owned()
            });
            return true;
        }
        match result {
            Ok(Some(formatted)) => {
                self.apply_formatted_text(&formatted, "Formatted", "Already formatted");
            }
            Ok(None) => {
                self.status =
                    StatusMessage::error(format!("No formatter configured for {}", done.path))
            }
            Err(err) => {
                self.status = StatusMessage::info(if done.save_after.is_some() {
                    format!("Format failed; save aborted: {err}")
                } else {
                    format!("Format failed: {err}")
                });
                return true;
            }
        }
        if let Some(force) = done.save_after {
            self.save_editor_now(force);
        }
        true
    }

    /// Replace the editor buffer with formatter output and refresh the viewer and LSP.
    pub(crate) fn apply_formatted_text(
        &mut self,
        formatted: &str,
        changed_verb: &str,
        same_verb: &str,
    ) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let path = editor.path.clone();
        if formatted == editor.text.as_str() {
            self.status = StatusMessage::info(format!("{same_verb} {}", path_label(&path)));
            return;
        }
        // One undoable step, so Cmd+Z brings the unformatted text back.
        self.edit_buffer(|field| field.replace_all(formatted));
        self.status = StatusMessage::info(format!("{changed_verb} {}", path_label(&path)));
    }
}
