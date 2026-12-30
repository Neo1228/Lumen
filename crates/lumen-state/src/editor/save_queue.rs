//! Saves of large buffers run on a worker thread, one per file at a time. The worker checks the
//! disk baseline and writes atomically; the result lands back on the buffer it was taken from,
//! and text typed meanwhile stays dirty.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use lumen_core::jobs::{Job, JobPoll};
use lumen_editor::editor::{DISK_CHANGED, NO_SAFETY_COPY, READ_ONLY, SaveReceipt};

use std::path::Path;

use super::*;
use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;
use lumen_git::authorship::SaveTrace;

/// Buffers at least this big save off the UI thread; smaller ones write in place (a few
/// microseconds) so a save is finished when the call returns.
pub(super) const ASYNC_SAVE_BYTES: usize = 256 * 1024;

/// Longest a turn waits for a running save before it starts anyway.
const HELD_TURN_LIMIT: Duration = Duration::from_secs(10);

/// Lets the turns held for a save go when dropped, however the save ended.
#[derive(Default)]
struct Release(Arc<AtomicBool>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// What the worker of a turn waits on while a save it has to see is still running.
pub(crate) struct SaveWait(Arc<AtomicBool>);

impl SaveWait {
    /// Block the calling worker until the save has landed, the turn is cancelled or the limit
    /// has passed.
    pub(crate) fn wait(&self, cancel: &AtomicBool) {
        let until = Instant::now() + HELD_TURN_LIMIT;
        while !self.0.load(Ordering::Acquire)
            && !cancel.load(Ordering::Acquire)
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A save running on a worker thread.
pub(crate) struct SaveFlight {
    job: Job<Result<SaveReceipt, String>>,
    path: String,
    /// A save requested while this one ran: run once more when it lands (`true` = forced).
    again: Option<bool>,
    /// Set when a turn waits for this file to be on disk.
    held: Option<Release>,
}

impl State {
    /// Whether a save is running off the UI thread.
    pub fn editor_save_in_flight(&self) -> bool {
        self.code.tools.save_job.is_some()
    }

    /// The file the running save writes.
    pub(super) fn save_in_flight_path(&self) -> Option<&str> {
        self.code
            .tools
            .save_job
            .as_ref()
            .map(|flight| flight.path.as_str())
    }

    /// Hold a turn for the running save when it writes a file under `folder`.
    pub(super) fn hold_turn_for_save(&mut self, folder: &Path) -> Option<SaveWait> {
        let flight = self.code.tools.save_job.as_mut()?;
        if !self.ws.cwd.join(&flight.path).starts_with(folder) {
            return None;
        }
        let release = flight.held.get_or_insert_default();
        Some(SaveWait(Arc::clone(&release.0)))
    }

    /// The save a turn waited for has landed: write what was typed since, say how it went and
    /// let the turn go. A follow-up save of the same file takes the waiting turn with it.
    fn release_held_turn(&mut self, path: &str, release: Release) {
        if let Some(flight) = self.code.tools.save_job.as_mut()
            && flight.path == path
        {
            flight.held = Some(release);
            return;
        }
        let cwd = self.ws.cwd.clone();
        let Some(editor) = self.editor_state_for_path(path) else {
            return;
        };
        let written = !editor.conflict && (!editor.dirty || editor.save(&cwd).is_ok());
        let path = path.to_owned();
        if written {
            self.after_turn_save(std::slice::from_ref(&path));
            self.report_turn_save(&[path], &[]);
        } else {
            self.report_turn_save(&[], &[path]);
        }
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
            self.status = StatusMessage::info(lumen_i18n::tr("editor_files.save.saving"));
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
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.save_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                return true;
            }
        };
        self.status = StatusMessage::info(lumen_i18n::tr("editor_files.save.saving"));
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
            held: None,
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
            JobPoll::Lost => Err(lumen_i18n::tr("korean.msg.save_stopped_unexpectedly")),
        };
        let Some(mut done) = self.code.tools.save_job.take() else {
            return false;
        };
        let held = done.held.take().map(|release| (done.path.clone(), release));
        self.land_save(done, result);
        if let Some((path, release)) = held {
            self.release_held_turn(&path, release);
        }
        true
    }

    fn land_save(&mut self, done: SaveFlight, result: Result<SaveReceipt, String>) {
        let foreground = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == done.path);
        match result {
            Ok(receipt) => {
                let size = receipt.saved_text().len() as u64;
                let Some(editor) = self.editor_state_for_path(&done.path) else {
                    return;
                };
                editor.apply_save(receipt);
                let still_dirty = editor.dirty;
                let lines = (!still_dirty).then(|| editor_plain_lines(&editor.text));
                if foreground {
                    if let Some(viewer) = self.preview.viewer.as_mut() {
                        if let Some(lines) = lines {
                            viewer.lines = Arc::new(lines);
                        }
                        viewer.truncated = false;
                        viewer.size = size;
                    }
                    self.status = StatusMessage::success(lumen_i18n::tr_args(
                        "state.msg.saved_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path_label(&done.path))),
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
                if (conflict || err == READ_ONLY || err.starts_with(NO_SAFETY_COPY))
                    && let Some(editor) = self.editor_state_for_path(&done.path)
                {
                    editor.mark_conflict();
                }
                self.code.tools.after_save = None;
                if !foreground {
                    return;
                }
                if err.starts_with(NO_SAFETY_COPY) {
                    self.ask_about_no_copy(&err);
                } else if err == READ_ONLY {
                    self.ask_about_read_only(&done.path);
                } else if conflict {
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.arg0_changed_on_disk_save_to_overwrite_reload_to_reload",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&done.path)),
                        )],
                    ));
                    self.code.tools.prompt = Some(EditPrompt::Conflict);
                } else {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.save_failed_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    ));
                }
                return;
            }
        }
        if let Some(force) = done.again
            && foreground
            && self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
        {
            self.save_editor_now(force);
        }
    }
}
