//! Search, source control and worktree operations of the stdio protocol.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use lumen_common::secrets::outgoing::{COMMIT_MESSAGE, Outgoing, scan};
use lumen_common::secrets::scan::{Leak, Tier, scan_text};
use lumen_state::State;
use lumen_workspace::search::{SearchBackend, SearchEvent, SearchOptions, run_search};
use lumen_workspace::worktree::validate_branch_name;
use serde_json::{Value, json};

use super::files::git;

/// Most file names returned by `search_files`.
const MAX_FOUND_FILES: usize = 200;
/// Most matching lines returned by `search_text`.
const MAX_FOUND_LINES: usize = 200;
/// Longest search query accepted.
const MAX_QUERY_BYTES: usize = 500;
/// How long a text search may run before it is cut short.
const SEARCH_LIMIT: Duration = Duration::from_secs(10);
/// Most paths one stage or unstage request names.
const MAX_PATHS: usize = 500;
/// Longest commit message accepted.
const MAX_MESSAGE_BYTES: usize = 16 * 1024;
/// Most branches or worktrees returned.
const MAX_REFS: usize = 200;

fn query_of(raw: &str) -> Result<&str, String> {
    let query = raw.trim();
    if query.is_empty() {
        return Err("query is required".to_owned());
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err(format!("query is longer than {MAX_QUERY_BYTES} bytes"));
    }
    Ok(query)
}

/// Fuzzy search over the file names of the workspace.
pub(super) fn search_files(state: &State, query: &str) -> Result<Value, String> {
    let query = query_of(query)?;
    let index = lumen_workspace::quick::build_index(state.cwd());
    let mut paths = lumen_workspace::quick::rank(&index, query, &[], MAX_FOUND_FILES + 1);
    let truncated = index.truncated || paths.len() > MAX_FOUND_FILES;
    paths.truncate(MAX_FOUND_FILES);
    Ok(json!({"paths": paths, "truncated": truncated}))
}

/// Search the text of the workspace's files; credential files are skipped.
pub(super) fn search_text(state: &State, request: &Value) -> Result<Value, String> {
    let flag = |key: &str| request.get(key).and_then(Value::as_bool) == Some(true);
    let text = |key: &str| request.get(key).and_then(Value::as_str).unwrap_or("");
    let mut options = SearchOptions::new(query_of(text("query"))?);
    options.case_sensitive = flag("case_sensitive");
    options.whole_word = flag("whole_word");
    options.use_regex = flag("regex");
    options.include_pattern = text("include").to_owned();
    options.exclude_pattern = text("exclude").to_owned();
    options.max_results = MAX_FOUND_LINES;

    let cancel = Arc::new(AtomicBool::new(false));
    let (finished, watch) = mpsc::channel::<()>();
    let timer = Arc::clone(&cancel);
    let watchdog = std::thread::Builder::new()
        .name("lumen-remote-search".to_owned())
        .spawn(move || {
            if watch.recv_timeout(SEARCH_LIMIT) == Err(mpsc::RecvTimeoutError::Timeout) {
                timer.store(true, Ordering::SeqCst);
            }
        });
    let mut matches = Vec::new();
    let done = run_search(
        state.cwd(),
        &options,
        SearchBackend::Auto,
        &cancel,
        &mut |event| {
            let SearchEvent::Matches {
                path,
                matches: found,
            } = event
            else {
                return;
            };
            for hit in found {
                if matches.len() < MAX_FOUND_LINES {
                    matches.push(json!({
                        "path": path,
                        "line": hit.line,
                        "column": hit.column,
                        "text": hit.line_content,
                    }));
                }
            }
        },
    );
    drop(finished);
    drop(watchdog);
    if let Some(error) = done.error {
        return Err(error);
    }
    Ok(json!({
        "matches": matches,
        "truncated": done.truncated || cancel.load(Ordering::SeqCst),
    }))
}

