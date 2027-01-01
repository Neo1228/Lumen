//! Formatter jobs: run off the UI thread, applied only while the buffer is unchanged.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};
use lumen_editor::editor::DISK_CHANGED;

use super::*;
use crate::State;
use crate::files::path_label;
use crate::notify::ToastKind;
use crate::status::StatusMessage;
use crate::tool_trust::ToolThen;

/// Two save requests become one; a forced one stays forced.
fn either(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    a.into_iter().chain(b).reduce(|a, b| a || b)
}

impl State {
    /// Start formatting the editor buffer on a worker thread. The result is applied by
    /// `poll_format_job` once it arrives, and only if the buffer is unchanged by then.
    pub(crate) fn format_editor_buffer(&mut self) {
        self.start_format_job(None);
    }

    pub(super) fn start_format_job(&mut self, save_after: Option<bool>) {
        let save_after = match self.editor_abs_path() {
            Some(target) => match self.join_format(&target, save_after) {
                ControlFlow::Break(()) => return,
                ControlFlow::Continue(save_after) => save_after,
            },
            None => save_after,
        };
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

    /// A format of this very text is already running: hand it the save. One for an older text or
    /// another file is superseded, and its save is carried over or written out unformatted.
    fn join_format(
        &mut self,
        target: &Path,
        save_after: Option<bool>,
    ) -> ControlFlow<(), Option<bool>> {
        let token = self.rev_token();
        let text = self.code.editor.as_ref().map(|editor| &editor.text);
        let tools = &mut self.code.tools;
        let waiting = tools
            .lsp_format_wait
            .as_mut()
            .filter(|wait| wait.target == target && wait.token == token)
            .map(|wait| &mut wait.save_after);
        let running = tools
            .format_job
            .as_mut()
            .filter(|job| job.target == target && text == Some(&job.text))
            .map(|job| &mut job.save_after);
        if let Some(pending) = waiting.or(running) {
            *pending = either(*pending, save_after);
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.formatting"));
            return ControlFlow::Break(());
        }
        let superseded = tools
            .lsp_format_wait
            .take()
            .map(|wait| (wait.target, wait.save_after))
            .or_else(|| {
                let job = tools.format_job.take()?;
                Some((job.target, job.save_after))
            });
        ControlFlow::Continue(match superseded {
            Some((old, earlier)) if old == target => either(earlier, save_after),
            Some((old, Some(force))) => {
                self.save_unformatted(&old, force);
                save_after
            }
            _ => save_after,
        })
    }

    /// The language server is going away: a save waiting on it happens now, unformatted.
    pub(crate) fn drop_format_wait(&mut self) {
        if let Some(wait) = self.code.tools.lsp_format_wait.take()
            && let Some(force) = wait.save_after
        {
            self.save_unformatted(&wait.target, force);
        }
    }

    /// Write the buffer of `target` (in front or resting in a tab) without formatting it, and
    /// say so. A buffer that no longer exists had nothing left to lose.
    pub(crate) fn save_unformatted(&mut self, target: &Path, force: bool) {
        if self.editor_abs_path().as_deref() == Some(target) {
            self.save_editor_now(force);
            if self.editor_save_in_flight()
                || self
                    .code
                    .editor
                    .as_ref()
                    .is_some_and(|editor| !editor.dirty)
            {
                self.report_saved_unformatted(target);
            }
            return;
        }
        let cwd = self.ws.cwd.clone();
        let Some(editor) = self
            .code
            .tools
            .tabs
            .slots
            .iter_mut()
            .filter_map(|slot| slot.payload.as_mut())
            .filter_map(|payload| payload.editor.as_mut())
            .find(|editor| editor.dirty && cwd.join(&editor.path) == target)
        else {
            return;
        };
        let result = if force {
            editor.force_save(&cwd)
        } else {
            editor.save(&cwd)
        };
        match result {
            Ok(()) => {
                let path = editor.path.clone();
                self.remote_after_save(&path);
                self.report_saved_unformatted(target);
            }
            Err(err) => {
                if err == DISK_CHANGED {
                    editor.mark_conflict();
                }
                let message = lumen_i18n::tr_args(
                    "state.msg.save_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                );
                self.push_toast(
                    ToastKind::Error,
                    &message,
                    &target.display().to_string(),
                    "",
                    None,
                );
                self.status = StatusMessage::error(message);
            }
        }
    }

    fn report_saved_unformatted(&mut self, target: &Path) {
        let title = lumen_i18n::tr("editor_files.format.saved_unformatted");
        let file = path_label(&target.display().to_string());
        self.push_toast(ToastKind::Error, &title, &file, "", None);
        self.status = StatusMessage::error(title);
    }

    /// The formatter command (rustfmt, prettier, ...) on a worker thread.
    pub(crate) fn start_external_format(&mut self, save_after: Option<bool>) {
        let Some(editor) = self.code.editor.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_format"));
            return;
        };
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
        let tools = self.tools();
        let program = configured
            .as_deref()
            .and_then(lumen_editor::editor_tools::formatter_program);
        if let Some(program) = program
            && !self.tool_may_start(Path::new(&program), ToolThen::Again)
        {
            // The buffer is saved as it is: an untrusted formatter must not lose the edit.
            if let Some(force) = save_after
                && let Some(target) = self.editor_abs_path()
            {
                self.save_unformatted(&target, force);
            }
            return;
        }
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.formatting"));
        let job = if let Some(command) = configured {
            Job::spawn(move || {
                lumen_editor::editor_tools::format_with_command(
                    &tools, &command, &full, &cwd, &snapshot, timeout,
                )
            })
        } else {
            Job::spawn(move || runner(&tools, &full, &snapshot, timeout))
        };
        let Some(target) = self.editor_abs_path() else {
            return;
        };
        self.code.tools.format_job = Some(FormatJob {
            job,
            path,
            target,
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
            JobPoll::Lost => Err(lumen_i18n::tr("korean.msg.formatter_stopped_unexpectedly")),
        };
        let Some(done) = self.code.tools.format_job.take() else {
            return false;
        };
        let in_front = self.editor_abs_path().as_ref() == Some(&done.target);
        if !in_front && let Some(force) = done.save_after {
            self.save_unformatted(&done.target, force);
            return true;
        }
        let current = in_front
            && self
                .code
                .editor
                .as_ref()
                .is_some_and(|editor| editor.text == done.text);
        if !current {
            self.status = if done.save_after.is_some() {
                StatusMessage::error(lumen_i18n::tr(
                    "state.msg.save_cancelled_buffer_changed_while_formatting",
                ))
            } else if self.code.editor.is_some() {
                StatusMessage::info(lumen_i18n::tr("state.msg.format_discarded_buffer_changed"))
            } else {
                StatusMessage::info(lumen_i18n::tr("state.msg.format_discarded_editor_closed"))
            };
            return true;
        }
        match result {
            Ok(Some(formatted)) => {
                self.apply_formatted_text(&formatted, "Formatted", "Already formatted");
            }
            Ok(None) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.no_formatter_configured_for_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(done.path))),
                    )],
                ))
            }
            Err(err) => {
                self.status = StatusMessage::error(if done.save_after.is_some() {
                    lumen_i18n::tr_args(
                        "state.msg.format_failed_save_aborted_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    )
                } else {
                    lumen_i18n::tr_args(
                        "state.msg.format_failed_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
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
        let changed_verb = &lumen_i18n::tr_source(changed_verb);
        let same_verb = &lumen_i18n::tr_source(same_verb);
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        let path = editor.path.clone();
        if formatted == editor.text.as_str() {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.same_verb_arg0",
                &[
                    (
                        "same_verb",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&same_verb)),
                    ),
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&path)))),
                    ),
                ],
            ));
            return;
        }
        // One undoable step, so Cmd+Z brings the unformatted text back.
        self.edit_buffer(|field| field.replace_all(formatted));
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.changed_verb_arg0",
            &[
                (
                    "changed_verb",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&changed_verb)),
                ),
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path_label(&path)))),
                ),
            ],
        ));
    }
}
