//! Quick Open file index and fuzzy ranking for Lumen.
//!
//! The index is intentionally small and bounded. It prefers `git ls-files`
//! when available, then falls back to a shallow directory walk. A second
//! shallow pass collects ignored/dotfile entries (`.env`, `.github/...`).

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

mod rank;

pub use rank::{fuzzy_score, rank, rank_until};

const MAX_GIT_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
const MAX_PRIMARY_PATHS: usize = 50_000;
const MAX_IGNORED_PATHS: usize = 250;
const PRIMARY_MAX_DEPTH: usize = 8;
const IGNORED_MAX_DEPTH: usize = 4;
const GIT_TIMEOUT: Duration = Duration::from_secs(5);
const GIT_OUTPUT_GRACE: Duration = Duration::from_millis(200);
const GIT_MAX_REVPARSE_BYTES: usize = 4096;

const SKIP_PRIMARY_DIRS: &[&str] = &[".git", "node_modules", "target", "dist", "build", "vendor"];
const SKIP_IGNORED_DIRS: &[&str] = &[".git", "node_modules", "target"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickIndex {
    pub tracked: Vec<String>,
    pub ignored: Vec<String>,
    /// True when the primary path list was bounded by `MAX_PRIMARY_PATHS`.
    pub truncated: bool,
}

/// Build a bounded index under `root`.
///
/// Paths are relative, use `/` separators, and never start with `./`.
pub fn build_index(root: &Path) -> QuickIndex {
    let mut tracked = git_files(root).unwrap_or_else(|| walk_primary(root));
    tracked.sort_by(|a, b| lumen_core::natural::natural_cmp(a, b));
    tracked.dedup();
    let truncated = tracked.len() > MAX_PRIMARY_PATHS;
    tracked.truncate(MAX_PRIMARY_PATHS);

    // A truncated workspace already paid for a full listing; skip the second ignored-file walk.
    let ignored = if truncated {
        Vec::new()
    } else {
        let tracked_set: HashSet<&str> = tracked.iter().map(String::as_str).collect();
        collect_ignored(root, &tracked_set)
    };

    QuickIndex {
        tracked,
        ignored,
        truncated,
    }
}

/// A Quick Open query split into a path query and an optional 1-based line (and column).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocationQuery {
    /// The path part the fuzzy ranker matches.
    pub query: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Split a trailing `:line` or `:line:column` (or `#Lline`) off a Quick Open query.
///
/// Digits after the last colon become a location only when a path precedes them, so a bare
/// numeric query still searches file names. `path:42` gives line 42, `path:42:7` gives line 42
/// and column 7.
#[must_use]
pub fn parse_location(raw: &str) -> LocationQuery {
    let trimmed = raw.trim();
    if let Some((path, rest)) = trimmed.rsplit_once("#L")
        && !path.is_empty()
        && let Ok(line) = rest.parse::<usize>()
        && line > 0
    {
        return LocationQuery {
            query: path.to_owned(),
            line: Some(line),
            column: None,
        };
    }
    let mut base = trimmed;
    let mut numbers: Vec<usize> = Vec::new();
    while numbers.len() < 2 {
        let Some((prefix, suffix)) = base.rsplit_once(':') else {
            break;
        };
        if prefix.is_empty() || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        let Ok(value) = suffix.parse::<usize>() else {
            break;
        };
        if value == 0 {
            break;
        }
        numbers.push(value);
        base = prefix;
    }
    match numbers.as_slice() {
        [] => LocationQuery {
            query: trimmed.to_owned(),
            line: None,
            column: None,
        },
        [line] => LocationQuery {
            query: base.to_owned(),
            line: Some(*line),
            column: None,
        },
        [column, line] => LocationQuery {
            query: base.to_owned(),
            line: Some(*line),
            column: Some(*column),
        },
        _ => LocationQuery {
            query: trimmed.to_owned(),
            line: None,
            column: None,
        },
    }
}

struct GitOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

fn run_git_bounded(root: &Path, args: &[&str], max_bytes: usize) -> Option<GitOutput> {
    let mut command = proc::git_command();
    command
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = proc::spawn_group(&mut command).ok()?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes,
            grace: GIT_OUTPUT_GRACE,
            timeout_grace: GIT_OUTPUT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() && !captured.incomplete => {
            Some(GitOutput {
                bytes: captured.stdout,
                truncated: captured.stdout_truncated,
            })
        }
        _ => None,
    }
}