/// Run git and require success; the error is git's own message.
fn run(dir: &State, args: &[&str]) -> Result<String, String> {
    let output = git(dir, args)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let text = if stderr.trim().is_empty() {
            String::from_utf8_lossy(&output.stdout)
        } else {
            stderr
        };
        return Err(text.trim().chars().take(600).collect());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Paths named by a stage or unstage request, relative to the repository root.
fn paths_of(request: &Value) -> Result<Vec<String>, String> {
    let paths: Vec<String> = request
        .get("paths")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if paths.len() > MAX_PATHS {
        return Err(format!("more than {MAX_PATHS} paths"));
    }
    let outside = |path: &String| {
        path.is_empty()
            || path.contains('\0')
            // `has_root`: on Windows `/x` is not absolute, yet it leaves the repository.
            || Path::new(path).has_root()
            || Path::new(path).is_absolute()
            || path.split(['/', '\\']).any(|part| part == "..")
    };
    if paths.iter().any(outside) {
        return Err("path escapes the repository".to_owned());
    }
    Ok(paths)
}

fn toplevel(state: &State) -> Result<String, String> {
    Ok(run(state, &["rev-parse", "--show-toplevel"])?
        .trim_end_matches(['\n', '\r'])
        .to_owned())
}

/// `git_stage` and `git_unstage`: the named `paths`, or everything with `all`.
pub(super) fn stage(state: &State, request: &Value, unstage: bool) -> Result<Value, String> {
    let paths = paths_of(request)?;
    let all = request.get("all").and_then(Value::as_bool) == Some(true);
    if paths.is_empty() && !all {
        return Err("paths is required".to_owned());
    }
    let root = toplevel(state)?;
    // Git's paths are relative to the repository root, and are never patterns.
    let mut args = vec!["-C", root.as_str(), "--literal-pathspecs"];
    // Without a first commit there is no HEAD to reset to.
    let has_head = git(state, &["rev-parse", "--verify", "-q", "HEAD"])?
        .status
        .success();
    if !unstage {
        args.extend(["add", "-A"]);
    } else if has_head {
        args.extend(["reset", "-q"]);
    } else {
        args.extend(["rm", "--cached", "-r", "-q"]);
    }
    args.push("--");
    if !all {
        args.extend(paths.iter().map(String::as_str));
    } else if unstage && !has_head {
        args.push(".");
    }
    run(state, &args)?;
    Ok(json!({}))
}

/// Commit what is staged with `message`.
pub(super) fn commit(state: &State, message: &str) -> Result<Value, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("message is required".to_owned());
    }
    if message.len() > MAX_MESSAGE_BYTES {
        return Err(format!("message is longer than {MAX_MESSAGE_BYTES} bytes"));
    }
    refuse_secrets(state, message)?;
    run(state, &["commit", "-q", "-m", message])?;
    let line = run(state, &["log", "-1", "--format=%h%x09%s"])?;
    let (hash, subject) = line.trim().split_once('\t').unwrap_or((line.trim(), ""));
    Ok(json!({"commit": hash, "subject": subject}))
}

/// The remote protocol has no way past the secret gate: the desktop asks, a terminal does not
/// scan.
fn refuse_secrets(state: &State, message: &str) -> Result<(), String> {
    let mut leaks = scan(state.cwd(), Outgoing::Staged)?.leaks;
    scan_text(COMMIT_MESSAGE, 1, message, &mut leaks);
    let found: Vec<String> = leaks
        .iter()
        .filter(|leak| leak.tier == Tier::Certain)
        .take(5)
        .map(Leak::label)
        .collect();
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "commit stopped, secret found in {}; if it is intended, commit from the desktop app or a terminal",
        found.join(", ")
    ))
}

