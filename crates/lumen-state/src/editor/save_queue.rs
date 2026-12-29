//! Saves of large buffers run on a worker thread, one per file at a time. The worker checks the
//! disk baseline and writes atomically; the result lands back on the buffer it was taken from,
//! and text typed meanwhile stays dirty.

use lumen_core::jobs::{Job, JobPoll};
use lumen_editor::editor::{DISK_CHANGED, SaveReceipt};

use super::*;
use crate::State;
use crate::authorship::SaveTrace;
use crate::files::path_label;
use crate::status::StatusMessage;

/// Buffers at least this big save off the UI thread; smaller ones write in place (a few
/// microseconds) so a save is finished when the call returns.
pub(super) const ASYNC_SAVE_BYTES: usize = 256 * 1024;

/// A save running on a worker thread.
pub(crate) struct SaveFlight {
    job: Job<Result<SaveReceipt, String>>,
    path: String,
    /// A save requested while this one ran: run once more when it lands (`true` = forced).
    again: Option<bool>,
}

impl State {
    /// Whether a save is running off the UI thread.
    pub fn editor_save_in_flight(&self) -> bool {
        self.code.tools.save_job.is_some()
    }

    /// Queue the foreground buffer's save. `false` when the caller should write in place.
    pub(super) fn queue_editor_save(&mut self, force: bool) -> bool {
        let foreground = self.code.editor.as_ref().map(|editor| editor.path.as_str());
        if let Some(flight) = self.code.tools.save_job.as_mut() {
            if foreground != Some(flight.path.as_str()) {
                // One worker save at a time: another file's save writes in place.
                return false;
            }
            flight.again = Some(force || flight.again == Some(true));
            self.status = StatusMessage::info(crate::i18n::tr("editor_files.save.saving"));
            return true;
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        if editor.text.len() < ASYNC_SAVE_BYTES {
            return false;
        }
        let path = editor.path.clone();
        let request = match editor.save_request(&self.ws.cwd, force) {
            Ok(request) => request,
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.save_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return true;
            }
        };
        self.status = StatusMessage::info(crate::i18n::tr("editor_files.save.saving"));
        let tracker = self.authorship_tracker();
        let typed = self.take_typed_before_format(&path);
        let (cwd, saved_path) = (self.ws.cwd.clone(), path.clone());
        self.code.tools.save_job = Some(SaveFlight {
            job: Job::spawn(move || {
                let trace = tracker.and_then(|t| SaveTrace::begin(t, cwd, &saved_path, typed));
                let result = request.run();
                if result.is_ok()
                    && let Some(trace) = trace
                {
                    trace.finish();
                }
                result
            }),
            path,
            again: None,
        });
        true
    }

    /// The buffer for `path`: the foreground one, or a resting tab's.
    fn editor_state_for_path(
        &mut self,
        path: &str,
    ) -> Option<&mut lumen_editor::editor::EditorState> {
        if self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == path)
        {
            return self.code.editor.as_mut();
        }
        self.code
            .tools
            .tabs
            .slots
            .iter_mut()
            .filter_map(|slot| slot.payload.as_mut())
            .filter_map(|payload| payload.editor.as_mut())
            .find(|editor| editor.path == path)
    }

    pub(crate) fn poll_save_job(&mut self) -> bool {
        let Some(flight) = self.code.tools.save_job.as_ref() else {
            return false;
        };
        let result = match flight.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(result) => result,
            JobPoll::Lost => Err(crate::i18n::tr("korean.msg.save_stopped_unexpectedly")),
        };
        let Some(done) = self.code.tools.save_job.take() else {
            return false;
        };
        let foreground = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == done.path);
        match result {
            Ok(receipt) => {
                let size = receipt.saved_text().len() as u64;
                let Some(editor) = self.editor_state_for_path(&done.path) else {
                    return true;
                };
                editor.apply_save(receipt);
                let still_dirty = editor.dirty;
                let lines = (!still_dirty).then(|| editor_plain_lines(&editor.text));
                if foreground {
                    if let Some(viewer) = self.preview.viewer.as_mut() {
                        if let Some(lines) = lines {
                            viewer.lines = std::sync::Arc::new(lines);
                        }
                        viewer.truncated = false;
                        viewer.size = size;
                    }
                    self.status = StatusMessage::success(crate::i18n::tr_args(
                        "state.msg.saved_arg0",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&path_label(
                                &done.path,
                            ))),
                        )],
                    ));
                    self.notify_lsp_saved();
                    self.remote_after_save(&done.path);
                    self.save();
                    if still_dirty && done.again.is_none() {
                        self.code.tools.after_save = None;
                    } else if done.again.is_none() {
                        self.run_after_save();
                    }
                }
            }
            Err(err) => {
                let conflict = err == DISK_CHANGED;
                if conflict && let Some(editor) = self.editor_state_for_path(&done.path) {
                    editor.mark_conflict();
                }
                self.code.tools.after_save = None;
                if !foreground {
                    return true;
                }
                if conflict {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.arg0_changed_on_disk_save_to_overwrite_reload_to_reload",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&done.path)),
                        )],
                    ));
                    self.code.tools.prompt = Some(EditPrompt::Conflict);
                } else {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.save_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
                return true;
            }
        }
        if let Some(force) = done.again
            && foreground
            && self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
        {
            self.save_editor_now(force);
        }
        true
    }
}
