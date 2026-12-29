//! File operations that can take long (deleting or copying a tree) run as jobs: off the UI thread,
//! with a progress count in the status line and a cancel that stops at the next entry.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use crate::status::StatusMessage;

/// What a running job does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileJobKind {
    /// Permanent delete of `path` (shown as `shown`).
    Delete { shown: String },
    /// Copy of a file or folder to `to` (shown as `shown`).
    Copy { shown: String, to: PathBuf },
}

/// A job in flight.
pub(crate) struct FileJob {
    kind: FileJobKind,
    job: Job<io::Result<()>>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    shown_count: u64,
}

impl Drop for FileJob {
    fn drop(&mut self) {
        // Dropping the state (or dropping a job) must stop a long delete/copy, not leave the
        // detached worker walking the tree after the owner is gone.
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Remove `path` and everything below it, never following links, stopping when `cancel` is set.
/// `done` counts the entries removed.
pub(crate) fn remove_tree(path: &Path, cancel: &AtomicBool, done: &AtomicU64) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path(), cancel, done)?;
        }
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    done.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// Copy `src` to `dst` (a new path), recreating links as links; a cancelled copy removes what it made.
pub(crate) fn copy_tree(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    done: &AtomicU64,
) -> io::Result<()> {
    let result = copy_entry(src, dst, cancel, done);
    if result.is_err() {
        let _ = remove_tree(dst, &AtomicBool::new(false), &AtomicU64::new(0));
    }
    result
}

fn copy_entry(src: &Path, dst: &Path, cancel: &AtomicBool, done: &AtomicU64) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(src)?, dst)?;
        #[cfg(not(unix))]
        return Err(io::Error::other(crate::i18n::tr(
            "korean.msg.links_are_not_copied_on_this_system",
        )));
    } else if meta.is_dir() {
        fs::create_dir(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_entry(&entry.path(), &dst.join(entry.file_name()), cancel, done)?;
        }
    } else {
        fs::copy(src, dst)?;
    }
    done.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

impl State {
    /// Run `work` as a cancellable job.
    pub(crate) fn start_file_job(
        &mut self,
        kind: FileJobKind,
        work: impl FnOnce(&AtomicBool, &AtomicU64) -> io::Result<()> + Send + 'static,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicU64::new(0));
        let (job_cancel, job_done) = (Arc::clone(&cancel), Arc::clone(&done));
        let job = Job::spawn(move || work(&job_cancel, &job_done));
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(describe(&kind)))),
            )],
        ));
        self.files.file_jobs.push(FileJob {
            kind,
            job,
            cancel,
            done,
            shown_count: 0,
        });
    }

    /// Cancel every running file job (Esc, `/cancel`). True when one was running.
    pub fn cancel_file_jobs(&mut self) -> bool {
        for job in &self.files.file_jobs {
            job.cancel.store(true, Ordering::Relaxed);
        }
        !self.files.file_jobs.is_empty()
    }

    /// Show progress and land finished jobs. True when anything changed.
    pub(crate) fn poll_file_jobs(&mut self) -> bool {
        let mut changed = false;
        let mut finished = Vec::new();
        for (index, job) in self.files.file_jobs.iter_mut().enumerate() {
            match job.job.poll() {
                JobPoll::Pending => {
                    let count = job.done.load(Ordering::Relaxed);
                    if count != job.shown_count {
                        job.shown_count = count;
                        self.status = StatusMessage::info(crate::i18n::tr_args(
                            "state.msg.arg0_count_items",
                            &[
                                (
                                    "arg0",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                        &(describe(&job.kind)),
                                    )),
                                ),
                                (
                                    "count",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                                ),
                            ],
                        ));
                        changed = true;
                    }
                }
                JobPoll::Done(result) => finished.push((index, Some(result))),
                JobPoll::Lost => finished.push((index, None)),
            }
        }
        for (index, result) in finished.into_iter().rev() {
            let job = self.files.file_jobs.remove(index);
            let count = job.done.load(Ordering::Relaxed);
            changed = true;
            self.land_file_job(&job.kind, count, result);
        }
        changed
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one match over job kinds and outcomes sharing toast reporting"
    )]
    fn land_file_job(&mut self, kind: &FileJobKind, count: u64, result: Option<io::Result<()>>) {
        let cancelled = |err: &io::Error| err.kind() == io::ErrorKind::Interrupted;
        match (kind, result) {
            (FileJobKind::Delete { shown }, Some(Ok(()))) => {
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.deleted_shown",
                    &[(
                        "shown",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                    )],
                ));
                self.record_job_done(
                    &crate::i18n::tr_args(
                        "state.msg.deleted_shown",
                        &[(
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        )],
                    ),
                    &crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.count_items_removed",
                        &[(
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        )],
                    ),
                );
            }
            (FileJobKind::Delete { shown }, Some(Err(err))) if cancelled(&err) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.cancelled_count_items_of_shown_were_already_deleted",
                    &[
                        (
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        ),
                        (
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        ),
                    ],
                ));
            }
            (FileJobKind::Delete { shown }, Some(Err(err))) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_delete_shown_err",
                    &[
                        (
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        ),
                        (
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        ),
                    ],
                ));
                self.record_error(
                    &crate::i18n::tr_args(
                        "state.msg.could_not_delete_shown",
                        &[(
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        )],
                    ),
                    &err.to_string(),
                );
            }
            (FileJobKind::Copy { shown, .. }, Some(Ok(()))) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.duplicated_to_shown",
                    &[(
                        "shown",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                    )],
                ));
                self.record_job_done(
                    &crate::i18n::tr_args(
                        "state.msg.duplicated_to_shown",
                        &[(
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        )],
                    ),
                    &crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.count_items_copied",
                        &[(
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        )],
                    ),
                );
            }
            (FileJobKind::Copy { shown, .. }, Some(Err(err))) if cancelled(&err) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.cancelled_shown_was_not_created",
                    &[(
                        "shown",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                    )],
                ));
            }
            (FileJobKind::Copy { shown, .. }, Some(Err(err))) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_duplicate_to_shown_err",
                    &[
                        (
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        ),
                        (
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        ),
                    ],
                ));
                self.record_error(
                    &crate::i18n::tr_args(
                        "state.msg.could_not_duplicate_to_shown",
                        &[(
                            "shown",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                        )],
                    ),
                    &err.to_string(),
                );
            }
            (_, None) => {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.a_file_operation_stopped_unexpectedly",
                ));
                self.record_error(
                    &crate::i18n::tr("state.msg.file_operation_failed"),
                    &crate::i18n::tr("state.msg.a_file_operation_stopped_unexpectedly_2"),
                );
            }
        }
        self.refresh_files();
    }
}

fn describe(kind: &FileJobKind) -> String {
    match kind {
        FileJobKind::Delete { shown } => crate::i18n::tr_args(
            "state.msg.deleting_shown",
            &[(
                "shown",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
            )],
        ),
        FileJobKind::Copy { shown, .. } => crate::i18n::tr_args(
            "state.msg.copying_to_shown",
            &[(
                "shown",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
            )],
        ),
    }
}

#[cfg(test)]
mod tests;
