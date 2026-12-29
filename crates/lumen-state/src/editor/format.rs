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
        self.code.tools.typed_before_format = self
            .code
            .editor
            .as_ref()
            .filter(|_| save_after.is_some())
            .map(|editor| (editor.path.clone(), editor.text.clone()));
        if self.lsp_can_format() {
            self.lsp_format(save_after);
            return;
        }
        self.start_external_format(save_after);
    }

    /// The formatter command (rustfmt, prettier, ...) on a worker thread.
    pub(crate) fn start_external_format(&mut self, save_after: Option<bool>) {
        let Some(editor) = self.code.editor.as_ref() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_format"));
            return;
        };
        if self.code.tools.format_job.is_some() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.formatting"));
            return;
        }
        let path = editor.path.clone();
        let text = editor.text.clone();
        let full = if Path::new(&path).is_absolute() {
            PathBuf::from(&path)
        } else {
            self.ws.cwd.join(&path)
        };
        let runner = self.code.tools.format_runner;
        let timeout = self.code.tools.tool_timeout;
        let snapshot = text.clone();
        let configured = self.configured_formatter(&path);
        let cwd = self.ws.cwd.clone();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.formatting"));
        let job = if let Some(command) = configured {
            Job::spawn(move || {
                lumen_editor::editor_tools::format_with_command(
                    &command, &full, &cwd, &snapshot, timeout,
                )
            })
        } else {
            Job::spawn(move || runner(&full, &snapshot, timeout))
        };
        self.code.tools.format_job = Some(FormatJob {
            job,
            path,
            text,
            save_after,
        });
    }

    /// Configured external formatter for `path`: extension first, then common language aliases.
    pub(crate) fn configured_formatter(&self, path: &str) -> Option<String> {
        let ext = Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())?
            .to_ascii_lowercase();
        let formatters = &self.app.settings_ui.prefs.editor_formatters;
        if let Some(command) = formatters
            .get(&ext)
            .filter(|command| !command.trim().is_empty())
        {
            return Some(command.clone());
        }
        let alias = match ext.as_str() {
            "py" | "pyi" => Some("python"),
            "js" | "mjs" | "cjs" | "jsx" => Some("javascript"),
            "ts" | "tsx" => Some("typescript"),
            "rs" => Some("rust"),
            "go" => Some("golang"),
            "md" | "markdown" => Some("markdown"),
            "sh" | "bash" | "zsh" => Some("shell"),
            "yml" | "yaml" => Some("yaml"),
            "rb" => Some("ruby"),
            "kt" => Some("kotlin"),
            "cs" => Some("csharp"),
            "cpp" | "cc" | "cxx" | "h" | "hpp" => Some("cpp"),
            _ => None,
        }?;
        formatters
            .get(alias)
            .filter(|command| !command.trim().is_empty())
            .cloned()
    }

    pub(crate) fn poll_format_job(&mut self) -> bool {
        let Some(pending) = self.code.tools.format_job.as_ref() else {
            return false;
        };
        let result = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(result) => result,
            JobPoll::Lost => Err(crate::i18n::tr("korean.msg.formatter_stopped_unexpectedly")),
        };
        let Some(done) = self.code.tools.format_job.take() else {
            return false;
        };
        let current = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == done.path && editor.text == done.text);
        if !current {
            self.status = StatusMessage::info(if done.save_after.is_some() {
                crate::i18n::tr("state.msg.save_cancelled_buffer_changed_while_formatting")
            } else if self.code.editor.is_some() {
                crate::i18n::tr("state.msg.format_discarded_buffer_changed")
            } else {
                crate::i18n::tr("state.msg.format_discarded_editor_closed")
            });
            return true;
        }
        match result {
            Ok(Some(formatted)) => {
                self.apply_formatted_text(&formatted, "Formatted", "Already formatted");
            }
            Ok(None) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.no_formatter_configured_for_arg0",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(done.path))),
                    )],
                ))
            }
            Err(err) => {
                self.status = StatusMessage::info(if done.save_after.is_some() {
                    crate::i18n::tr_args(
                        "state.msg.format_failed_save_aborted_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    )
                } else {
                    crate::i18n::tr_args(
                        "state.msg.format_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    )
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
        let changed_verb = &crate::i18n::tr_source(changed_verb);
        let same_verb = &crate::i18n::tr_source(same_verb);
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        let path = editor.path.clone();
        if formatted == editor.text.as_str() {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.same_verb_arg0",
                &[
                    (
                        "same_verb",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&same_verb)),
                    ),
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path_label(&path)))),
                    ),
                ],
            ));
            return;
        }
        // One undoable step, so Cmd+Z brings the unformatted text back.
        self.edit_buffer(|field| field.replace_all(formatted));
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.changed_verb_arg0",
            &[
                (
                    "changed_verb",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&changed_verb)),
                ),
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path_label(&path)))),
                ),
            ],
        ));
    }
}