fn git_files(root: &Path) -> Option<Vec<String>> {
    let toplevel = run_git_bounded(
        root,
        lumen_core::git::REV_PARSE_TOPLEVEL,
        GIT_MAX_REVPARSE_BYTES,
    )?;
    if toplevel.truncated {
        return None;
    }
    let reported = String::from_utf8_lossy(&toplevel.bytes).trim().to_owned();
    if reported.is_empty() {
        return None;
    }
    let reported_path = lumen_common::paths::canonicalize(&reported).ok()?;
    let root_path = lumen_common::paths::canonicalize(root).ok()?;
    if reported_path != root_path {
        return None;
    }
    let output = run_git_bounded(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        MAX_GIT_OUTPUT_BYTES,
    )?;
    let truncated = output.truncated;
    let bytes = output.bytes.as_slice();
    // Truncation may split a path or a UTF-8 character; drop the partial tail.
    let text = String::from_utf8_lossy(bytes);
    let valid_text = if truncated {
        match text.rfind('\0') {
            Some(index) => &text[..index],
            None => "",
        }
    } else {
        &text
    };
    let mut paths = Vec::new();
    for line in valid_text.split_terminator('\0') {
        if paths.len() >= MAX_PRIMARY_PATHS {
            break;
        }
        if let Some(path) = clean_relative_path(line) {
            if path
                .split('/')
                .any(|part| SKIP_PRIMARY_DIRS.contains(&part))
            {
                continue;
            }
            paths.push(path);
        }
    }
    Some(paths)
}

fn clean_relative_path(raw: &str) -> Option<String> {
    let path = raw.trim().replace('\\', "/");
    let path = path.trim_start_matches("./");
    let bytes = path.as_bytes();
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with('"')
        || path.contains(':')
        || path.contains('\0')
        || (bytes.len() >= 2 && bytes[1] == b':')
        || path
            .split('/')
            .any(|part| part == ".." || part == "." || part.is_empty())
    {
        return None;
    }
    Some(path.to_string())
}

fn walk_primary(root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    walk_primary_dir(root, root, 1, &mut paths);
    paths
}

fn walk_primary_dir(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if out.len() >= MAX_PRIMARY_PATHS || depth > PRIMARY_MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<_> = entries.filter_map(Result::ok).collect();
    children.sort_by_key(|entry| entry.file_name());
    for entry in children {
        if out.len() >= MAX_PRIMARY_PATHS {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        if file_type.is_dir() {
            if SKIP_PRIMARY_DIRS.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            if depth < PRIMARY_MAX_DEPTH {
                walk_primary_dir(root, &path, depth + 1, out);
            }
        } else if !name.starts_with('.') {
            out.push(rel);
        }
    }
}

fn collect_ignored(root: &Path, tracked: &HashSet<&str>) -> Vec<String> {
    let mut out = Vec::new();
    collect_ignored_dir(root, root, 1, tracked, &mut out);
    out.sort();
    out.dedup();
    out.truncate(MAX_IGNORED_PATHS);
    out
}

fn collect_ignored_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    tracked: &HashSet<&str>,
    out: &mut Vec<String>,
) {
    if out.len() >= MAX_IGNORED_PATHS || depth > IGNORED_MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<_> = entries.filter_map(Result::ok).collect();
    children.sort_by_key(|entry| entry.file_name());
    for entry in children {
        if out.len() >= MAX_IGNORED_PATHS {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        if file_type.is_dir() {
            if SKIP_IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            if depth < IGNORED_MAX_DEPTH {
                collect_ignored_dir(root, &path, depth + 1, tracked, out);
            }
            continue;
        }
        let hidden = name.starts_with('.') || rel.split('/').any(|part| part.starts_with('.'));
        if hidden && !tracked.contains(rel.as_str()) && !out.contains(&rel) {
            out.push(rel);
        }
    }
}

/// One workspace symbol row for Quick Open's `#` mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolHit {
    pub name: String,
    pub detail: String,
    pub path: String,
    pub line: usize,
    pub kind: &'static str,
}

