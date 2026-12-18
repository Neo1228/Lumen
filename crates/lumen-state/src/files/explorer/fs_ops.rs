//! Filesystem workers and reversible operations of the file explorer.
//!
//! Touches the disk: every entry point here runs on a worker thread.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::file_trash::{Trashed, move_to_trash, restore};

use super::model::FileOp;

/// Resolve a workspace-relative path, refusing `..`, absolute paths and links that leave the
/// workspace. Touches the disk: call from a worker.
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

pub(super) fn work_create(cwd: &Path, rel: &str, dir: bool) -> Result<(), String> {
    let path = resolve_in(cwd, rel)?;
    if fs::symlink_metadata(&path).is_ok() {
        return Err(format!("{rel} already exists"));
    }
    let made = if dir {
        fs::create_dir_all(&path)
    } else {
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| create_empty_file(&path))
    };
    made.map_err(|err| format!("Could not create {rel}: {err}"))
}

/// Create a new empty file without following a symlink that appeared after the existence check.
fn create_empty_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
}

pub(super) fn work_move(cwd: &Path, from: &str, to: &str) -> Result<(), String> {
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

/// Move several paths into `dest_dir`, validating every target first and rolling back on error.
pub(super) fn work_move_batch(cwd: &Path, pairs: &[(String, String)]) -> Result<(), String> {
    let mut resolved = Vec::new();
    for (from, to) in pairs {
        let src = resolve_in(cwd, from)?;
        let dst = resolve_in(cwd, to)?;
        if fs::symlink_metadata(&src).is_err() {
            return Err(format!("{from} does not exist"));
        }
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(format!("{to} already exists"));
        }
        resolved.push((src, dst));
    }
    let mut completed: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (src, dst) in resolved {
        if let Some(parent) = dst.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            rollback_moves(&completed);
            return Err(err.to_string());
        }
        if let Err(err) = fs::rename(&src, &dst) {
            rollback_moves(&completed);
            return Err(format!("Could not move {}: {err}", src.display()));
        }
        completed.push((src, dst));
    }
    Ok(())
}

fn rollback_moves(done: &[(PathBuf, PathBuf)]) {
    for (src, dst) in done.iter().rev() {
        let _ = fs::rename(dst, src);
    }
}

pub(super) struct DeleteOutcome {
    pub(super) trashed: Vec<Trashed>,
    pub(super) failed: Vec<String>,
}

pub(super) fn work_delete(cwd: &Path, trash: &Path, paths: &[String]) -> DeleteOutcome {
    let mut outcome = DeleteOutcome {
        trashed: Vec::new(),
        failed: Vec::new(),
    };
    for rel in paths {
        let path = match resolve_in(cwd, rel) {
            Ok(path) => path,
            Err(message) => {
                outcome.failed.push(message);
                continue;
            }
        };
        match move_to_trash(&path, trash) {
            Ok(done) => outcome.trashed.push(done),
            Err(crate::file_trash::TrashError::Failed(err)) => {
                outcome
                    .failed
                    .push(format!("Could not delete {rel}: {err}"));
            }
            Err(crate::file_trash::TrashError::Unavailable) => {
                outcome
                    .failed
                    .push(format!("No Trash for {rel} · /rm deletes it permanently"));
            }
        }
    }
    outcome
}

pub(super) fn undo_in(cwd: &Path, op: &FileOp) -> Result<(), String> {
    match op {
        FileOp::Created { paths, is_dir } => {
            for rel in paths {
                let path = resolve_in(cwd, rel)?;
                let meta = match fs::symlink_metadata(&path) {
                    Ok(meta) => meta,
                    Err(_) => continue,
                };
                let result = if *is_dir || meta.is_dir() {
                    if fs::read_dir(&path).is_ok_and(|mut read| read.next().is_some()) {
                        Err(format!("{rel} is not empty"))
                    } else {
                        fs::remove_dir(&path).map_err(|err| err.to_string())
                    }
                } else {
                    fs::remove_file(&path).map_err(|err| err.to_string())
                };
                result.map_err(|err| format!("Could not undo create of {rel}: {err}"))?;
            }
            Ok(())
        }
        FileOp::Renamed { pairs } => {
            for (from, to) in pairs.iter().rev() {
                work_move(cwd, to, from)?;
            }
            Ok(())
        }
        FileOp::Trashed { items } => {
            for item in items.iter().rev() {
                restore(item)?;
            }
            Ok(())
        }
    }
}

pub(super) fn redo_in(cwd: &Path, op: &FileOp) -> Result<(), String> {
    match op {
        FileOp::Created { paths, is_dir } => {
            for rel in paths {
                work_create(cwd, rel, *is_dir)?;
            }
            Ok(())
        }
        FileOp::Renamed { pairs } => {
            for (from, to) in pairs {
                work_move(cwd, from, to)?;
            }
            Ok(())
        }
        FileOp::Trashed { items } => {
            for item in items {
                if let Some(parent) = item.in_trash.parent() {
                    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
                }
                fs::rename(&item.original, &item.in_trash).map_err(|err| {
                    format!("Could not delete {}: {err}", item.original.display())
                })?;
            }
            Ok(())
        }
    }
}

pub(super) fn viewer_matches_trashed(viewer_path: &str, item: &Trashed) -> bool {
    let original = item.original.to_string_lossy().replace('\\', "/");
    let name = item
        .original
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    viewer_path == name
        || original.ends_with(&format!("/{viewer_path}"))
        || viewer_path.starts_with(&format!("{name}/"))
}
