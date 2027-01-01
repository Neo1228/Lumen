//! Reading one file's unified diff with `git`.

use std::path::Path;
use std::time::Duration;

use super::DiffSource;
use crate::error::GitError;
use crate::scm::{git_line, git_text};

fn diff_args(
    source: &DiffSource,
    path: &str,
    old_path: Option<&str>,
    full_file: bool,
    ignore_ws: bool,
) -> Vec<String> {
    let context = if full_file { "-U999999" } else { "-U3" };
    let mut args: Vec<String> = [
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        context,
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .collect();
    if let DiffSource::Commit(id) = source {
        args = [
            "diff-tree",
            "-p",
            "--no-commit-id",
            "--root",
            "-M",
            "-m",
            "--first-parent",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            context,
        ]
        .iter()
        .map(|a| (*a).to_owned())
        .collect();
        args.push(id.clone());
    }
    match source {
        DiffSource::Unstaged => {}
        DiffSource::Staged => args.extend(["--cached".to_owned(), "-M".to_owned()]),
        DiffSource::Branch(base) => args.extend(["-M".to_owned(), format!("{base}...HEAD")]),
        DiffSource::Range { from, to } => {
            args.extend(["-M".to_owned(), from.clone(), to.clone()]);
        }
        DiffSource::Untracked
        | DiffSource::Commit(_)
        | DiffSource::Compare(_)
        | DiffSource::Turn(_)
        | DiffSource::All(_) => {}
    }
    if ignore_ws {
        args.push("-w".to_owned());
    }
    args.push("--".to_owned());
    args.extend(old_path.map(str::to_owned));
    args.push(path.to_owned());
    args
}

/// Read one file's diff. `git diff --no-index` exits 1 when the files differ, which is the
/// normal result for a file git does not track.
pub fn read_diff(
    root: &Path,
    source: &DiffSource,
    path: &str,
    old_path: Option<&str>,
    full_file: bool,
    ignore_ws: bool,
    timeout: Duration,
) -> Result<String, GitError> {
    if let DiffSource::Compare(text) | DiffSource::Turn(text) = source {
        let context = if full_file { usize::MAX / 4 } else { 3 };
        return Ok(super::unified_diff(path, &text.disk, &text.buffer, context));
    }
    if *source != DiffSource::Untracked {
        let args = diff_args(source, path, old_path, full_file, ignore_ws);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        return git_text(root, &refs, timeout);
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let context = if full_file { "-U999999" } else { "-U3" };
    let line = git_line(
        root,
        &[
            "diff",
            "--no-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            context,
            "--",
            null,
            path,
        ],
    );
    let (code, stdout, stderr) =
        lumen_common::proc::run_posix_bounded(root, &line, timeout).map_err(GitError::Shell)?;
    match code {
        Some(0 | 1) => Ok(stdout),
        _ => Err(GitError::Command(if stderr.trim().is_empty() {
            lumen_i18n::tr("korean.msg.git_diff_failed")
        } else {
            stderr.trim().to_owned()
        })),
    }
}
