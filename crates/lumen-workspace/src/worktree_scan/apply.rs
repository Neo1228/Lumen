//! Putting the work between two commits into a person's files, and taking it back. Plain
//! `git apply` after its own check: nothing is staged or committed, and a mismatch changes
//! nothing. It runs git, so it is worker-thread code.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use lumen_common::hash::sha256_hex;
use serde::{Deserialize, Serialize};

use super::run::engine_output;
use super::snapshot;

/// The patch and the record of an apply that can still be undone, in the folder given.
const PATCH: &str = "applied.patch";
const RECORD: &str = "applied.json";

/// Why nothing was applied or taken back. The person's files are unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The two commits hold the same files.
    Nothing,
    /// `git apply --check` refused: the files no longer match what the patch expects.
    Differs(String),
    /// Files changed after the apply.
    Edited(Vec<String>),
    Failed(String),
}

impl Refused {
    fn failed(error: impl std::fmt::Display) -> Self {
        Self::Failed(error.to_string())
    }
}

/// What the applied files looked like right after, so an undo can tell a later edit.
#[derive(Debug, Serialize, Deserialize)]
struct Applied {
    root: PathBuf,
    /// Path from the root and the hash of its content; `None` for a removed file.
    files: Vec<(String, Option<String>)>,
}

/// Whether an apply recorded in `keep` can be undone.
#[must_use]
pub fn can_undo(keep: &Path) -> bool {
    keep.join(RECORD).is_file()
}

/// Git's exit and its output, or its error text when it failed.
fn git(dir: &Path, args: &[&str]) -> Result<(bool, String), Refused> {
    let (code, out, err) = engine_output(dir, &[], args, Stdio::null()).map_err(Refused::failed)?;
    let done = code == Some(0);
    Ok((done, if done { out } else { err }.trim().to_owned()))
}

fn git_ok(dir: &Path, args: &[&str]) -> Result<String, Refused> {
    match git(dir, args)? {
        (true, out) => Ok(out),
        (false, why) => Err(Refused::Failed(why)),
    }
}

fn content_hash(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    let bytes = if meta.is_symlink() {
        fs::read_link(path)
            .ok()?
            .into_os_string()
            .into_encoded_bytes()
    } else if meta.is_file() {
        fs::read(path).ok()?
    } else {
        return None;
    };
    Some(sha256_hex(&bytes))
}

/// `git apply` of `patch` at `root`, only after its own check passed. Never `--3way`, which
/// writes into the person's index.
fn apply_patch(root: &Path, patch: &Path, reverse: bool) -> Result<(), Refused> {
    let patch = patch.to_string_lossy();
    let mut args = vec!["apply", "--whitespace=nowarn"];
    if reverse {
        args.push("--reverse");
    }
    let mut check = args.clone();
    check.extend(["--check", &patch]);
    if let (false, why) = git(root, &check)? {
        return Err(Refused::Differs(why));
    }
    args.push(&patch);
    git_ok(root, &args).map(drop)
}

/// Put what `tip` changes over `base` into the files of the checkout around `repo`, keeping
/// what an undo needs in `keep`. The count of changed files.
///
/// # Errors
///
/// Returns why nothing changed.
pub fn apply(repo: &Path, base: &str, tip: &str, keep: &Path) -> Result<usize, Refused> {
    let root = PathBuf::from(git_ok(repo, &["rev-parse", "--show-toplevel"])?);
    let patch = keep.join(PATCH);
    let output = format!("--output={}", patch.display());
    git_ok(
        &root,
        &[
            "diff-tree",
            "-r",
            "-p",
            "--binary",
            "--full-index",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            &output,
            base,
            tip,
        ],
    )?;
    let files = snapshot::changes(&root, base, tip).map_err(Refused::failed)?;
    if files.is_empty() {
        return Err(Refused::Nothing);
    }
    apply_patch(&root, &patch, false)?;
    let applied = Applied {
        files: files
            .into_iter()
            .map(|file| {
                let hash = content_hash(&root.join(&file.path));
                (file.path, hash)
            })
            .collect(),
        root,
    };
    let record = serde_json::to_vec(&applied).map_err(Refused::failed)?;
    fs::write(keep.join(RECORD), record).map_err(Refused::failed)?;
    Ok(applied.files.len())
}

/// Take the apply recorded in `keep` back, unless a file it changed was edited since.
///
/// # Errors
///
/// Returns why nothing changed.
pub fn undo(keep: &Path) -> Result<usize, Refused> {
    let record = fs::read(keep.join(RECORD)).map_err(Refused::failed)?;
    let applied: Applied = serde_json::from_slice(&record).map_err(Refused::failed)?;
    let edited: Vec<String> = applied
        .files
        .iter()
        .filter(|(path, hash)| content_hash(&applied.root.join(path)) != *hash)
        .map(|(path, _)| path.clone())
        .collect();
    if !edited.is_empty() {
        return Err(Refused::Edited(edited));
    }
    apply_patch(&applied.root, &keep.join(PATCH), true)?;
    fs::remove_file(keep.join(RECORD)).map_err(Refused::failed)?;
    Ok(applied.files.len())
}
