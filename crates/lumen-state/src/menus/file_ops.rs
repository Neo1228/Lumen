//! The file operations behind the file-tree menu rows and `/newfile /newdir /mv /rm /undelete`,
//! plus "Reveal in file manager".
//!
//! Every filesystem call (path resolution, stat, create, rename, trash) runs on a worker
//! ([`State::spawn_task`]); the UI thread only validates the text typed, starts the work and
//! lands the result. The status line reads `Working… <what>` until the result is in, and says what
//! really happened afterwards. Deleting for good and duplicating stay cancellable file jobs.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::timeutil::now_secs;

use crate::State;
use crate::slash::words::{one_path, split_words};
use crate::status::StatusMessage;

/// How long a first `/rm` stays armed for the confirming second one.
const DELETE_CONFIRM_WINDOW: Duration = Duration::from_secs(10);

/// Resolve a workspace-relative path in `cwd`; refuses `..`, absolute paths and the root itself,
/// and a path whose directories lead out of the workspace through a symbolic link. Touches the
/// disk: call it from a worker.
fn resolve_in(cwd: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim().trim_end_matches('/');
    let path = Path::new(rel);
    let clean = !rel.is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !clean {
        return Err(format!("Path must be inside the workspace: {rel}"));
    }
    let full = cwd.join(path);
    let root =
        fs::canonicalize(cwd).map_err(|err| format!("Could not read the workspace: {err}"))?;
    // The nearest directory that exists decides where the path really lands. The last
    // component is not followed: removing or moving a link acts on the link itself.
    let landing = full
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .find_map(|dir| fs::canonicalize(dir).ok());
    match landing {
        Some(dir) if dir.starts_with(&root) => Ok(full),
        _ => Err(format!("Path leaves the workspace through a link: {rel}")),
    }
}

/// Worker half of `/newfile` and `/newdir`.
fn create_in(cwd: &Path, rel: &str, dir: bool) -> Result<(), String> {
    let path = resolve_in(cwd, rel)?;
    if fs::symlink_metadata(&path).is_ok() {
        return Err(format!("{rel} already exists"));
    }
    let made = if dir {
        fs::create_dir_all(&path)
    } else {
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .map(|_| ())
            })
    };
    made.map_err(|err| format!("Could not create {rel}: {err}"))
}

/// Worker half of `/mv`.
fn move_in(cwd: &Path, from: &str, to: &str) -> Result<(), String> {
    let src = resolve_in(cwd, from)?;
    let dst = resolve_in(cwd, to)?;
    if fs::symlink_metadata(&src).is_err() {
        return Err(format!("{from} does not exist"));
    }
    if fs::symlink_metadata(&dst).is_ok() {
        return Err(format!("{to} already exists"));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::rename(&src, &dst).map_err(|err| format!("Could not move {from}: {err}"))
}

/// What the worker half of `/rm` found out or did.
enum RmOutcome {
    /// Nothing was removed; the text is the whole story (not an error: a typo, a missing path).
    Refused(String),
    /// Nothing was removed and something is wrong.
    Failed(String),
    /// The path is in the Trash now.
    Trashed(crate::file_trash::Trashed),
    /// There is no Trash for this path: deleting needs a second `/rm`.
    NoTrash(PathBuf),
}

/// Worker half of `/rm`: validate, then move to the Trash when there is one.
fn remove_in(cwd: &Path, trash: Option<&Path>, target: &str, recursive: bool) -> RmOutcome {
    let path = match resolve_in(cwd, target) {
        Ok(path) => path,
        Err(message) => return RmOutcome::Refused(message),
    };
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return RmOutcome::Refused(format!("{target} does not exist"));
        }
        Err(err) => return RmOutcome::Refused(format!("Could not read {target}: {err}")),
    };
    let is_dir = meta.is_dir() && !meta.file_type().is_symlink();
    let has_content =
        is_dir && fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_some());
    if has_content && !recursive {
        return RmOutcome::Failed(format!(
            "Could not delete {target}: folders with content need /rm -r"
        ));
    }
    let trashed = match trash {
        Some(trash) => crate::file_trash::move_to_trash(&path, trash),
        None => Err(crate::file_trash::TrashError::Unavailable),
    };
    match trashed {
        Ok(done) => RmOutcome::Trashed(done),
        Err(crate::file_trash::TrashError::Failed(err)) => {
            RmOutcome::Failed(format!("Could not delete {target}: {err}"))
        }
        Err(crate::file_trash::TrashError::Unavailable) => RmOutcome::NoTrash(path),
    }
}

