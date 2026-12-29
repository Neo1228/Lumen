//! Filesystem workers and reversible operations of the file explorer.
//!
//! Touches the disk: every entry point here runs on a worker thread.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::file_trash::{TrashError, Trashed, move_to_trash, restore};

/// A reversible file-tree operation kept on the undo stack.
#[derive(Clone, Debug)]
pub enum FileOp {
    /// Newly created empty file(s) or folder(s), workspace-relative.
    Created { paths: Vec<String>, is_dir: bool },
    /// Renames and moves: `(from, to)` workspace-relative pairs.
    Renamed { pairs: Vec<(String, String)> },
    /// Paths moved to the Trash.
    Trashed { items: Vec<Trashed> },
}

impl FileOp {
    pub fn describe(&self) -> String {
        match self {
            Self::Created { paths, is_dir } => {
                let what = if *is_dir {
                    lumen_i18n::tr("state.msg.folder")
                } else {
                    lumen_i18n::tr("state.msg.file")
                };
                match paths.first() {
                    Some(path) => lumen_i18n::tr_args(
                        "state.msg.creating_path",
                        &[(
                            "path",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                        )],
                    ),
                    None => lumen_i18n::tr_args(
                        "state.msg.creating_what",
                        &[(
                            "what",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&what)),
                        )],
                    ),
                }
            }
            Self::Renamed { pairs } => match pairs.first() {
                Some((from, to)) => lumen_i18n::tr_args(
                    "state.msg.moving_from_to_to",
                    &[
                        (
                            "from",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&from)),
                        ),
                        ("to", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&to))),
                    ],
                ),
                None => lumen_i18n::tr("state.msg.moving_files"),
            },
            Self::Trashed { items } => match items.len() {
                1 => lumen_i18n::tr_args(
                    "state.msg.deleting_path",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(items
                                .first()
                                .map(|item| item.original.display().to_string())
                                .unwrap_or_default()),
                        )),
                    )],
                ),
                n => lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.deleting_count_items",
                    &[("count", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&n)))],
                ),
            },
        }
    }
}

/// Why a file-explorer operation did not run or did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpError {
    /// Path outside the workspace or not a clean relative path.
    Outside(String),
    /// The workspace root could not be resolved.
    Workspace(String),
    /// A symlink on the path leaves the workspace.
    LinkEscapes(String),
    /// Target already exists.
    Exists(String),
    /// Source does not exist.
    Missing(String),
    /// Creating a file or folder failed.
    Create(String, String),
    /// Moving or renaming failed.
    Move(String, String),
    /// A folder that would be removed is not empty.
    NotEmpty(String),
    /// Undoing a create failed.
    UndoCreate(String, String),
    /// A raw OS error message that the caller already formatted.
    Io(String),
}

impl std::fmt::Display for FileOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Outside(rel) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.path_must_be_inside_the_workspace",
                &[("rel", &rel)],
            )),
            Self::Workspace(err) => f.write_str(&lumen_i18n::tr_with(
                "state.msg.could_not_read_the_workspace_err",
                &[("err", &err)],
            )),
            Self::LinkEscapes(rel) => f.write_str(&lumen_i18n::tr_with(
                "state.msg.path_leaves_the_workspace_through_a_link_rel",
                &[("rel", &rel)],
            )),
            Self::Exists(rel) => f.write_str(&lumen_i18n::tr_with(
                "state.msg.rel_already_exists",
                &[("rel", &rel)],
            )),
            Self::Missing(rel) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.does_not_exist",
                &[("rel", &rel)],
            )),
            Self::Create(rel, err) => f.write_str(&lumen_i18n::tr_with(
                "state.msg.could_not_create_rel_err",
                &[("rel", &rel), ("err", &err)],
            )),
            Self::Move(rel, err) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.could_not_move",
                &[("rel", &rel), ("err", &err)],
            )),
            Self::NotEmpty(rel) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.is_not_empty",
                &[("rel", &rel)],
            )),
            Self::UndoCreate(rel, err) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.could_not_undo_create_of",
                &[("rel", &rel), ("err", &err)],
            )),
            Self::Io(err) => f.write_str(err),
        }
    }
}

impl std::error::Error for FileOpError {}

/// Resolve a workspace-relative path, refusing `..`, absolute paths and links that leave the
/// workspace. Touches the disk: call from a worker.
fn resolve_in(cwd: &Path, rel: &str) -> Result<PathBuf, FileOpError> {
    let rel = rel.trim().trim_end_matches('/');
    let path = Path::new(rel);
    let clean = !rel.is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !clean {
        return Err(FileOpError::Outside(rel.to_owned()));
    }
    let full = cwd.join(path);
    let root = lumen_common::paths::canonicalize(cwd)
        .map_err(|err| FileOpError::Workspace(err.to_string()))?;
    let landing = full
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .find_map(|dir| lumen_common::paths::canonicalize(dir).ok());
    match landing {
        Some(dir) if dir.starts_with(&root) => Ok(full),
        _ => Err(FileOpError::LinkEscapes(rel.to_owned())),
    }
}