/// Why a workspace symbol search could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolSearchError {
    /// `rg` (ripgrep) is not installed or not on `PATH`.
    MissingRipgrep,
    /// The search started but failed or timed out.
    Failed(String),
}

/// Search workspace symbols with ripgrep. Lines that look like definitions are kept; the
/// symbol name is the identifier around the match, and the kind comes from the declaration.
pub fn search_symbols(root: &Path, query: &str) -> Result<Vec<SymbolHit>, SymbolSearchError> {
    const MAX_SYMBOLS: usize = 24;
    let needle = query.trim();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let mut command = proc::command("rg");
    command
        .current_dir(root)
        .args([
            "--line-number",
            "--no-heading",
            "--color",
            "never",
            "--fixed-strings",
            "--ignore-case",
            "--max-count",
            "40",
            "--max-filesize",
            "1M",
            needle,
            ".",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match proc::spawn_group(&mut command) {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(SymbolSearchError::MissingRipgrep);
        }
        Err(err) => return Err(SymbolSearchError::Failed(err.to_string())),
    };
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: 2 * 1024 * 1024,
            grace: GIT_OUTPUT_GRACE,
            timeout_grace: GIT_OUTPUT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() || status.code() == Some(1) => {}
        WaitOutcome::Exited(status) => {
            return Err(SymbolSearchError::Failed(format!(
                "ripgrep exited with status {status}"
            )));
        }
        WaitOutcome::TimedOut => {
            return Err(SymbolSearchError::Failed("ripgrep timed out".to_owned()));
        }
        WaitOutcome::Failed(err) => {
            return Err(SymbolSearchError::Failed(err.to_string()));
        }
    }
    let text = String::from_utf8_lossy(&captured.stdout);
    let mut hits: Vec<SymbolHit> = Vec::new();
    for raw in text.lines() {
        let Some((path, rest)) = raw.split_once(':') else {
            continue;
        };
        let Some((line_text, content)) = rest.split_once(':') else {
            continue;
        };
        let Ok(line) = line_text.parse::<usize>() else {
            continue;
        };
        let path = path.trim_start_matches("./").replace('\\', "/");
        if path.is_empty() {
            continue;
        }
        let trimmed = content.trim();
        let kind = symbol_kind(trimmed);
        if kind.is_empty() {
            continue;
        }
        let name = symbol_name(trimmed, needle);
        if name.is_empty() {
            continue;
        }
        if hits
            .iter()
            .any(|hit| hit.path == path && hit.line == line && hit.name == name)
        {
            continue;
        }
        hits.push(SymbolHit {
            name,
            detail: lumen_core::textutil::head(trimmed, 120).to_owned(),
            path,
            line,
            kind,
        });
        if hits.len() >= MAX_SYMBOLS {
            break;
        }
    }
    Ok(hits)
}

fn symbol_kind(line: &str) -> &'static str {
    const KINDS: [(&str, &str); 13] = [
        ("fn ", "fn"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "trait"),
        ("impl ", "impl"),
        ("class ", "class"),
        ("function ", "function"),
        ("def ", "function"),
        ("interface ", "interface"),
        ("type ", "type"),
        ("const ", "constant"),
        ("let ", "variable"),
        ("export ", "symbol"),
    ];
    let stripped =
        line.trim_start_matches(|c: char| c == '#' || c == '/' || c == '*' || c.is_whitespace());
    for (prefix, kind) in KINDS {
        if stripped.starts_with(prefix) || stripped.contains(&format!(" {prefix}")) {
            return kind;
        }
    }
    ""
}

fn symbol_name(line: &str, needle: &str) -> String {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    let lower = line.to_lowercase();
    let at = lower.find(&needle.to_lowercase()).unwrap_or(0);
    let bytes = line.char_indices().collect::<Vec<_>>();
    let mut start = at.min(line.len());
    while start > 0 && !line.is_char_boundary(start) {
        start -= 1;
    }
    let before = line[..start]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident(*c))
        .last()
        .map_or(start, |(index, _)| index);
    let end = line[start..]
        .char_indices()
        .find(|(_, c)| !is_ident(*c))
        .map_or(line.len(), |(index, _)| start + index);
    let _ = bytes;
    line[before..end].trim().to_owned()
}

#[cfg(test)]
mod ranking_tests;
#[cfg(test)]
mod tests;
