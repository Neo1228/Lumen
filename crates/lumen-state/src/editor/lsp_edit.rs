//! Applying what a language server asks for: a rename, a quick fix, `workspace/applyEdit`. The
//! edit is planned and written on a worker (it may touch many files, create, move or delete
//! them); the open buffer takes its part when the worker is done, if it did not change meanwhile.

use std::ops::Range;
use std::path::{Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};
use lumen_editor::lsp::Kind;
use lumen_editor::lsp::actions::{Command, parse_workspace_edit};
use lumen_editor::lsp::apply::{OpenBuffer, Plan, plan};
use serde_json::{Value, json};

use super::intel::line_col_of;
use crate::State;
use crate::status::StatusMessage;

/// What the worker returns: the plan that ran and what it changed on disk.
type Applied = Result<(Plan, Vec<(PathBuf, u8)>), String>;

/// One edit being applied.
pub(crate) struct ApplyJob {
    job: Job<Applied>,
    /// Revision of the buffer the plan was made against.
    rev: u64,
    label: String,
    /// The editor file when the plan was made.
    open: Option<PathBuf>,
    /// The `workspace/applyEdit` request to answer when done.
    reply: Option<Value>,
    /// A command to run once the edit is in (a code action has both).
    then: Option<Command>,
}

/// The smallest change turning `old` into `new`: the byte range of `old` to replace and what to
/// put there. Both ends are on character boundaries.
pub(crate) fn minimal_change(old: &str, new: &str) -> (Range<usize>, String) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let limit = old.len().min(new.len()) - start;
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(limit)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (
        start..old.len() - tail,
        new[start..new.len() - tail].to_owned(),
    )
}