/// Worker half of `/duplicate`: the source and the first free `<name> copy[ n].<ext>` beside it.
fn duplicate_target_in(cwd: &Path, rel: &str) -> Result<(PathBuf, PathBuf), String> {
    let src = resolve_in(cwd, rel)?;
    if fs::symlink_metadata(&src).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("Cannot duplicate a link: {rel}"));
    }
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("copy")
        .to_owned();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
        _ => (name.clone(), String::new()),
    };
    let mut candidate = src.with_file_name(format!("{stem} copy{ext}"));
    let mut n = 2;
    while fs::symlink_metadata(&candidate).is_ok() {
        candidate = src.with_file_name(format!("{stem} copy {n}{ext}"));
        n += 1;
    }
    Ok((src, candidate))
}

impl State {
    pub(crate) fn slash_newfile(&mut self, rest: &str) {
        self.create_path(rest, false, "/newfile <path>");
    }

    pub(crate) fn slash_newdir(&mut self, rest: &str) {
        self.create_path(rest, true, "/newdir <path>");
    }

    fn create_path(&mut self, rest: &str, dir: bool, usage: &str) {
        let rel = match one_path(rest, usage) {
            Ok(rel) => rel,
            Err(message) => {
                self.status = StatusMessage::info(message);
                return;
            }
        };
        if rel.ends_with('/') {
            self.status = StatusMessage::info(format!("Add a name: {rel}"));
            return;
        }
        let cwd = self.cwd.clone();
        let (work_rel, shown) = (rel.clone(), rel.clone());
        self.spawn_task(
            format!("Creating {rel}"),
            move || create_in(&cwd, &work_rel, dir),
            move |s, result| s.finish_file_op(result, format!("Created {shown}"), &shown, !dir),
        );
    }

    pub(crate) fn slash_mv(&mut self, rest: &str) {
        let words = match split_words(rest) {
            Ok(words) => words,
            Err(err) => {
                self.push_system(format!("Usage: /mv <from> <to>: {err}"));
                return;
            }
        };
        let [from, to] = <[String; 2]>::try_from(words).unwrap_or_default();
        if from.is_empty() || to.is_empty() {
            self.push_system("Usage: /mv <from> <to> (quote a path that contains spaces)");
            return;
        }
        let cwd = self.cwd.clone();
        let (work_from, work_to) = (from.clone(), to.clone());
        self.spawn_task(
            format!("Moving {from} to {to}"),
            move || move_in(&cwd, &work_from, &work_to),
            move |s, result| {
                if result.is_ok()
                    && s.task_workspace_is_current()
                    && s.viewer.as_ref().is_some_and(|viewer| viewer.path == from)
                {
                    s.close_viewer();
                }
                s.finish_file_op(result, format!("Moved {from} to {to}"), &to, false);
            },
        );
    }

    /// `/rm [-r] <path>`: move to the Trash (recoverable with `/undelete`). Where there is no
    /// trash for the path, ask for a second `/rm` before deleting for good, as a cancellable job.
    pub(crate) fn slash_rm(&mut self, rest: &str) {
        let rest = rest.trim();
        let (recursive, path_text) = match rest.strip_prefix("-r") {
            Some(tail) if tail.starts_with(char::is_whitespace) => (true, tail),
            _ => (false, rest),
        };
        let target = match one_path(path_text, "/rm [-r] <path>") {
            Ok(target) => target,
            Err(message) => {
                self.status = StatusMessage::info(message);
                return;
            }
        };
        let cwd = self.cwd.clone();
        let trash = self.trash_dir.clone();
        let work_target = target.clone();
        self.spawn_task(
            format!("Deleting {target}"),
            move || remove_in(&cwd, trash.as_deref(), &work_target, recursive),
            move |s, outcome| s.land_rm(&target, outcome),
        );
    }

    fn land_rm(&mut self, target: &str, outcome: RmOutcome) {
        let current = self.task_workspace_is_current();
        let closes_viewer = |s: &Self| {
            current
                && s.viewer
                    .as_ref()
                    .is_some_and(|v| v.path == target || v.path.starts_with(&format!("{target}/")))
        };
        match outcome {
            RmOutcome::Refused(message) => self.status = StatusMessage::from(message),
            RmOutcome::Failed(message) => self.status = StatusMessage::error(message),
            RmOutcome::Trashed(done) => {
                if closes_viewer(self) {
                    self.close_viewer();
                }
                self.last_trashed = Some(done);
                self.delete_armed = None;
                self.finish_file_op(
                    Ok(()),
                    format!("Moved {target} to the Trash · /undelete brings it back"),
                    target,
                    false,
                );
            }
            RmOutcome::NoTrash(path) if current => {
                if self.delete_confirmed(&path) && closes_viewer(self) {
                    self.close_viewer();
                }
                self.delete_for_good(path, target);
            }
            RmOutcome::NoTrash(_) => {
                self.status =
                    StatusMessage::info(format!("Workspace changed; {target} was not deleted"));
            }
        }
    }