/// Local branches, the checked-out one named in `current` (empty when detached).
pub(super) fn branches(state: &State) -> Result<Value, String> {
    let text = run(
        state,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(HEAD)%(refname:short)",
            "refs/heads",
        ],
    )?;
    let mut current = String::new();
    let mut names = Vec::new();
    for line in text.lines() {
        let mut chars = line.chars();
        let head = chars.next() == Some('*');
        let name = chars.as_str();
        if head {
            name.clone_into(&mut current);
        }
        if names.len() < MAX_REFS {
            names.push(name.to_owned());
        }
    }
    Ok(json!({"current": current, "branches": names}))
}

/// Check out `branch`, creating it from the current commit with `create`.
pub(super) fn switch(state: &State, branch: &str, create: bool) -> Result<Value, String> {
    validate_branch_name(branch)?;
    let mut args = vec!["switch", "-q"];
    if create {
        args.push("-c");
    }
    args.push(branch);
    run(state, &args)?;
    Ok(json!({"branch": branch}))
}

/// One entry of `git worktree list --porcelain`.
struct Listed {
    path: String,
    branch: String,
    head: String,
}

fn list_worktrees(state: &State) -> Result<Vec<Listed>, String> {
    let text = run(state, &["worktree", "list", "--porcelain"])?;
    let mut entries: Vec<Listed> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            entries.push(Listed {
                path: path.to_owned(),
                branch: String::new(),
                head: String::new(),
            });
        } else if let Some(entry) = entries.last_mut() {
            if let Some(head) = line.strip_prefix("HEAD ") {
                entry.head = head.chars().take(8).collect();
            } else if let Some(branch) = line.strip_prefix("branch ") {
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .clone_into(&mut entry.branch);
            }
        }
    }
    Ok(entries)
}

/// The repository's worktrees; the first is the main checkout.
pub(super) fn worktrees(state: &State) -> Result<Value, String> {
    let entries = list_worktrees(state)?;
    let open = canonical(Path::new(&toplevel(state)?));
    let worktrees: Vec<Value> = entries
        .into_iter()
        .take(MAX_REFS)
        .enumerate()
        .map(|(index, entry)| {
            json!({
                "active": canonical(Path::new(&entry.path)) == open,
                "main": index == 0,
                "path": entry.path,
                "branch": entry.branch,
                "head": entry.head,
            })
        })
        .collect();
    Ok(json!({"worktrees": worktrees}))
}

fn canonical(path: &Path) -> PathBuf {
    lumen_core::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Create a worktree on a new (or existing) `branch`, placed as this host's settings say.
pub(super) fn create_worktree(
    state: &State,
    data_dir: &Path,
    request: &Value,
) -> Result<Value, String> {
    let text = |key: &str| {
        request
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
    };
    let branch = text("branch");
    validate_branch_name(branch)?;
    let name: String = branch
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let root = list_worktrees(state)?
        .into_iter()
        .next()
        .map(|entry| canonical(Path::new(&entry.path)))
        .ok_or_else(|| "not a git repository".to_owned())?;
    let settings = lumen_workspace::repo_config::load(&root);
    let base = match text("base") {
        "" => settings.default_base.trim(),
        base => base,
    };
    let spec = lumen_workspace::worktree_scan::CreateSpec {
        name,
        branch: branch.to_owned(),
        base: base.to_owned(),
        fetch: false,
        sparse: Vec::new(),
        include_globs: settings.include_globs.clone(),
        placement: lumen_workspace::placement::load(data_dir),
        home: lumen_core::proc::home_dir(),
    };
    let path =
        lumen_workspace::worktree_scan::create(&root, &spec).map_err(|err| err.to_string())?;
    let path = canonical(&path);
    let (data, dest, on) = (data_dir.to_path_buf(), path.clone(), branch.to_owned());
    // The phone or desktop at the other end does not wait for the plugins of this host.
    std::thread::spawn(move || crate::cli::tell_plugins(&data, &root, &dest, &on));
    Ok(json!({"path": path.display().to_string(), "branch": branch}))
}