impl State {
    /// Plan and apply a `WorkspaceEdit`. `reply` is the server's `workspace/applyEdit` request
    /// to answer; `then` a command to run afterwards. Errors are reported on the status line.
    pub(crate) fn lsp_apply_edit(
        &mut self,
        edit: &Value,
        label: &str,
        reply: Option<Value>,
        then: Option<Command>,
    ) {
        let refuse = |state: &mut Self, why: String| {
            if let (Some(id), Some(session)) = (reply.as_ref(), state.code.tools.lsp.as_mut()) {
                session.reply_apply_edit(id, false, Some(&why));
            }
            state.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.label_failed_why",
                &[
                    (
                        "label",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&label)),
                    ),
                    (
                        "why",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&why)),
                    ),
                ],
            ));
        };
        if self.code.tools.lsp_x.apply.is_some() {
            return refuse(
                self,
                crate::i18n::tr("state.msg.another_edit_is_still_being_applied"),
            );
        }
        let ops = match parse_workspace_edit(edit) {
            Ok(ops) if ops.is_empty() => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.label_nothing_to_change",
                    &[(
                        "label",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&label)),
                    )],
                ));
                if let (Some(id), Some(session)) = (reply.as_ref(), self.code.tools.lsp.as_mut()) {
                    session.reply_apply_edit(id, true, None);
                }
                return;
            }
            Ok(ops) => ops,
            Err(why) => return refuse(self, why),
        };
        let root = self.ws.cwd.clone();
        let encoding = self.code.tools.lsp_encoding;
        let open_path = self.editor_abs_path();
        let snapshot = self
            .code
            .editor
            .as_ref()
            .zip(open_path.clone())
            .map(|(editor, path)| (path, editor.text.clone(), editor.dirty));
        let job = Job::spawn(move || {
            let open = snapshot.as_ref().map(|(path, text, dirty)| OpenBuffer {
                path,
                text,
                dirty: *dirty,
            });
            let planned = plan(&ops, &root, encoding, open)?;
            let changes = planned.commit()?;
            Ok((planned, changes))
        });
        self.code.tools.lsp_x.apply = Some(ApplyJob {
            job,
            rev: self.rev_token(),
            label: label.to_owned(),
            open: open_path,
            reply,
            then,
        });
        self.code.tools.lsp_job = Some(crate::lsp::LspJob);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.label",
            &[(
                "label",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&label)),
            )],
        ));
    }

    /// Finish the edit when its worker is done. Returns whether something visible changed.
    pub(crate) fn poll_lsp_apply(&mut self) -> bool {
        let Some(pending) = self.code.tools.lsp_x.apply.as_ref() else {
            return false;
        };
        let outcome = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => outcome,
            JobPoll::Lost => Err(crate::i18n::tr(
                "state.msg.the_edit_worker_stopped_unexpectedly",
            )),
        };
        let Some(job) = self.code.tools.lsp_x.apply.take() else {
            return false;
        };
        let label = job.label.clone();
        let (reply_ok, failure) = match &outcome {
            Ok(_) => (true, None),
            Err(why) => (false, Some(why.clone())),
        };
        if let (Some(id), Some(session)) = (job.reply.as_ref(), self.code.tools.lsp.as_mut()) {
            session.reply_apply_edit(id, reply_ok, failure.as_deref());
        }
        match outcome {
            Err(why) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.label_failed_why",
                    &[
                        (
                            "label",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&label)),
                        ),
                        (
                            "why",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&why)),
                        ),
                    ],
                ))
            }
            Ok((planned, changes)) => self.finish_applied(&job, &planned, &changes),
        }
        if reply_ok && let Some(command) = job.then {
            self.lsp_execute_command(&command);
        }
        true
    }

    fn finish_applied(&mut self, job: &ApplyJob, planned: &Plan, changes: &[(PathBuf, u8)]) {
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.did_change_watched_files(changes);
        }
        let mut notes: Vec<String> = Vec::new();
        let open_now = self.editor_abs_path();
        // The open buffer takes its edits in memory, if it is the file it was and unchanged.
        if let Some(new_text) = planned.buffer_text() {
            if job.open == open_now && job.rev == self.rev_token() {
                self.apply_buffer_text(new_text);
            } else {
                notes.push(crate::i18n::tr(
                    "state.msg.the_open_file_changed_meanwhile_so_its_edits_were_not_applied",
                ));
            }
        }
        if let Some(path) = job.open.as_deref() {
            self.follow_open_file(planned, path, &mut notes);
        }
        if planned.operations > 0 {
            self.refresh_files();
        }
        let mut parts = Vec::new();
        if planned.edits > 0 {
            let files = planned.files.max(1);
            parts.push(crate::i18n::tr_with(
                "korean.msg.in_2",
                &[
                    ("edits", &planned.edits),
                    (
                        "edit_word",
                        &crate::i18n::tr_source(if planned.edits == 1 { "edit" } else { "edits" }),
                    ),
                    ("files", &files),
                    (
                        "file_word",
                        &crate::i18n::tr_source(if planned.files <= 1 { "file" } else { "files" }),
                    ),
                ],
            ));
        }
        if planned.operations > 0 {
            parts.push(crate::i18n::tr_with(
                "korean.msg.file",
                &[
                    ("count", &planned.operations),
                    (
                        "operation_word",
                        &crate::i18n::tr_source(if planned.operations == 1 {
                            "operation"
                        } else {
                            "operations"
                        }),
                    ),
                ],
            ));
        }
        let mut text = format!(
            "{}: {}",
            crate::i18n::tr_source(&job.label),
            parts.join(" · ")
        );
        if job.label == "Rename" && planned.operations == 0 {
            let files = planned.files.max(1);
            text = crate::i18n::tr_with(
                "korean.msg.renamed_in",
                &[
                    ("edits", &planned.edits),
                    (
                        "occurrence_word",
                        &crate::i18n::tr_source(if planned.edits == 1 {
                            "occurrence"
                        } else {
                            "occurrences"
                        }),
                    ),
                    ("files", &files),
                    (
                        "file_word",
                        &crate::i18n::tr_source(if planned.files <= 1 { "file" } else { "files" }),
                    ),
                ],
            );
        }
        if parts.is_empty() {
            text = crate::i18n::tr_args(
                "state.msg.label_nothing_changed",
                &[(
                    "label",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(job.label))),
                )],
            );
        }
        for note in notes {
            text.push_str(" · ");
            text.push_str(&note);
        }
        self.status = StatusMessage::info(text);
    }

    /// Put `new_text` in the open buffer with the smallest replacement, the caret kept in place.
    fn apply_buffer_text(&mut self, new_text: &str) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        if editor.text == new_text {
            return;
        }
        let caret = editor.cursor;
        let (range, with) = minimal_change(&editor.text, new_text);
        let end = range.end;
        let removed = range.len();
        let start = range.start;
        self.replace_range(range, &with);
        let moved = if caret <= start {
            caret
        } else if caret >= end {
            caret + with.len() - removed
        } else {
            start
        };
        self.set_caret(moved.min(new_text.len()));
    }

    /// The edit moved or deleted the file the editor shows.
    fn follow_open_file(&mut self, planned: &Plan, path: &Path, notes: &mut Vec<String>) {
        if let Some(now) = planned.renamed(path) {
            if planned.deletes(&now) {
                return;
            }
            if let Some(relative) = self.workspace_relative(&now) {
                let (line, character) = self
                    .code
                    .editor
                    .as_ref()
                    .map_or((0, 0), |e| line_col_u32(&e.text, e.cursor));
                self.code.tools.reenter_edit = self.code.edit_mode;
                self.code.tools.goto_after_open = Some((line, character));
                self.open_file(&relative);
                notes.push(crate::i18n::tr("state.msg.the_open_file_moved_with_it"));
            }
        } else if planned.deletes(path) {
            notes.push(crate::i18n::tr(
                "state.msg.the_open_file_was_deleted_the_buffer_is_still_open",
            ));
        }
    }

    /// `path` as a path under the workspace, for `open_file`.
    pub(crate) fn workspace_relative(&self, path: &Path) -> Option<String> {
        let root = lumen_common::paths::canonicalize(&self.ws.cwd).ok()?;
        let real = lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        real.strip_prefix(&root)
            .ok()
            .map(crate::util::relative_text)
    }

    /// Run a server command (`workspace/executeCommand`); the server may answer with edits.
    pub(crate) fn lsp_execute_command(&mut self, command: &Command) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let token = self.rev_token();
        let allowed = self.code.tools.lsp_caps.as_ref().is_none_or(|caps| {
            caps.commands.is_empty() || caps.commands.contains(&command.command)
        });
        if !allowed {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.the_language_server_does_not_offer_the_command_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(command.command))),
                )],
            ));
            return;
        }
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(
                Kind::ExecuteCommand,
                &path,
                0,
                json!({"command": command.command, "arguments": command.arguments}),
                token,
            );
        }
    }

    /// The server's own `workspace/applyEdit`.
    pub(crate) fn lsp_server_apply_edit(&mut self, id: Value, label: Option<String>, edit: &Value) {
        let label = label.unwrap_or_else(|| crate::i18n::tr("korean.msg.language_server_edit"));
        self.lsp_apply_edit(edit, &label, Some(id), None);
    }
}

fn line_col_u32(text: &str, offset: usize) -> (u32, u32) {
    let (line, col) = line_col_of(text, offset);
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(col).unwrap_or(u32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::minimal_change;

    #[test]
    fn the_smallest_change_keeps_the_common_head_and_tail_on_character_boundaries() {
        assert_eq!(minimal_change("abc", "abc"), (3..3, String::new()));
        assert_eq!(
            minimal_change("let old = 1;", "let new = 1;"),
            (4..7, "new".into())
        );
        assert_eq!(minimal_change("a\nb\n", "a\nX\nb\n"), (2..2, "X\n".into()));
        assert_eq!(minimal_change("", "text"), (0..0, "text".into()));
        // A multi-byte character that shares leading bytes is not cut in half.
        assert_eq!(minimal_change("é", "è"), (0..2, "è".into()));
        assert_eq!(minimal_change("a😀b", "a😁b"), (1..5, "😁".into()));
    }
}