    fn delete_confirmed(&self, path: &Path) -> bool {
        self.delete_armed
            .as_ref()
            .is_some_and(|(armed, at)| armed == path && at.elapsed() < DELETE_CONFIRM_WINDOW)
    }

    /// Permanent delete after a second `/rm` within [`DELETE_CONFIRM_WINDOW`].
    fn delete_for_good(&mut self, path: PathBuf, shown: &str) {
        if !self.delete_confirmed(&path) {
            self.status = StatusMessage::info(format!(
                "No Trash for {shown} · run the same /rm again to delete it permanently"
            ));
            self.delete_armed = Some((path, Instant::now()));
            return;
        }
        self.delete_armed = None;
        let shown = shown.to_owned();
        self.start_file_job(
            crate::file_jobs::FileJobKind::Delete { shown },
            move |cancel, done| crate::file_jobs::remove_tree(&path, cancel, done),
        );
    }

    /// `/undelete`: put the last path `/rm` moved to the Trash back.
    pub(crate) fn undelete_last(&mut self) {
        let Some(trashed) = self.last_trashed.take() else {
            self.status = StatusMessage::info("Nothing to restore");
            return;
        };
        let label = format!("Restoring {}", trashed.original.display());
        self.spawn_task(
            label,
            move || {
                let result = crate::file_trash::restore(&trashed);
                (result, trashed)
            },
            |s, (result, trashed)| match result {
                Ok(()) => {
                    s.status =
                        StatusMessage::success(format!("Restored {}", trashed.original.display()));
                    s.refresh_files();
                }
                Err(err) => {
                    s.status = StatusMessage::error(format!("Could not restore: {err}"));
                    s.last_trashed = Some(trashed);
                }
            },
        );
    }

    /// Menu "Duplicate": find the free name on a worker, then copy as a cancellable file job.
    pub(crate) fn duplicate_path(&mut self, rel: &str) {
        let cwd = self.cwd.clone();
        let rel = rel.to_owned();
        let work_rel = rel.clone();
        self.spawn_task(
            format!("Duplicating {rel}"),
            move || duplicate_target_in(&cwd, &work_rel),
            move |s, result| match result {
                Ok((src, copy)) if s.task_workspace_is_current() => {
                    let shown = copy
                        .strip_prefix(&s.cwd)
                        .unwrap_or(&copy)
                        .display()
                        .to_string();
                    let to = copy.clone();
                    s.start_file_job(
                        crate::file_jobs::FileJobKind::Copy { shown, to: copy },
                        move |cancel, done| crate::file_jobs::copy_tree(&src, &to, cancel, done),
                    );
                }
                Ok(_) => {
                    s.status =
                        StatusMessage::info(format!("Workspace changed; {rel} was not duplicated"));
                }
                Err(err) => s.finish_file_op(Err(err), String::new(), &rel, false),
            },
        );
    }

    /// Land a create or move. After a workspace switch the file tree and the viewer belong to
    /// the new folder: only the status line is told.
    fn finish_file_op(&mut self, result: Result<(), String>, done: String, path: &str, open: bool) {
        match result {
            Ok(()) if !self.task_workspace_is_current() => {
                self.status = StatusMessage::from(format!("{done} (in the previous workspace)"));
            }
            Ok(()) => {
                self.status = StatusMessage::from(done);
                self.refresh_files();
                self.updated_touch();
                if open {
                    self.open_file(path);
                }
            }
            Err(message) => self.status = StatusMessage::from(message),
        }
    }

    fn updated_touch(&mut self) {
        if let Some(session) = self.active_session_mut() {
            session.updated = now_secs().max(session.updated);
        }
    }
}

pub(super) fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Reveal in File Explorer"
    } else {
        "Open Containing Folder"
    }
}

pub(crate) fn reveal_in_file_manager(path: &Path) -> bool {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", path.display()));
        c
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::crash::spawn_reaped(command).is_some()
}
