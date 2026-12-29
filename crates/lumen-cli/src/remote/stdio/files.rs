//! Workspace, file, git and port operations of the stdio protocol.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Stdio;

use lumen_common::hash::sha256_hex;
use lumen_state::State;
use serde_json::{Value, json};

/// Longest file content returned by `read_file` or accepted by `write_file`.
pub(super) const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
/// Most directory entries returned by `list_dir`.
const MAX_DIR_ENTRIES: usize = 500;
/// Most workspace directories listed by `list_workspaces`.
const MAX_WORKSPACES: usize = 200;
/// Longest diff returned by `git_diff`.
const MAX_DIFF_BYTES: usize = 1024 * 1024;
/// Most changed files returned by `git_status`.
const MAX_STATUS_FILES: usize = 500;

pub(super) fn home_dir() -> Option<PathBuf> {
    lumen_core::proc::home_dir()
}

fn expand_path(raw: &str, base: &Path) -> PathBuf {
    if let Some(rest) = raw.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/'))
        && let Some(home) = home_dir()
    {
        return home.join(rest.trim_start_matches('/'));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

pub(super) fn list_workspaces(state: &State, root: Option<&str>) -> Result<Value, String> {
    let workspace = state.cwd().to_path_buf();
    let root_path = match root.map(str::trim).filter(|raw| !raw.is_empty()) {
        Some(raw) => expand_path(raw, &workspace),
        None => home_dir().unwrap_or_else(|| workspace.clone()),
    };
    let root_path = lumen_core::paths::canonicalize(&root_path)
        .map_err(|err| format!("{}: {err}", root_path.display()))?;
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let entries =
        std::fs::read_dir(&root_path).map_err(|err| format!("{}: {err}", root_path.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            dirs.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    let total = dirs.len();
    dirs.truncate(MAX_WORKSPACES);
    let mut workspaces: Vec<Value> = dirs
        .into_iter()
        .map(|(name, path)| {
            json!({"name": name, "path": path.display().to_string(), "active": path == workspace})
        })
        .collect();
    if !workspaces.iter().any(|item| {
        item.get("path").and_then(Value::as_str) == Some(workspace.to_string_lossy().as_ref())
    }) {
        let name = workspace
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| workspace.display().to_string());
        workspaces.insert(
            0,
            json!({"name": name, "path": workspace.display().to_string(), "active": true}),
        );
    }
    Ok(json!({
        "root": root_path.display().to_string(),
        "workspaces": workspaces,
        "truncated": total > MAX_WORKSPACES,
    }))
}

pub(super) fn open_workspace(state: &mut State, raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("path is required".into());
    }
    let base = state.cwd().to_path_buf();
    let candidate = expand_path(raw, &base);
    if !candidate.is_dir() {
        return Err(format!(
            "workspace is not a directory: {}",
            candidate.display()
        ));
    }
    let path = lumen_core::paths::canonicalize(&candidate)
        .map_err(|err| format!("{}: {err}", candidate.display()))?;
    state.set_headless_workspace(path.clone());
    Ok(json!({"workspace": path.display().to_string()}))
}

/// Resolve `raw` inside the active workspace; `..` and symlinks leaving it are refused.
fn resolve_in_workspace(state: &State, raw: &str) -> Result<PathBuf, String> {
    const ESCAPES: &str = "path escapes the workspace";
    let raw = raw.trim();
    let workspace = state.cwd().to_path_buf();
    if raw.split(['/', '\\']).any(|part| part == "..") || raw.contains('\0') {
        return Err(ESCAPES.into());
    }
    let candidate = if raw.is_empty() || raw == "." {
        workspace.clone()
    } else if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        workspace.join(raw)
    };
    let outside = !candidate.starts_with(&workspace);
    // Merely resolving a UNC path logs in to the named server, so refuse it unseen.
    if outside && is_unc_or_device(&candidate) {
        return Err(ESCAPES.into());
    }
    let path = match lumen_core::paths::canonicalize(&candidate) {
        Ok(path) => path,
        // Outside the workspace, "not found" would tell the caller what exists there.
        Err(_) if outside => return Err(ESCAPES.into()),
        Err(err) => return Err(format!("{}: {err}", candidate.display())),
    };
    if !path.starts_with(&workspace) {
        return Err(ESCAPES.into());
    }
    Ok(path)
}

/// A Windows path that names a network share or a device; never true elsewhere.
fn is_unc_or_device(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    )
}

