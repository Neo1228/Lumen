//! `lumen workspace cleanup`: remove linked worktrees whose work is already merged.
//!
//! The same evidence as the app's cleanup dialog. Only worktrees that lose nothing are removed:
//! merged into the base branch, no uncommitted files, nothing unpushed and not locked.

use std::path::{Path, PathBuf};

use lumen_workspace::worktree_scan::{self, Evidence, WorktreeEntry};
use serde_json::{Value, json};

use super::groups::Out;
use super::{invalid_argument, spec};
use crate::error::CliError;

struct Candidate {
    root: PathBuf,
    entry: WorktreeEntry,
    keep: Vec<&'static str>,
}

fn keep_reasons(entry: &WorktreeEntry, evidence: &Evidence) -> Vec<&'static str> {
    let mut keep = Vec::new();
    if entry.locked {
        keep.push("locked");
    }
    if !evidence.merged {
        keep.push("not merged");
    }
    if evidence.dirty > 0 {
        keep.push("uncommitted changes");
    }
    if evidence.ignored_unknown || !evidence.ignored.is_empty() {
        keep.push("ignored files");
    }
    if evidence.ahead.is_some_and(|ahead| ahead > 0) {
        keep.push("unpushed commits");
    }
    keep
}

fn scan(repo: &Path) -> Result<Vec<Candidate>, CliError> {
    let failed =
        |err: lumen_workspace::WorkspaceError| CliError::coded("git_failed", err.to_string());
    let root = worktree_scan::main_checkout(repo).map_err(failed)?;
    let base = worktree_scan::default_base(&root);
    let here = std::env::current_dir().ok();
    let canonical =
        |path: &Path| lumen_core::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let root_key = canonical(&root);
    let mut found = Vec::new();
    for entry in worktree_scan::list(&root).map_err(failed)? {
        let path = canonical(&entry.path);
        if path == root_key || entry.bare {
            continue;
        }
        let mut keep = keep_reasons(&entry, &worktree_scan::evidence(&entry.path, &base));
        if here
            .as_deref()
            .is_some_and(|cwd| canonical(cwd).starts_with(&path))
        {
            keep.push("current directory");
        }
        found.push(Candidate {
            root: root.clone(),
            entry,
            keep,
        });
    }
    Ok(found)
}

pub(super) fn run(sub: &str, parsed: &spec::Parsed, out: Out) -> Result<i32, CliError> {
    let repo = match parsed.value("--repo") {
        Some(repo) => PathBuf::from(repo),
        None => std::env::current_dir().map_err(|err| CliError::coded("io", err.to_string()))?,
    };
    let apply = match sub {
        "preview" => false,
        "run" => true,
        other => {
            return Err(invalid_argument(format!(
                "unknown cleanup command '{other}'"
            )));
        }
    };
    let candidates = scan(&repo)?;
    let mut rows: Vec<Value> = Vec::new();
    let mut failures = 0usize;
    for candidate in &candidates {
        let path = candidate.entry.path.display().to_string();
        let mut outcome = if candidate.keep.is_empty() {
            "removable"
        } else {
            "kept"
        };
        let mut reason = candidate.keep.join(", ");
        if apply && candidate.keep.is_empty() {
            match worktree_scan::remove(
                &candidate.root,
                &candidate.entry.path,
                candidate.entry.branch.as_deref(),
                false,
            ) {
                Ok(()) => outcome = "removed",
                Err(err) => {
                    outcome = "failed";
                    reason = err.to_string();
                    failures += 1;
                }
            }
        }
        rows.push(json!({"path": path, "outcome": outcome, "reason": reason}));
    }
    if failures > 0 {
        let first = rows
            .iter()
            .find(|row| row["outcome"] == "failed")
            .and_then(|row| row["reason"].as_str())
            .unwrap_or("");
        return Err(CliError::coded(
            "git_failed",
            format!("{failures} worktree(s) could not be removed: {first}"),
        ));
    }
    out.emit(&json!({"worktrees": rows}), || {
        if rows.is_empty() {
            println!("no linked worktrees");
        }
        for row in &rows {
            println!(
                "{:<9} {}  {}",
                row["outcome"].as_str().unwrap_or(""),
                row["path"].as_str().unwrap_or(""),
                row["reason"].as_str().unwrap_or("")
            );
        }
    })
}
