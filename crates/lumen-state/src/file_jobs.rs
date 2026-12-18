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
        return Err(io::Error::other("links are not copied on this system"));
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
        self.status = StatusMessage::info(format!("{}…", describe(&kind)));
        self.file_jobs.push(FileJob {
            kind,
            job,
            cancel,
            done,
            shown_count: 0,
        });
    }

    /// Cancel every running file job (Esc, `/cancel`). True when one was running.
    pub fn cancel_file_jobs(&mut self) -> bool {
        for job in &self.file_jobs {
            job.cancel.store(true, Ordering::Relaxed);
        }
        !self.file_jobs.is_empty()
    }

    /// Show progress and land finished jobs. True when anything changed.
    pub(crate) fn poll_file_jobs(&mut self) -> bool {
        let mut changed = false;
        let mut finished = Vec::new();
        for (index, job) in self.file_jobs.iter_mut().enumerate() {
            match job.job.poll() {
                JobPoll::Pending => {
                    let count = job.done.load(Ordering::Relaxed);
                    if count != job.shown_count {
                        job.shown_count = count;
                        self.status =
                            StatusMessage::info(format!("{} · {count} items", describe(&job.kind)));
                        changed = true;
                    }
                }
                JobPoll::Done(result) => finished.push((index, Some(result))),
                JobPoll::Lost => finished.push((index, None)),
            }
        }
        for (index, result) in finished.into_iter().rev() {
            let job = self.file_jobs.remove(index);
            let count = job.done.load(Ordering::Relaxed);
            changed = true;
            self.land_file_job(&job.kind, count, result);
        }
        changed
    }

    fn land_file_job(&mut self, kind: &FileJobKind, count: u64, result: Option<io::Result<()>>) {
        let cancelled = |err: &io::Error| err.kind() == io::ErrorKind::Interrupted;
        match (kind, result) {
            (FileJobKind::Delete { shown }, Some(Ok(()))) => {
                self.status = StatusMessage::success(format!("Deleted {shown}"));
                self.record_job_done(
                    &format!("Deleted {shown}"),
                    &format!("{count} items removed."),
                );
            }
            (FileJobKind::Delete { shown }, Some(Err(err))) if cancelled(&err) => {
                self.status = StatusMessage::info(format!(
                    "Cancelled · {count} items of {shown} were already deleted"
                ));
            }
            (FileJobKind::Delete { shown }, Some(Err(err))) => {
                self.status = StatusMessage::error(format!("Could not delete {shown}: {err}"));
                self.record_error(&format!("Could not delete {shown}"), &err.to_string());
            }
            (FileJobKind::Copy { shown, .. }, Some(Ok(()))) => {
                self.status = StatusMessage::info(format!("Duplicated to {shown}"));
                self.record_job_done(
                    &format!("Duplicated to {shown}"),
                    &format!("{count} items copied."),
                );
            }
            (FileJobKind::Copy { shown, .. }, Some(Err(err))) if cancelled(&err) => {
                self.status = StatusMessage::info(format!("Cancelled · {shown} was not created"));
            }
            (FileJobKind::Copy { shown, .. }, Some(Err(err))) => {
                self.status =
                    StatusMessage::error(format!("Could not duplicate to {shown}: {err}"));
                self.record_error(&format!("Could not duplicate to {shown}"), &err.to_string());
            }
            (_, None) => {
                self.status = StatusMessage::info("A file operation stopped unexpectedly");
                self.record_error(
                    "File operation failed",
                    "A file operation stopped unexpectedly.",
                );
            }
        }
        self.refresh_files();
    }
}

fn describe(kind: &FileJobKind) -> String {
    match kind {
        FileJobKind::Delete { shown } => format!("Deleting {shown}"),
        FileJobKind::Copy { shown, .. } => format!("Copying to {shown}"),
    }
}

#[cfg(test)]
mod tests;