fn relative(state: &State, path: &Path) -> String {
    path.strip_prefix(state.cwd())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

pub(super) fn list_dir(state: &State, raw: &str) -> Result<Value, String> {
    let path = resolve_in_workspace(state, raw)?;
    if !path.is_dir() {
        return Err(format!("not a directory: {}", path.display()));
    }
    let entries = std::fs::read_dir(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut items: Vec<(bool, String, Value)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let kind = if is_dir {
            "dir"
        } else if meta.file_type().is_symlink() {
            "link"
        } else {
            "file"
        };
        let child = entry.path();
        let rel = child
            .strip_prefix(state.cwd())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        items.push((
            !is_dir,
            name.clone(),
            json!({"name": name, "path": rel, "kind": kind, "size": meta.len()}),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let truncated = items.len() > MAX_DIR_ENTRIES;
    let entries: Vec<Value> = items
        .into_iter()
        .take(MAX_DIR_ENTRIES)
        .map(|(_, _, item)| item)
        .collect();
    Ok(json!({"path": relative(state, &path), "entries": entries, "truncated": truncated}))
}

pub(super) fn read_file(state: &State, raw: &str) -> Result<Value, String> {
    let path = resolve_in_workspace(state, raw)?;
    if !path.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .and_then(|file| file.take(MAX_READ_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("{}: {err}", path.display()))?;
    let size = std::fs::metadata(&path).map_or(bytes.len() as u64, |meta| meta.len());
    let truncated = bytes.len() as u64 > MAX_READ_BYTES;
    if truncated {
        bytes.truncate(MAX_READ_BYTES as usize);
    }
    let sha256 = sha256_hex(&bytes);
    let content = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        // A cut can split the last character.
        Err(err) if truncated && err.error_len().is_none() => {
            std::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return Err(format!("not UTF-8 text: {}", path.display())),
    };
    Ok(json!({
        "path": relative(state, &path),
        "size": size,
        "truncated": truncated,
        "content": content,
        "sha256": sha256,
    }))
}

/// Replace a file. With `expected`, only when the file still has that SHA-256, or for `absent`
/// only when there is no file.
pub(super) fn write_file(
    state: &State,
    raw: &str,
    content: Option<&str>,
    expected: Option<&str>,
) -> Result<Value, String> {
    let content = content.ok_or_else(|| "content is required".to_owned())?;
    if content.len() as u64 > MAX_READ_BYTES {
        return Err(format!("content is longer than {MAX_READ_BYTES} bytes"));
    }
    let path = match resolve_in_workspace(state, raw) {
        Ok(path) => path,
        // A file deleted on this host is written again, inside an existing folder.
        Err(err) => {
            let wanted = Path::new(raw.trim());
            let (Some(parent), Some(name)) = (wanted.parent(), wanted.file_name()) else {
                return Err(err);
            };
            let parent = resolve_in_workspace(state, &parent.to_string_lossy())?;
            let path = parent.join(name);
            if path.symlink_metadata().is_ok() {
                return Err(err);
            }
            path
        }
    };
    if path.is_dir() {
        return Err(format!("not a file: {}", path.display()));
    }
    if let Some(expected) = expected {
        let current = std::fs::read(&path).ok().map(|bytes| sha256_hex(&bytes));
        if current.as_deref().unwrap_or("absent") != expected {
            return Ok(json!({"conflict": true, "sha256": current}));
        }
    }
    lumen_core::fsutil::write_atomic(&path, content)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(json!({"conflict": false, "sha256": sha256_hex(content.as_bytes())}))
}

/// Run git in the workspace without the repository's own helpers (monitor, external diff).
pub(super) fn git(state: &State, args: &[&str]) -> Result<std::process::Output, String> {
    lumen_common::proc::command("git")
        .arg("-C")
        .arg(state.cwd())
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        // The messages are matched below, so they must not be translated.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("could not run git: {err}"))
}

pub(super) fn git_status(state: &State) -> Result<Value, String> {
    let output = git(state, &["status", "--porcelain=v1", "--branch", "-z"])?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        // Git words a `.git` link to a repository that is gone in either way.
        if error.contains("not a git repository") || error.contains("gitfile does not point") {
            return Ok(json!({"repo": false, "branch": "", "files": []}));
        }
        return Err(error.trim().to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut fields = text.split('\0');
    let mut branch = String::new();
    let mut files = Vec::new();
    let mut total = 0usize;
    while let Some(field) = fields.next() {
        if let Some(head) = field.strip_prefix("## ") {
            branch = head.to_owned();
            continue;
        }
        let (Some(code), Some(path)) = (field.get(..2), field.get(3..)) else {
            continue;
        };
        // A rename or copy is followed by the source path.
        let from = (code.starts_with('R') || code.starts_with('C'))
            .then(|| fields.next())
            .flatten();
        total += 1;
        if files.len() < MAX_STATUS_FILES {
            files.push(json!({"code": code, "path": path, "from": from}));
        }
    }
    // Paths are relative to the repository root; the workspace may be a folder below it.
    let prefix = git(state, &["rev-parse", "--show-prefix"])?;
    Ok(json!({
        "repo": true,
        "branch": branch,
        "files": files,
        "prefix": String::from_utf8_lossy(&prefix.stdout).trim(),
        "truncated": total > MAX_STATUS_FILES,
    }))
}

pub(super) fn git_diff(state: &State, path: &str) -> Result<Value, String> {
    let path = path.trim();
    // Without a first commit there is no HEAD to compare with.
    let has_head = git(state, &["rev-parse", "--verify", "-q", "HEAD"])?
        .status
        .success();
    let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    args.push(if has_head { "HEAD" } else { "--cached" });
    args.push("--");
    if !path.is_empty() {
        args.push(path);
    }
    let output = git(state, &args)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let mut bytes = output.stdout;
    let truncated = bytes.len() > MAX_DIFF_BYTES;
    bytes.truncate(MAX_DIFF_BYTES);
    Ok(json!({
        "diff": String::from_utf8_lossy(&bytes),
        "truncated": truncated,
    }))
}

/// Listening TCP ports of this host, those of the workspace first.
pub(super) fn ports(state: &State) -> Value {
    let inside: BTreeSet<u16> = lumen_workspace::ports::scan(&[state.cwd().to_path_buf()])
        .into_iter()
        .map(|port| port.listener.port)
        .collect();
    // A scan rooted at the filesystem root lists every process whose directory is readable.
    let mut ports = lumen_workspace::ports::scan(&[PathBuf::from(std::path::MAIN_SEPARATOR_STR)]);
    ports.dedup_by_key(|port| port.listener.port);
    ports.sort_by_key(|port| (!inside.contains(&port.listener.port), port.listener.port));
    let ports: Vec<Value> = ports
        .into_iter()
        .map(|port| {
            json!({
                "port": port.listener.port,
                "pid": port.listener.pid,
                "process": port.listener.process,
                "address": port.listener.address,
                "workspace": inside.contains(&port.listener.port),
            })
        })
        .collect();
    json!({"ports": ports})
}