pub fn work_create(cwd: &Path, rel: &str, dir: bool) -> Result<(), FileOpError> {
    let path = resolve_in(cwd, rel)?;
    if fs::symlink_metadata(&path).is_ok() {
        return Err(FileOpError::Exists(rel.to_owned()));
    }
    let made = if dir {
        fs::create_dir_all(&path)
    } else {
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| create_empty_file(&path))
    };
    made.map_err(|err| FileOpError::Create(rel.to_owned(), err.to_string()))
}

/// Create a new empty file without following a symlink that appeared after the existence check.
fn create_empty_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
}

pub fn work_move(cwd: &Path, from: &str, to: &str) -> Result<(), FileOpError> {
    let src = resolve_in(cwd, from)?;
    let dst = resolve_in(cwd, to)?;
    if fs::symlink_metadata(&src).is_err() {
        return Err(FileOpError::Missing(from.to_owned()));
    }
    if fs::symlink_metadata(&dst).is_ok() {
        return Err(FileOpError::Exists(to.to_owned()));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|err| FileOpError::Io(err.to_string()))?;
    }
    fs::rename(&src, &dst).map_err(|err| FileOpError::Move(from.to_owned(), err.to_string()))
}

/// Move several paths into `dest_dir`, validating every target first and rolling back on error.
pub fn work_move_batch(cwd: &Path, pairs: &[(String, String)]) -> Result<(), FileOpError> {
    let mut resolved = Vec::new();
    for (from, to) in pairs {
        let src = resolve_in(cwd, from)?;
        let dst = resolve_in(cwd, to)?;
        if fs::symlink_metadata(&src).is_err() {
            return Err(FileOpError::Missing(from.to_owned()));
        }
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(FileOpError::Exists(to.to_owned()));
        }
        resolved.push((src, dst));
    }
    let mut completed: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (src, dst) in resolved {
        if let Some(parent) = dst.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            rollback_moves(&completed);
            return Err(FileOpError::Io(err.to_string()));
        }
        if let Err(err) = fs::rename(&src, &dst) {
            rollback_moves(&completed);
            return Err(FileOpError::Move(
                src.display().to_string(),
                err.to_string(),
            ));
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

#[derive(Debug)]
pub struct DeleteOutcome {
    pub trashed: Vec<Trashed>,
    pub failed: Vec<String>,
}

pub fn work_delete(cwd: &Path, trash: &Path, paths: &[String]) -> DeleteOutcome {
    let mut outcome = DeleteOutcome {
        trashed: Vec::new(),
        failed: Vec::new(),
    };
    for rel in paths {
        let path = match resolve_in(cwd, rel) {
            Ok(path) => path,
            Err(err) => {
                outcome.failed.push(err.to_string());
                continue;
            }
        };
        match move_to_trash(&path, trash) {
            Ok(done) => outcome.trashed.push(done),
            Err(TrashError::Failed(err)) => {
                outcome.failed.push(lumen_i18n::tr_with(
                    "korean.msg.could_not_delete",
                    &[("rel", &rel), ("err", &err)],
                ));
            }
            Err(TrashError::Unavailable) => {
                outcome.failed.push(lumen_i18n::tr_with(
                    "korean.msg.no_trash_for_rm_deletes_it_permanently",
                    &[("rel", &rel)],
                ));
            }
        }
    }
    outcome
}

pub fn undo_in(cwd: &Path, op: &FileOp) -> Result<(), FileOpError> {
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
                        Err(FileOpError::NotEmpty(rel.clone()))
                    } else {
                        fs::remove_dir(&path).map_err(|err| FileOpError::Io(err.to_string()))
                    }
                } else if meta.len() > 0 {
                    // Written since it was created: undoing the create would throw that away.
                    Err(FileOpError::NotEmpty(rel.clone()))
                } else {
                    fs::remove_file(&path).map_err(|err| FileOpError::Io(err.to_string()))
                };
                result.map_err(|err| FileOpError::UndoCreate(rel.clone(), err.to_string()))?;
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
                restore(item).map_err(FileOpError::Io)?;
            }
            Ok(())
        }
    }
}

pub fn redo_in(cwd: &Path, op: &FileOp) -> Result<(), FileOpError> {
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
                    fs::create_dir_all(parent).map_err(|err| FileOpError::Io(err.to_string()))?;
                }
                fs::rename(&item.original, &item.in_trash).map_err(|err| {
                    FileOpError::Io(lumen_i18n::tr_with(
                        "korean.msg.could_not_delete_2",
                        &[("a1", &item.original.display()), ("err", &err)],
                    ))
                })?;
            }
            Ok(())
        }
    }
}

pub fn viewer_matches_trashed(viewer_path: &str, item: &Trashed) -> bool {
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

#[cfg(test)]
mod undo_create_tests {
    use super::*;

    #[test]
    fn undoing_a_create_keeps_a_file_written_since() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-explorer", "undo-create");
        work_create(&dir, "note.txt", false).expect("create");
        fs::write(dir.join("note.txt"), "typed since").expect("write");
        let op = FileOp::Created {
            paths: vec!["note.txt".to_owned()],
            is_dir: false,
        };
        assert!(undo_in(&dir, &op).is_err());
        assert!(dir.join("note.txt").exists());
    }
}
