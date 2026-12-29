//! Diff-based editing: unified diffs and search/replace blocks, fuzzy context matching,
//! atomic multi-file apply, and structured previews for approval cards.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::error::ToolError;
use super::fs_tools::{ToolOutcome, content_hash, is_executable, write_atomic};
use super::paths::{protected_write_target, resolve_tool_path};
use super::unseen::Content;
use crate::types::{
    ApprovalPreview, ChangeKind, ChangeKindLine, FileChange, FullDiff, PreviewFile, PreviewHunk,
    PreviewLine, Unseen,
};
use lumen_common::text_encoding::{self, Encoding};
use std::borrow::Cow;

/// Largest file a patch may edit.
const MAX_PATCH_FILE_BYTES: usize = 1_000_000;
/// Lines of preview kept per file before the preview is marked truncated.
const PREVIEW_MAX_LINES: usize = 800;
/// Files shown in one approval preview.
const PREVIEW_MAX_FILES: usize = 32;
/// Cells of the LCS table before falling back to one replace-all hunk.
const LCS_CELL_LIMIT: usize = 1_200_000;
/// Lines of context in generated preview hunks.
const PREVIEW_CONTEXT: usize = 3;

#[derive(Clone, Debug)]
struct UnifiedHunk {
    old_start: u32,
    header: String,
    lines: Vec<PreviewLine>,
}

#[derive(Clone, Debug)]
struct SearchBlock {
    old: String,
    new: String,
    replace_all: bool,
}

#[derive(Clone, Debug)]
enum OpKind {
    Unified {
        hunks: Vec<UnifiedHunk>,
        create: bool,
        delete: bool,
    },
    Blocks {
        path: String,
        blocks: Vec<SearchBlock>,
    },
    Create {
        path: String,
        content: String,
    },
    Delete {
        path: String,
    },
}

#[derive(Clone, Debug)]
struct FileOp {
    path: String,
    old_path: Option<String>,
    kind: OpKind,
}

struct FileState {
    requested: String,
    resolved: PathBuf,
    rel: Option<String>,
    original: Option<String>,
    current: Option<String>,
    kind: ChangeKind,
    /// How the file is encoded on disk, kept by the write; UTF-8 for a new one.
    encoding: Encoding,
    /// The file as it is on disk.
    before_bytes: Option<Vec<u8>>,
}

struct PlannedFile {
    state: FileState,
    after: Option<String>,
}

pub(super) struct PatchPlan {
    root: PathBuf,
    files: Vec<PlannedFile>,
    preview: ApprovalPreview,
}

pub(super) struct PatchResult {
    pub outcome: ToolOutcome,
    pub changes: Vec<FileChange>,
}

fn strip_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

fn parse_path_header(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let raw = raw
        .split('\t')
        .next()
        .unwrap_or(raw)
        .trim()
        .trim_matches('"');
    if raw.is_empty() || raw == "/dev/null" {
        return None;
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    Some(raw.to_owned())
}

fn parse_range(part: &str, sign: char) -> Option<(u32, u32)> {
    let body = part.strip_prefix(sign)?;
    let (start, count) = match body.split_once(',') {
        Some((start, count)) => (start, count),
        None => (body, "1"),
    };
    Some((start.parse().ok()?, count.parse().ok()?))
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let body = line.strip_prefix("@@ ")?;
    let end = body.find(" @@")?;
    let mut parts = body[..end].split_whitespace();
    let (old_start, old_count) = parse_range(parts.next()?, '-')?;
    let (new_start, new_count) = parse_range(parts.next()?, '+')?;
    Some((old_start, old_count, new_start, new_count))
}

fn unified_error(path: &str, message: impl AsRef<str>) -> ToolError {
    format!("apply_patch {path}: {}", message.as_ref()).into()
}

fn parse_unified_patch(text: &str) -> Result<Vec<FileOp>, ToolError> {
    let lines: Vec<&str> = text.lines().map(strip_cr).collect();
    let mut ops = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        if line.starts_with("diff --git ") || line.starts_with("index ") {
            index += 1;
            continue;
        }
        let Some(old_raw) = line.strip_prefix("--- ") else {
            if line.trim().is_empty() {
                index += 1;
                continue;
            }
            return Err(format!(
                "apply_patch: expected `--- old` or `+++ new` at line {}, found `{}`; use a unified diff or search/replace blocks",
                index + 1,
                crate::native::defs::escape_controls(line.trim())
            )
            .into());
        };
        let old_path = parse_path_header(old_raw);
        index += 1;
        let Some(new_raw) = lines.get(index).and_then(|l| l.strip_prefix("+++ ")) else {
            return Err(format!(
                "apply_patch: expected `+++ new` after `---` at line {}",
                index + 1
            )
            .into());
        };
        let new_path = parse_path_header(new_raw);
        index += 1;
        let create = old_path.is_none() && new_path.is_some();
        let delete = old_path.is_some() && new_path.is_none();
        let path = new_path.or_else(|| old_path.clone()).ok_or_else(|| {
            ToolError::Message("apply_patch: both --- and +++ are /dev/null".to_string())
        })?;
        let mut hunks = Vec::new();
        while index < lines.len() {
            let line = lines[index];
            if line.starts_with("--- ")
                || line.starts_with("diff --git ")
                || line.starts_with("*** ")
            {
                break;
            }
            let Some((old_start, old_count, new_start, new_count)) = parse_hunk_header(line) else {
                if line.starts_with("@@") {
                    return Err(unified_error(
                        &path,
                        format!("invalid hunk header at line {}: `{line}`", index + 1),
                    ));
                }
                if line.trim().is_empty() {
                    index += 1;
                    continue;
                }
                return Err(unified_error(
                    &path,
                    format!("unexpected line {}: `{}`", index + 1, line),
                ));
            };
            let header = line.to_owned();
            index += 1;
            let mut hunk_lines = Vec::new();
            let (mut seen_old, mut seen_new) = (0u32, 0u32);
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with("@@") || l.starts_with("diff --git ") || l.starts_with("*** ") {
                    break;
                }
                if l.starts_with('\\') {
                    index += 1;
                    continue;
                }
                let (kind, body) = match l.as_bytes().first() {
                    Some(b' ') => (ChangeKindLine::Context, &l[1..]),
                    Some(b'+') => (ChangeKindLine::Added, &l[1..]),
                    Some(b'-') => (ChangeKindLine::Removed, &l[1..]),
                    None => (ChangeKindLine::Context, ""),
                    Some(_) => {
                        return Err(unified_error(
                            &path,
                            format!(
                                "hunk `{header}` has an invalid line at {}: `{}` (lines need a leading space, +, or -)",
                                index + 1,
                                l
                            ),
                        ));
                    }
                };
                match kind {
                    ChangeKindLine::Context => {
                        seen_old += 1;
                        seen_new += 1;
                    }
                    ChangeKindLine::Added => seen_new += 1,
                    ChangeKindLine::Removed => seen_old += 1,
                }
                hunk_lines.push(PreviewLine {
                    kind,
                    old: None,
                    new: None,
                    text: body.to_owned(),
                });
                index += 1;
                if seen_old >= old_count && seen_new >= new_count {
                    // Consume a trailing `\ No newline` marker if present.
                    if lines.get(index).is_some_and(|l| l.starts_with('\\')) {
                        index += 1;
                    }
                    break;
                }
            }
            if seen_old != old_count || seen_new != new_count {
                return Err(unified_error(
                    &path,
                    format!(
                        "hunk `{header}` says -{old_start},{old_count} +{new_start},{new_count} but has {seen_old} old and {seen_new} new lines; fix the hunk counts"
                    ),
                ));
            }
            hunks.push(UnifiedHunk {
                old_start,
                header,
                lines: hunk_lines,
            });
        }
        ops.push(FileOp {
            path,
            old_path,
            kind: OpKind::Unified {
                hunks,
                create,
                delete,
            },
        });
    }
    if ops.is_empty() {
        return Err(
            "apply_patch: no unified diff file sections found; expected `--- a/path` and `+++ b/path`"
                .into(),
        );
    }
    Ok(ops)
}

fn parse_search_blocks(text: &str) -> Result<Vec<FileOp>, ToolError> {
    let lines: Vec<&str> = text.lines().map(strip_cr).collect();
    let mut ops: Vec<FileOp> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim_end();
        if trimmed == "*** Begin Patch" || trimmed == "*** End Patch" || trimmed.is_empty() {
            index += 1;
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("*** Add File:") {
            let path = path.trim();
            if path.is_empty() {
                return Err("apply_patch: `*** Add File:` needs a path".into());
            }
            index += 1;
            let mut content = String::new();
            while index < lines.len() && !lines[index].starts_with("*** ") {
                let raw = lines[index];
                let body = raw.strip_prefix('+').unwrap_or(raw);
                content.push_str(body);
                content.push('\n');
                index += 1;
            }
            ops.push(FileOp {
                path: path.to_owned(),
                old_path: None,
                kind: OpKind::Create {
                    path: path.to_owned(),
                    content,
                },
            });
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("*** Delete File:") {
            let path = path.trim();
            if path.is_empty() {
                return Err("apply_patch: `*** Delete File:` needs a path".into());
            }
            ops.push(FileOp {
                path: path.to_owned(),
                old_path: None,
                kind: OpKind::Delete {
                    path: path.to_owned(),
                },
            });
            index += 1;
            continue;
        }
        let Some(path) = trimmed.strip_prefix("*** Update File:") else {
            return Err(format!(
                "apply_patch: line {}: expected `*** Update File: path`, `*** Add File: path`, `*** Delete File: path`, or a unified diff",
                index + 1
            )
            .into());
        };
        let path = path.trim().to_owned();
        if path.is_empty() {
            return Err("apply_patch: `*** Update File:` needs a path".into());
        }
        index += 1;
        let mut blocks = Vec::new();
        while index < lines.len() && !lines[index].starts_with("*** ") {
            let search = lines[index].trim_end();
            if !(search.starts_with("<<<<<<<") || search == "------- SEARCH") {
                return Err(format!(
                    "apply_patch {path}: line {}: expected `<<<<<<< SEARCH`, found `{}`",
                    index + 1,
                    search
                )
                .into());
            }
            index += 1;
            let mut old_lines: Vec<&str> = Vec::new();
            let mut found_divider = false;
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with("=======") || l == "------- REPLACE" {
                    found_divider = true;
                    index += 1;
                    break;
                }
                if l.starts_with(">>>>>>>") || l.starts_with("*** ") {
                    return Err(format!(
                        "apply_patch {path}: search block starting near line {} has no `=======` divider",
                        index + 1
                    )
                    .into());
                }
                old_lines.push(l);
                index += 1;
            }
            if !found_divider {
                return Err(
                    format!("apply_patch {path}: search block has no `=======` divider").into(),
                );
            }
            let mut new_lines: Vec<&str> = Vec::new();
            let mut found_end = false;
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with(">>>>>>>") || l == "+++++++ END" {
                    found_end = true;
                    index += 1;
                    break;
                }
                if l.starts_with("*** ") {
                    break;
                }
                new_lines.push(l);
                index += 1;
            }
            if !found_end {
                return Err(format!(
                    "apply_patch {path}: search block has no `>>>>>>> REPLACE` terminator"
                )
                .into());
            }
            let old = join_block(&old_lines);
            let new = join_block(&new_lines);
            if old.is_empty() {
                return Err(
                    format!("apply_patch {path}: search block has an empty search text").into(),
                );
            }
            blocks.push(SearchBlock {
                old,
                new,
                replace_all: false,
            });
        }
        if blocks.is_empty() {
            return Err(format!(
                "apply_patch {path}: `*** Update File:` has no search/replace blocks"
            )
            .into());
        }
        ops.push(FileOp {
            path: path.clone(),
            old_path: None,
            kind: OpKind::Blocks { path, blocks },
        });
    }
    if ops.is_empty() {
        return Err("apply_patch: no search/replace blocks found".into());
    }
    Ok(ops)
}

fn join_block(lines: &[&str]) -> String {
    let mut out = lines.join("\n");
    if !lines.is_empty() {
        out.push('\n');
    }
    out
}

fn decode_patch_text(text: &str) -> Result<Vec<FileOp>, ToolError> {
    if text.trim().is_empty() {
        return Err("apply_patch: patch text is empty".into());
    }
    if text.contains("*** Update File:")
        || text.contains("*** Add File:")
        || text.contains("*** Delete File:")
        || text.contains("<<<<<<< SEARCH")
    {
        return parse_search_blocks(text);
    }
    let looks_unified = text.contains("@@")
        || text.lines().any(|l| l.starts_with("--- "))
            && text.lines().any(|l| l.starts_with("+++ "));
    if looks_unified {
        parse_unified_patch(text)
    } else {
        parse_search_blocks(text)
    }
}

fn pick_str<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| obj.get(*key).and_then(Value::as_str))
}

fn parse_edits_array(edits: &[Value]) -> Result<Vec<FileOp>, ToolError> {
    if edits.is_empty() {
        return Err("apply_patch: `edits` is empty".into());
    }
    let mut ops = Vec::new();
    for (index, entry) in edits.iter().enumerate() {
        entry.as_object().ok_or_else(|| {
            ToolError::Message(format!("apply_patch: edits[{index}] must be an object"))
        })?;
        let path = pick_str(entry, &["path", "file"])
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| {
                ToolError::Message(format!("apply_patch: edits[{index}] needs a `path`"))
            })?
            .to_owned();
        if let Some(blocks) = entry.get("blocks").and_then(Value::as_array) {
            let mut parsed = Vec::new();
            for (block_index, block) in blocks.iter().enumerate() {
                let old = pick_str(block, &["old_text", "search", "find", "old"])
                    .ok_or_else(|| {
                        ToolError::Message(format!(
                            "apply_patch: edits[{index}].blocks[{block_index}] needs `search` or `old_text`"
                        ))
                    })?
                    .to_owned();
                let new = pick_str(block, &["new_text", "replace", "replacement", "new"])
                    .ok_or_else(|| {
                        ToolError::Message(format!(
                            "apply_patch: edits[{index}].blocks[{block_index}] needs `replace` or `new_text`"
                        ))
                    })?
                    .to_owned();
                let replace_all = block
                    .get("replace_all")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                parsed.push(SearchBlock {
                    old,
                    new,
                    replace_all,
                });
            }
            if parsed.is_empty() {
                return Err(format!("apply_patch: edits[{index}].blocks is empty").into());
            }
            ops.push(FileOp {
                path: path.clone(),
                old_path: None,
                kind: OpKind::Blocks {
                    path,
                    blocks: parsed,
                },
            });
            continue;
        }
        let Some(old) = pick_str(entry, &["old_text", "search", "find", "old"]) else {
            return Err(format!(
                "apply_patch: edits[{index}] needs `old_text`/`search` and `new_text`/`replace` (or `blocks`)"
            )
            .into());
        };
        let Some(new) = pick_str(entry, &["new_text", "replace", "replacement", "new"]) else {
            return Err(format!("apply_patch: edits[{index}] needs `new_text`/`replace`").into());
        };
        if old.is_empty() {
            return Err(
                format!("apply_patch: edits[{index}] search text must not be empty").into(),
            );
        }
        let replace_all = entry
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        ops.push(FileOp {
            path: path.clone(),
            old_path: None,
            kind: OpKind::Blocks {
                path,
                blocks: vec![SearchBlock {
                    old: old.to_owned(),
                    new: new.to_owned(),
                    replace_all,
                }],
            },
        });
    }
    Ok(ops)
}

fn parse_apply_patch_args(args: &Value) -> Result<Vec<FileOp>, ToolError> {
    if let Some(text) = pick_str(args, &["patch", "diff", "input"]) {
        return decode_patch_text(text);
    }
    if let Some(edits) = args.get("edits").and_then(Value::as_array) {
        return parse_edits_array(edits);
    }
    let Some(path) = pick_str(args, &["path", "file"]).filter(|p| !p.trim().is_empty()) else {
        return Err(
            "apply_patch requires a `patch` string, an `edits` array, or `path` with `old_text`/`search` and `new_text`/`replace`"
                .into(),
        );
    };
    let Some(old) = pick_str(args, &["old_text", "search", "find", "old"]) else {
        return Err("apply_patch with `path` requires `old_text` or `search`".into());
    };
    let Some(new) = pick_str(args, &["new_text", "replace", "replacement", "new"]) else {
        return Err("apply_patch with `path` requires `new_text` or `replace`".into());
    };
    if old.is_empty() {
        return Err("apply_patch search text must not be empty".into());
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(vec![FileOp {
        path: path.to_owned(),
        old_path: None,
        kind: OpKind::Blocks {
            path: path.to_owned(),
            blocks: vec![SearchBlock {
                old: old.to_owned(),
                new: new.to_owned(),
                replace_all,
            }],
        },
    }])
}

fn normalize_blocks(raw: &str) -> Vec<String> {
    raw.lines().map(|line| strip_cr(line).to_owned()).collect()
}

fn normalized_line(line: &str, mode: u8) -> String {
    match mode {
        0 => line.to_owned(),
        1 => line.trim_end().to_owned(),
        2 => line.trim().to_owned(),
        _ => line.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

fn block_matches_at(lines: &[String], block: &[String], at: usize, mode: u8) -> bool {
    if at + block.len() > lines.len() {
        return false;
    }
    lines
        .iter()
        .skip(at)
        .zip(block.iter())
        .all(|(line, want)| normalized_line(line, mode) == normalized_line(want, mode))
}

/// Find `block` in `lines`; exact matches win, then progressively looser whitespace matching.
/// Within one mode the match nearest `expected` is chosen.
fn find_block(lines: &[String], block: &[String], expected: usize) -> Option<(usize, u8)> {
    if block.is_empty() {
        return Some((expected.min(lines.len()), 0));
    }
    let max = expected.min(lines.len());
    for mode in 0..=3 {
        let mut best: Option<usize> = None;
        for at in 0..=lines.len().saturating_sub(block.len()) {
            if block_matches_at(lines, block, at, mode) {
                let closer = best.is_none_or(|current| {
                    at.abs_diff(max) < current.abs_diff(max)
                        || (at.abs_diff(max) == current.abs_diff(max) && at < current)
                });
                if closer {
                    best = Some(at);
                    if at == max {
                        break;
                    }
                }
            }
        }
        if let Some(at) = best {
            return Some((at, mode));
        }
    }
    None
}

fn count_block_matches(lines: &[String], block: &[String], mode: u8) -> usize {
    if block.is_empty() || block.len() > lines.len() {
        return 0;
    }
    (0..=lines.len() - block.len())
        .filter(|at| block_matches_at(lines, block, *at, mode))
        .count()
}

fn nearby(lines: &[String], at: usize) -> String {
    if lines.is_empty() {
        return "(file is empty)".to_owned();
    }
    let start = at.saturating_sub(2).min(lines.len().saturating_sub(1));
    let end = (start + 5).min(lines.len());
    lines[start..end]
        .iter()
        .enumerate()
        .map(|(offset, line)| format!("{:>4}| {}", start + offset + 1, line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_eol(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

/// Run `edit` on `content` with LF line endings, then give every kept line its own ending back.
/// Lines the edit wrote take the file's majority ending.
fn keeping_eol(
    content: &str,
    edit: impl FnOnce(&str) -> Result<String, ToolError>,
) -> Result<String, ToolError> {
    if !content.contains("\r\n") {
        return edit(content);
    }
    let edited = edit(&content.replace("\r\n", "\n"))?;
    let before: Vec<(&str, &str)> = content.split_inclusive('\n').map(split_eol).collect();
    let after: Vec<(&str, &str)> = edited.split_inclusive('\n').map(split_eol).collect();
    let terminated = before.iter().filter(|(_, eol)| !eol.is_empty()).count();
    let crlf = before.iter().filter(|(_, eol)| *eol == "\r\n").count();
    let major = if crlf * 2 >= terminated { "\r\n" } else { "\n" };
    let texts = |lines: &[(&str, &str)]| -> Vec<String> {
        lines.iter().map(|(text, _)| (*text).to_owned()).collect()
    };
    let mut kept: Vec<Option<&str>> = vec![None; after.len()];
    if crlf != terminated {
        for (_, old, new) in lcs_ops(&texts(&before), &texts(&after)) {
            if let (Some(old), Some(new)) = (old, new)
                && let (Some((_, eol)), Some(slot)) = (before.get(old), kept.get_mut(new))
                && !eol.is_empty()
            {
                *slot = Some(eol);
            }
        }
    }
    let mut out = String::with_capacity(edited.len() + after.len());
    for ((text, eol), kept) in after.iter().zip(kept) {
        out.push_str(text);
        if !eol.is_empty() {
            out.push_str(kept.unwrap_or(major));
        }
    }
    Ok(out)
}

fn leading_ws(line: &str) -> &str {
    line.get(..line.len() - line.trim_start().len())
        .unwrap_or_default()
}

/// `new` moved from the indentation the search text used to the one the matched lines have.
fn reindent(new: &[String], old: &[String], found: &[String]) -> Vec<String> {
    let Some((want, have)) = old
        .iter()
        .zip(found)
        .find(|(want, _)| !want.trim().is_empty())
    else {
        return new.to_vec();
    };
    let (from, to) = (leading_ws(want), leading_ws(have));
    new.iter()
        .map(|line| match line.strip_prefix(from) {
            Some(rest) if !line.trim().is_empty() => format!("{to}{rest}"),
            _ => line.clone(),
        })
        .collect()
}

/// Replace the exact occurrences `at` of `old`. A one-line search that starts after a line's
/// indentation gives the further lines of `new` that indentation when they lack it.
fn replace_exact(text: &str, old: &str, new: &str, at: &[usize]) -> String {
    let one_line = !old.strip_suffix('\n').unwrap_or(old).contains('\n');
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for &start in at {
        let Some(head) = text.get(cursor..start) else {
            continue;
        };
        out.push_str(head);
        let line_start = text
            .get(..start)
            .and_then(|head| head.rfind('\n'))
            .map_or(0, |end| end + 1);
        let indent = text.get(line_start..start).unwrap_or_default();
        let shift = one_line
            && !indent.is_empty()
            && indent.trim().is_empty()
            && (old.starts_with(char::is_whitespace)
                || new
                    .lines()
                    .skip(1)
                    .any(|line| !line.trim().is_empty() && !line.starts_with(indent)));
        for (index, line) in new.split_inclusive('\n').enumerate() {
            if shift && index > 0 && !line.trim().is_empty() {
                out.push_str(indent);
            }
            out.push_str(line);
        }
        cursor = start + old.len();
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    out
}

fn apply_unified_hunks(
    content: &str,
    hunks: &[UnifiedHunk],
    path: &str,
) -> Result<String, ToolError> {
    keeping_eol(content, |text| apply_unified_hunks_lf(text, hunks, path))
}

fn apply_search_blocks(
    content: &str,
    blocks: &[SearchBlock],
    path: &str,
) -> Result<String, ToolError> {
    keeping_eol(content, |text| apply_search_blocks_lf(text, blocks, path))
}

fn apply_unified_hunks_lf(
    content: &str,
    hunks: &[UnifiedHunk],
    path: &str,
) -> Result<String, ToolError> {
    let trailing_newline = content.ends_with('\n');
    let mut lines: Vec<String> = content.lines().map(|l| strip_cr(l).to_owned()).collect();
    let mut cumulative: i64 = 0;
    for (hunk_index, hunk) in hunks.iter().enumerate() {
        let old_block: Vec<String> = hunk
            .lines
            .iter()
            .filter(|line| line.kind != ChangeKindLine::Added)
            .map(|line| line.text.clone())
            .collect();
        let expected = hunk.old_start.saturating_sub(1) as i64 + cumulative;
        let expected = expected.max(0) as usize;
        let at = if old_block.is_empty() {
            expected.min(lines.len())
        } else {
            match find_block(&lines, &old_block, expected) {
                Some((at, _)) => at,
                None => {
                    return Err(unified_error(
                        path,
                        format!(
                            "hunk {} `{}` did not match the file near line {} (tried exact and whitespace-insensitive matching). Re-read the file and regenerate the diff with current context.\nExpected:\n{}\nNearby file lines:\n{}",
                            hunk_index + 1,
                            hunk.header,
                            hunk.old_start,
                            old_block
                                .iter()
                                .enumerate()
                                .map(|(i, l)| format!("{:>4}| {}", i + 1, l))
                                .collect::<Vec<_>>()
                                .join("\n"),
                            nearby(&lines, expected)
                        ),
                    ));
                }
            }
        };
        // Context lines keep the file's own spelling (indentation, trailing space) when fuzzy
        // matching found them under a looser whitespace rule; only removed/added lines change.
        let mut replacement = Vec::new();
        let mut cursor = at;
        for line in &hunk.lines {
            match line.kind {
                ChangeKindLine::Context => {
                    replacement.push(
                        lines
                            .get(cursor)
                            .cloned()
                            .unwrap_or_else(|| line.text.clone()),
                    );
                    cursor += 1;
                }
                ChangeKindLine::Removed => {
                    cursor += 1;
                }
                ChangeKindLine::Added => replacement.push(line.text.clone()),
            }
        }
        let removed = old_block.len();
        let added = replacement.len();
        lines.splice(at..at + removed, replacement);
        cumulative += added as i64 - removed as i64;
    }
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    Ok(out)
}

fn apply_search_blocks_lf(
    content: &str,
    blocks: &[SearchBlock],
    path: &str,
) -> Result<String, ToolError> {
    let original_had_newline = content.ends_with('\n');
    let mut text = content.to_owned();
    for (block_index, block) in blocks.iter().enumerate() {
        let old_lines = normalize_blocks(&block.old);
        let new_text = if block.new.is_empty() {
            String::new()
        } else if block.new.ends_with('\n') {
            block.new.clone()
        } else {
            // A block replacement keeps the surrounding line's newline when the search had one.
            let mut out = block.new.clone();
            if original_had_newline || text.ends_with('\n') {
                out.push('\n');
            }
            out
        };
        let new_lines = normalize_blocks(&new_text);
        let trailing = text.ends_with('\n');
        let mut lines: Vec<String> = text.lines().map(|l| strip_cr(l).to_owned()).collect();
        // Text copied exactly, but not as whole lines, wins over whitespace-insensitive lines.
        let old = block.old.replace("\r\n", "\n");
        let whole_lines = find_block(&lines, &old_lines, 0).is_some_and(|(_, mode)| mode == 0);
        if !whole_lines && !old.is_empty() {
            let found: Vec<usize> = text.match_indices(&old).map(|(at, _)| at).collect();
            // Only indentation before a match means the line rules below place it better.
            let inside_line = found.iter().any(|&at| {
                let head = text.get(..at).unwrap_or_default();
                let head = head.rsplit('\n').next().unwrap_or_default();
                let tail = text.get(at + old.len()..).unwrap_or_default();
                !head.trim().is_empty()
                    || !(old.ends_with('\n')
                        || tail
                            .split('\n')
                            .next()
                            .unwrap_or_default()
                            .trim()
                            .is_empty())
            });
            if inside_line {
                if !block.replace_all && found.len() > 1 {
                    return Err(ambiguous(path, block_index, found.len()));
                }
                let mut new = block.new.replace("\r\n", "\n");
                if old.ends_with('\n') && !new.is_empty() && !new.ends_with('\n') {
                    new.push('\n');
                }
                text = replace_exact(&text, &old, &new, &found);
                continue;
            }
        }
        let (at, mode) = match find_block(&lines, &old_lines, 0) {
            Some((at, mode)) => (at, mode),
            None => {
                let hint = old_lines.first().cloned().unwrap_or_default();
                return Err(unified_error(
                    path,
                    format!(
                        "search block {} did not match (first line: `{}`). Re-read the file and copy the current text exactly.\nSearch text:\n{}\nFile starts with:\n{}",
                        block_index + 1,
                        crate::native::defs::escape_controls(&hint),
                        block.old.trim_end(),
                        nearby(&lines, 0)
                    ),
                ));
            }
        };
        if !block.replace_all {
            let matches = count_block_matches(&lines, &old_lines, mode);
            if matches > 1 {
                return Err(ambiguous(path, block_index, matches));
            }
        }
        if block.replace_all {
            let mut out: Vec<String> = Vec::with_capacity(lines.len());
            let mut cursor = 0usize;
            while cursor < lines.len() {
                if block_matches_at(&lines, &old_lines, cursor, mode) {
                    let found = lines.get(cursor..).unwrap_or_default();
                    if mode >= 2 {
                        out.extend(reindent(&new_lines, &old_lines, found));
                    } else {
                        out.extend(new_lines.iter().cloned());
                    }
                    cursor += old_lines.len();
                } else {
                    if let Some(line) = lines.get(cursor) {
                        out.push(line.clone());
                    }
                    cursor += 1;
                }
            }
            lines = out;
        } else {
            let replacement = if mode >= 2 {
                reindent(&new_lines, &old_lines, lines.get(at..).unwrap_or_default())
            } else {
                new_lines.clone()
            };
            lines.splice(at..at + old_lines.len(), replacement);
        }
        text = lines.join("\n");
        if trailing {
            text.push('\n');
        }
    }
    Ok(text)
}

fn ambiguous(path: &str, block_index: usize, matches: usize) -> ToolError {
    unified_error(
        path,
        format!(
            "search block {} matches {matches} places; include more surrounding lines or set replace_all",
            block_index + 1
        ),
    )
}

fn reject_symlink_request(root: &Path, requested: &str) -> Result<(), ToolError> {
    let raw = Path::new(requested);
    let mut current = if raw.is_absolute() {
        PathBuf::new()
    } else {
        root.to_path_buf()
    };
    for component in raw.components() {
        match component {
            std::path::Component::Normal(name) => {
                current.push(name);
                if let Ok(meta) = fs::symlink_metadata(&current)
                    && meta.file_type().is_symlink()
                {
                    return Err(format!("apply_patch refuses to edit symlink: {requested}").into());
                }
            }
            std::path::Component::CurDir => {}
            _ => {}
        }
    }
    Ok(())
}

fn reject_symlink_in_path(root: &Path, resolved: &Path) -> Result<(), ToolError> {
    let relative = resolved.strip_prefix(root).map_err(|_err| {
        ToolError::Message(format!(
            "path escapes workspace root: {}",
            resolved.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component.as_os_str());
        if let Ok(meta) = fs::symlink_metadata(&current)
            && meta.file_type().is_symlink()
        {
            return Err(format!("refusing to edit through symlink: {}", current.display()).into());
        }
    }
    Ok(())
}

fn workspace_relative(root: &Path, resolved: &Path) -> Option<String> {
    resolved
        .strip_prefix(root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty() && !rel.starts_with('/'))
}

fn read_current(path: &Path, display: &str) -> Result<Option<(String, Encoding)>, ToolError> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("apply_patch {display}: cannot inspect file: {err}").into()),
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("apply_patch {display}: refusing to edit a symlink target").into())
        }
        Ok(meta) if meta.is_dir() => {
            Err(format!("apply_patch {display}: target is a directory").into())
        }
        Ok(meta) if meta.len() > MAX_PATCH_FILE_BYTES as u64 => Err(format!(
            "apply_patch {display}: file is larger than {MAX_PATCH_FILE_BYTES} bytes"
        )
        .into()),
        Ok(_) => {
            let bytes = fs::read(path)
                .map_err(|err| format!("apply_patch {display}: cannot read file: {err}"))?;
            if bytes.len() > MAX_PATCH_FILE_BYTES {
                return Err(format!(
                    "apply_patch {display}: file is larger than {MAX_PATCH_FILE_BYTES} bytes"
                )
                .into());
            }
            let decoded = text_encoding::decode(&bytes).map_err(|_err| {
                format!(
                    "apply_patch {display}: file is not UTF-8 or UTF-16 text; patches support text files only"
                )
            })?;
            Ok(Some(decoded))
        }
    }
}

fn plan_patch(root: &Path, args: &Value, allow_outside: bool) -> Result<PatchPlan, ToolError> {
    let ops = parse_apply_patch_args(args)?;
    let mut order: Vec<String> = Vec::new();
    let mut states: HashMap<String, FileState> = HashMap::new();
    let mut current_content: HashMap<String, Option<String>> = HashMap::new();
    for (op_index, op) in ops.iter().enumerate() {
        let requested = match op.old_path.as_deref() {
            Some(old) if old != op.path => old,
            _ => &op.path,
        };
        if !allow_outside {
            reject_symlink_request(root, requested)?;
        }
        let resolved = resolve_tool_path(root, requested, allow_outside)?;
        if !allow_outside {
            if let Some(protected) = protected_write_target(root, requested, &resolved) {
                return Err(format!(
                    "apply_patch refuses to modify {protected} inside the workspace"
                )
                .into());
            }
            reject_symlink_in_path(root, &resolved)?;
        }
        if let Some(meta) = fs::symlink_metadata(&resolved).ok()
            && meta.file_type().is_symlink()
        {
            return Err(format!("apply_patch refuses to edit symlink: {}", requested).into());
        }
        let key = resolved.to_string_lossy().into_owned();
        if !states.contains_key(&key) {
            let read = read_current(&resolved, requested)?;
            let encoding = read.as_ref().map(|(_, encoding)| *encoding);
            let original = read.map(|(text, _)| text);
            let encoding = encoding.unwrap_or_default();
            let before_bytes = original
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding));
            states.insert(
                key.clone(),
                FileState {
                    requested: requested.to_owned(),
                    resolved: resolved.clone(),
                    rel: workspace_relative(root, &resolved),
                    original: original.clone(),
                    current: original.clone(),
                    kind: ChangeKind::Modified,
                    encoding,
                    before_bytes,
                },
            );
            current_content.insert(key.clone(), original);
            order.push(key.clone());
        }
        // Validate protected target for the destination path too (rename/new path).
        if !allow_outside {
            reject_symlink_request(root, &op.path)?;
        }
        let dest_resolved = resolve_tool_path(root, &op.path, allow_outside)?;
        if !allow_outside {
            if let Some(protected) = protected_write_target(root, &op.path, &dest_resolved) {
                return Err(format!(
                    "apply_patch refuses to modify {protected} inside the workspace"
                )
                .into());
            }
            reject_symlink_in_path(root, &dest_resolved)?;
        }
        let dest_key = dest_resolved.to_string_lossy().into_owned();
        if dest_key != key && !states.contains_key(&dest_key) {
            let read = read_current(&dest_resolved, &op.path)?;
            let encoding = read.as_ref().map(|(_, encoding)| *encoding);
            let original = read.map(|(text, _)| text);
            let encoding = encoding.unwrap_or_default();
            let before_bytes = original
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding));
            states.insert(
                dest_key.clone(),
                FileState {
                    requested: op.path.clone(),
                    resolved: dest_resolved.clone(),
                    rel: workspace_relative(root, &dest_resolved),
                    original: original.clone(),
                    current: original.clone(),
                    kind: ChangeKind::Modified,
                    encoding,
                    before_bytes,
                },
            );
            current_content.insert(dest_key.clone(), original);
            order.push(dest_key.clone());
        }
        let working_key = if dest_key == key {
            key.clone()
        } else {
            dest_key.clone()
        };
        let current = current_content.get(&working_key).cloned().flatten();
        let display = &op.path;
        let next: Option<String> = match &op.kind {
            OpKind::Unified {
                hunks,
                create,
                delete,
            } => {
                if *create {
                    if current.is_some() {
                        return Err(unified_error(
                            display,
                            "new-file diff targets a file that already exists",
                        ));
                    }
                    let mut out = String::new();
                    for hunk in hunks {
                        for line in &hunk.lines {
                            if line.kind != ChangeKindLine::Removed {
                                out.push_str(&line.text);
                                out.push('\n');
                            }
                        }
                    }
                    Some(out)
                } else if *delete {
                    let Some(existing) = current.as_deref() else {
                        return Err(unified_error(
                            display,
                            "delete diff targets a file that does not exist",
                        ));
                    };
                    if hunks.is_empty() {
                        None
                    } else {
                        let remaining = apply_unified_hunks(existing, hunks, display)?;
                        if remaining.trim().is_empty() {
                            None
                        } else {
                            return Err(unified_error(
                                display,
                                "delete hunk does not remove the whole file; regenerate the diff",
                            ));
                        }
                    }
                } else {
                    let Some(existing) = current.as_deref() else {
                        return Err(unified_error(
                            display,
                            "file does not exist; use `--- /dev/null` or `*** Add File:` to create it",
                        ));
                    };
                    Some(apply_unified_hunks(existing, hunks, display)?)
                }
            }
            OpKind::Blocks { path, blocks } => {
                let Some(existing) = current.as_deref() else {
                    return Err(unified_error(
                        path,
                        "file does not exist; use `*** Add File:` or a unified new-file diff to create it",
                    ));
                };
                Some(apply_search_blocks(existing, blocks, path)?)
            }
            OpKind::Create { path, content } => {
                if current.is_some() {
                    return Err(unified_error(
                        path,
                        "file already exists; use an update instead of create",
                    ));
                }
                let mut content = content.clone();
                if !content.is_empty() && !content.ends_with('\n') {
                    content.push('\n');
                }
                Some(content)
            }
            OpKind::Delete { path } => {
                if current.is_none() {
                    return Err(unified_error(path, "file does not exist"));
                }
                None
            }
        };
        if let Some(state) = states.get_mut(&working_key) {
            state.kind = match (state.original.is_some(), next.is_some()) {
                (false, true) => ChangeKind::Added,
                (true, false) => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            };
            state.current = next.clone();
        }
        current_content.insert(working_key, next);
        let _ = op_index;
    }

    let mut files = Vec::with_capacity(order.len());
    let mut preview_files = Vec::with_capacity(order.len());
    let mut truncated = false;
    let mut preview_lines = 0usize;
    for key in &order {
        let Some(mut state) = states.remove(key) else {
            continue;
        };
        let after = current_content
            .remove(key)
            .unwrap_or_else(|| state.original.clone());
        if state.original == after {
            continue;
        }
        state.kind = match (state.original.is_some(), after.is_some()) {
            (false, true) => ChangeKind::Added,
            (true, false) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        let after_copy = after.clone();
        let entry = PlannedFile { state, after };
        if preview_files.len() < PREVIEW_MAX_FILES {
            let file_index = preview_files.len();
            let mut preview = build_preview_file(
                file_index,
                &entry.state.requested,
                entry.state.kind,
                entry.state.original.as_deref(),
                after_copy.as_deref(),
                &entry.state.before_bytes,
            );
            let line_count: usize = preview.hunks.iter().map(|h| h.lines.len()).sum();
            if preview_lines + line_count > PREVIEW_MAX_LINES {
                let remaining = PREVIEW_MAX_LINES.saturating_sub(preview_lines);
                let mut kept = 0usize;
                preview.hunks.retain(|hunk| {
                    let keep = kept + hunk.lines.len() <= remaining;
                    if keep {
                        kept += hunk.lines.len();
                    }
                    keep
                });
                if preview.hunks.is_empty() && remaining > 0 {
                    // Keep a truncated first hunk so the card still shows the file change.
                    let mut first = build_preview_file(
                        file_index,
                        &entry.state.requested,
                        entry.state.kind,
                        entry.state.original.as_deref(),
                        after_copy.as_deref(),
                        &entry.state.before_bytes,
                    );
                    if let Some(hunk) = first.hunks.first_mut() {
                        hunk.lines.truncate(remaining);
                    }
                    first.hunks.truncate(1);
                    preview = first;
                }
                truncated = true;
            }
            preview_lines += preview.hunks.iter().map(|h| h.lines.len()).sum::<usize>();
            preview_files.push(preview);
        } else {
            truncated = true;
        }
        files.push(entry);
    }
    if files.is_empty() {
        return Err("apply_patch: patch makes no changes".into());
    }
    // Kept only for a cut preview: the whole change is built from these when someone reads it.
    let full = if truncated {
        full_diff(
            files
                .iter()
                .map(|file| Side {
                    unseen: None,
                    path: file.state.requested.clone(),
                    kind: file.state.kind,
                    before: file.state.original.clone(),
                    after: file.after.clone(),
                    before_bytes: file.state.before_bytes.clone(),
                })
                .collect(),
        )
    } else {
        FullDiff::default()
    };
    Ok(PatchPlan {
        root: root.to_path_buf(),
        files,
        preview: ApprovalPreview {
            files: preview_files,
            truncated,
            full,
        },
    })
}

/// Apply only the selected preview hunks of one file to its original content.
pub(super) fn apply_preview_selection(
    before: Option<&str>,
    preview: &ApprovalPreview,
    selected: &[String],
    full_after_hint: &str,
) -> Result<String, ToolError> {
    let Some(preview) = preview.complete() else {
        return Err("preview was truncated; approve or deny the whole change".into());
    };
    let Some(file) = preview.files.first() else {
        return Err("approval preview has no file".into());
    };
    if file.unseen.is_some() {
        return Err("part of the file is not shown; approve or deny the whole change".into());
    }
    let selected_hunks: Vec<&PreviewHunk> = file
        .hunks
        .iter()
        .filter(|hunk| selected.iter().any(|id| id == &hunk.id))
        .collect();
    if selected_hunks.is_empty() {
        return Err("no hunks were selected for approval".into());
    }
    match file.kind {
        ChangeKind::Added => {
            let mut lines = Vec::new();
            for hunk in &selected_hunks {
                for line in &hunk.lines {
                    if line.kind != ChangeKindLine::Removed {
                        lines.push(line.text.clone());
                    }
                }
            }
            keeping_eol(full_after_hint, |hint| {
                Ok(join_lines(&lines, hint.ends_with('\n')))
            })
        }
        ChangeKind::Deleted => {
            if selected_hunks.len() != file.hunks.len() {
                return Err("deleting a file requires approving the whole file".into());
            }
            Ok(String::new())
        }
        ChangeKind::Modified => {
            let original = before.unwrap_or("");
            let hunks: Vec<UnifiedHunk> = selected_hunks
                .iter()
                .map(|hunk| UnifiedHunk {
                    old_start: hunk.old_start,
                    header: hunk.header.clone(),
                    lines: hunk.lines.clone(),
                })
                .collect();
            apply_unified_hunks(original, &hunks, &file.path)
        }
    }
}

/// Content of one previewed file with only the `selected` hunks applied (external agent backends
/// that receive whole-file inputs use this to honour a partial approval).
pub(crate) fn apply_selected_hunks(
    before: Option<&str>,
    preview: &ApprovalPreview,
    selected: &[String],
    full_after: &str,
) -> Result<String, String> {
    apply_preview_selection(before, preview, selected, full_after).map_err(|err| err.to_string())
}

/// `diff` (hunks, with or without `---`/`+++` headers) applied to `before`, as the content the
/// change would leave. External agents describe an edit as a diff; this gives the "after" side
/// for an approval preview.
pub(crate) fn apply_diff_text(before: &str, diff: &str, path: &str) -> Result<String, String> {
    let with_headers = if diff.lines().any(|l| l.starts_with("--- ")) {
        diff.to_owned()
    } else {
        format!("--- a/{path}\n+++ b/{path}\n{diff}")
    };
    let ops = parse_unified_patch(&with_headers).map_err(|err| err.to_string())?;
    let mut content = before.to_owned();
    for op in ops {
        if let OpKind::Unified { hunks, .. } = op.kind {
            content = apply_unified_hunks(&content, &hunks, path).map_err(|err| err.to_string())?;
        }
    }
    Ok(content)
}

/// Every file the patch of `args` writes, moves included, however many there are.
pub(super) fn planned_paths(root: &Path, args: &Value) -> Vec<String> {
    plan_patch(root, args, true)
        .map(|plan| {
            plan.files
                .into_iter()
                .map(|file| file.state.requested)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn patch_preview(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<ApprovalPreview, ToolError> {
    Ok(plan_patch(root, args, allow_outside)?.preview)
}

fn join_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    out
}

type LcsOp = (u8, Option<usize>, Option<usize>);

/// The line operations that turn `old` into `new`. Files too long to compare whole are compared
/// between their first and last differing lines, so a small edit of a long file stays small.
fn lcs_ops(old: &[String], new: &[String]) -> Vec<LcsOp> {
    let cells = |a: usize, b: usize| (a + 1).saturating_mul(b + 1);
    if cells(old.len(), new.len()) <= LCS_CELL_LIMIT {
        return lcs_table_ops(old, new);
    }
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_mid, new_mid) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let middle = if cells(old_mid.len(), new_mid.len()) <= LCS_CELL_LIMIT {
        lcs_table_ops(old_mid, new_mid)
    } else {
        (0..old_mid.len())
            .map(|i| (1, Some(i), None))
            .chain((0..new_mid.len()).map(|j| (2, None, Some(j))))
            .collect()
    };
    let shifted = |index: Option<usize>| index.map(|index| index + head);
    let mut ops: Vec<LcsOp> = (0..head).map(|i| (0, Some(i), Some(i))).collect();
    ops.extend(
        middle
            .into_iter()
            .map(|(kind, i, j)| (kind, shifted(i), shifted(j))),
    );
    ops.extend((0..tail).map(|k| (0, Some(old.len() - tail + k), Some(new.len() - tail + k))));
    ops
}

fn lcs_table_ops(old: &[String], new: &[String]) -> Vec<LcsOp> {
    let cells = (old.len() + 1) * (new.len() + 1);
    let mut table = vec![0u32; cells];
    let width = new.len() + 1;
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let idx = i * width + j;
            table[idx] = if old[i] == new[j] {
                table[(i + 1) * width + (j + 1)].saturating_add(1)
            } else {
                table[(i + 1) * width + j].max(table[i * width + (j + 1)])
            };
        }
    }
    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            ops.push((0u8, Some(i), Some(j)));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + (j + 1)] {
            ops.push((1u8, Some(i), None));
            i += 1;
        } else {
            ops.push((2u8, None, Some(j)));
            j += 1;
        }
    }
    while i < old.len() {
        ops.push((1u8, Some(i), None));
        i += 1;
    }
    while j < new.len() {
        ops.push((2u8, None, Some(j)));
        j += 1;
    }
    ops
}

fn build_hunk(
    id: &str,
    ops: &[(u8, Option<usize>, Option<usize>)],
    old: &[String],
    new: &[String],
) -> PreviewHunk {
    let old_start = ops
        .iter()
        .find_map(|(_, o, _)| *o)
        .map(|o| o as u32 + 1)
        .unwrap_or(1);
    let new_start = ops
        .iter()
        .find_map(|(_, _, n)| *n)
        .map(|n| n as u32 + 1)
        .unwrap_or(1);
    let old_count = ops.iter().filter(|(_, o, _)| o.is_some()).count() as u32;
    let new_count = ops.iter().filter(|(_, _, n)| n.is_some()).count() as u32;
    let mut lines = Vec::with_capacity(ops.len());
    for (kind, oi, ni) in ops {
        let (kind, text) = match kind {
            0 => (
                ChangeKindLine::Context,
                old.get(oi.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
            1 => (
                ChangeKindLine::Removed,
                old.get(oi.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
            _ => (
                ChangeKindLine::Added,
                new.get(ni.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
        };
        lines.push(PreviewLine {
            kind,
            old: oi.map(|i| i as u32 + 1),
            new: ni.map(|i| i as u32 + 1),
            text,
        });
    }
    PreviewHunk {
        id: id.to_owned(),
        header: format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@"),
        old_start,
        old_count,
        new_start,
        new_count,
        lines,
    }
}

/// The line diff of one file's text before and after (`None` = the file does not exist), as the
/// hunks an approval card shows. Long diffs are cut and flagged `truncated`.
#[must_use]
pub fn text_diff_preview(path: &str, before: Option<&str>, after: Option<&str>) -> ApprovalPreview {
    single_file_preview(path, before, after, Encoding::Utf8)
}

pub(crate) fn single_file_preview(
    path: &str,
    before: Option<&str>,
    after: Option<&str>,
    encoding: Encoding,
) -> ApprovalPreview {
    let kind = match (before.is_some(), after.is_some()) {
        (false, true) => ChangeKind::Added,
        (true, false) => ChangeKind::Deleted,
        _ => ChangeKind::Modified,
    };
    let before_bytes = before.map(|text| text_encoding::encode(text, encoding));
    let mut file = build_preview_file(0, path, kind, before, after, &before_bytes);
    let total_lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    let mut truncated = false;
    if total_lines > PREVIEW_MAX_LINES {
        let mut kept = 0usize;
        file.hunks.retain(|hunk| {
            let keep = kept + hunk.lines.len() <= PREVIEW_MAX_LINES;
            if keep {
                kept += hunk.lines.len();
            }
            keep
        });
        if file.hunks.is_empty() {
            let mut first = build_preview_file(0, path, kind, before, after, &before_bytes);
            if let Some(hunk) = first.hunks.first_mut() {
                hunk.lines.truncate(PREVIEW_MAX_LINES);
            }
            first.hunks.truncate(1);
            file = first;
        }
        truncated = true;
    }
    let full = if truncated {
        full_diff(vec![Side {
            path: path.to_owned(),
            kind,
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
            before_bytes,
            unseen: None,
        }])
    } else {
        FullDiff::default()
    };
    ApprovalPreview {
        files: vec![file],
        truncated,
        full,
    }
}

/// One file of a change, as [`build_preview_file`] reads it.
pub(crate) struct Side {
    path: String,
    kind: ChangeKind,
    before: Option<String>,
    after: Option<String>,
    before_bytes: Option<Vec<u8>>,
    unseen: Option<Box<Unseen>>,
}

impl Side {
    /// The change of `path` from `before` to `after`. What is text is diffed; what cannot be
    /// drawn is described instead.
    pub(crate) fn of(path: &str, before: Content, after: Content) -> Self {
        let kind = match (&before, &after) {
            (Content::Absent, Content::Absent) => ChangeKind::Modified,
            (Content::Absent, _) => ChangeKind::Added,
            (_, Content::Absent) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        // The new content's reason is the one that matters when both sides have one.
        let opaque = [&after, &before].into_iter().find_map(|side| match side {
            Content::Opaque { why, media, .. } => Some((*why, *media)),
            _ => None,
        });
        let unseen = opaque.map(|(why, media)| {
            Box::new(Unseen {
                why,
                media: media.to_owned(),
                before: before.facts(),
                after: after.facts(),
            })
        });
        let owned = |side: Content| match side {
            Content::Text(text) | Content::Encoded(text, _) => Some(text),
            _ => None,
        };
        let encoding = before.encoding();
        let (before, after) = (owned(before), owned(after));
        Self {
            path: path.to_owned(),
            kind,
            before_bytes: before
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding)),
            before,
            after,
            unseen,
        }
    }

    /// An edit of which only the replaced fragment is known: the fragment's diff, under the
    /// description of the file it goes into when that file cannot be drawn.
    pub(crate) fn fragment(path: &str, old: &str, new: &str, base: &Content) -> Self {
        let mut side = Self::of(
            path,
            Content::Text(old.to_owned()),
            Content::Text(new.to_owned()),
        );
        side.kind = ChangeKind::Modified;
        if let Content::Opaque { why, media, facts } = base {
            side.unseen = Some(Box::new(Unseen {
                why: *why,
                media: (*media).to_owned(),
                before: facts.clone(),
                after: None,
            }));
        }
        side
    }

    fn file(&self, index: usize) -> PreviewFile {
        let mut file = build_preview_file(
            index,
            &self.path,
            self.kind,
            self.before.as_deref(),
            self.after.as_deref(),
            &self.before_bytes,
        );
        // A side that is not drawn would read as an empty one: no hunk stands for it.
        if self.unseen.is_some() && self.before.is_none() && self.after.is_none() {
            file.hunks.clear();
        }
        file.unseen.clone_from(&self.unseen);
        file
    }
}

/// Every file and hunk of `sides`, built on first use. A file keeps its place, so hunk ids are
/// the ones the cut preview used.
fn full_diff(sides: Vec<Side>) -> FullDiff {
    FullDiff::new(move || {
        Some(ApprovalPreview {
            files: sides
                .iter()
                .enumerate()
                .map(|(index, side)| side.file(index))
                .collect(),
            truncated: false,
            full: FullDiff::default(),
        })
    })
}

/// [`sides_preview`] of text files, one `(path, before, after)` each (`None` = absent).
#[cfg(test)]
pub(crate) fn multi_file_preview(
    files: &[(String, Option<String>, Option<String>)],
) -> ApprovalPreview {
    let side = |text: &Option<String>| text.clone().map_or(Content::Absent, Content::Text);
    sides_preview(
        files
            .iter()
            .map(|(path, before, after)| Side::of(path, side(before), side(after)))
            .collect(),
    )
}

/// The preview of several files at once. Hunk ids are `f<file>.h<n>`, so a decision can pick
/// hunks across files.
#[must_use]
pub(crate) fn sides_preview(sides: Vec<Side>) -> ApprovalPreview {
    let mut out = Vec::new();
    let mut truncated = sides.len() > PREVIEW_MAX_FILES;
    for (index, side) in sides.iter().take(PREVIEW_MAX_FILES).enumerate() {
        let file = side.file(index);
        let lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
        truncated |= lines > PREVIEW_MAX_LINES;
        out.push(file);
    }
    let full = if truncated {
        full_diff(sides)
    } else {
        FullDiff::default()
    };
    ApprovalPreview {
        files: out,
        truncated,
        full,
    }
}

pub(super) fn build_preview_file(
    file_index: usize,
    path: &str,
    kind: ChangeKind,
    before: Option<&str>,
    after: Option<&str>,
    before_bytes: &Option<Vec<u8>>,
) -> PreviewFile {
    let old_text = before.unwrap_or("");
    let new_text = after.unwrap_or("");
    let old: Vec<String> = old_text.lines().map(|l| strip_cr(l).to_owned()).collect();
    let new: Vec<String> = new_text.lines().map(|l| strip_cr(l).to_owned()).collect();
    let mut hunks = Vec::new();
    let ops = lcs_ops(&old, &new);
    let mut index = 0usize;
    while index < ops.len() {
        if ops[index].0 == 0 {
            index += 1;
            continue;
        }
        let mut start = index.saturating_sub(PREVIEW_CONTEXT);
        let mut end = index + 1;
        while end < ops.len() {
            if ops[end].0 != 0 {
                end += 1;
                continue;
            }
            let next_change = (end..ops.len()).find(|i| ops[*i].0 != 0);
            match next_change {
                Some(next) if next <= end + PREVIEW_CONTEXT * 2 => {
                    end = next + 1;
                }
                _ => break,
            }
        }
        end = (end + PREVIEW_CONTEXT).min(ops.len());
        if start > 0 {
            start = start.min(index);
        }
        let slice = &ops[start..end];
        let id = format!("f{file_index}.h{}", hunks.len());
        hunks.push(build_hunk(&id, slice, &old, &new));
        index = end;
    }
    // A create/delete with no context stays one hunk; a pure add/delete file always has a hunk.
    if hunks.is_empty() && (kind == ChangeKind::Added || kind == ChangeKind::Deleted) {
        hunks.push(PreviewHunk {
            id: format!("f{file_index}.h0"),
            header: format!("@@ -1,{} +1,{} @@", old.len(), new.len()),
            old_start: 1,
            old_count: old.len() as u32,
            new_start: 1,
            new_count: new.len() as u32,
            lines: Vec::new(),
        });
    }
    let added = hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == ChangeKindLine::Added)
        .count() as u32;
    let removed = hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == ChangeKindLine::Removed)
        .count() as u32;
    PreviewFile {
        path: path.to_owned(),
        kind,
        base_hash: before_bytes.as_deref().map(content_hash),
        added,
        removed,
        hunks,
        unseen: None,
    }
}

fn apply_selected_preview(
    planned: &PlannedFile,
    preview: Option<&PreviewFile>,
    selected: &[String],
) -> Result<Option<Option<String>>, ToolError> {
    let Some(preview) = preview else {
        return Err("apply_patch: this file has no preview hunks to select".into());
    };
    let selected_ids: Vec<&str> = preview
        .hunks
        .iter()
        .filter(|hunk| selected.iter().any(|id| id == &hunk.id))
        .map(|hunk| hunk.id.as_str())
        .collect();
    if selected_ids.is_empty() {
        return Ok(Some(planned.state.original.clone()));
    }
    let path = &planned.state.requested;
    match preview.kind {
        ChangeKind::Added => {
            let after = planned.after.as_deref().unwrap_or_default();
            let mut lines: Vec<String> = Vec::new();
            for hunk in &preview.hunks {
                if !selected_ids.contains(&hunk.id.as_str()) {
                    continue;
                }
                for line in &hunk.lines {
                    if line.kind != ChangeKindLine::Removed {
                        lines.push(line.text.clone());
                    }
                }
            }
            let content =
                keeping_eol(after, |after| Ok(join_lines(&lines, after.ends_with('\n'))))?;
            Ok(Some(Some(content)))
        }
        ChangeKind::Deleted => {
            let all_selected = preview
                .hunks
                .iter()
                .all(|hunk| selected_ids.contains(&hunk.id.as_str()));
            if !all_selected {
                return Err(format!(
                    "apply_patch {path}: deleting a file requires approving every hunk of the file"
                )
                .into());
            }
            Ok(Some(None))
        }
        ChangeKind::Modified => {
            let Some(original) = planned.state.original.as_deref() else {
                return Err(format!("apply_patch {path}: original file content is missing").into());
            };
            let hunks: Vec<UnifiedHunk> = preview
                .hunks
                .iter()
                .filter(|hunk| selected_ids.contains(&hunk.id.as_str()))
                .map(|hunk| UnifiedHunk {
                    old_start: hunk.old_start,
                    header: hunk.header.clone(),
                    lines: hunk.lines.clone(),
                })
                .collect();
            let updated = apply_unified_hunks(original, &hunks, path)?;
            Ok(Some(Some(updated)))
        }
    }
}

fn write_file_op(target: &Path, after: Option<&[u8]>, create_dirs: bool) -> std::io::Result<()> {
    match after {
        Some(bytes) => {
            if create_dirs
                && let Some(parent) = target.parent()
                && !parent.exists()
            {
                fs::create_dir_all(parent)?;
            }
            write_atomic(target, bytes)
        }
        None => match fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        },
    }
}

/// Lines added and removed between two versions of a file (`after` is `None` for a deletion).
#[must_use]
pub fn line_counts(before: &[u8], after: Option<&[u8]>) -> (u32, u32) {
    tally_change(
        &shown_text(before),
        &after.map(shown_text).unwrap_or_default(),
    )
}

/// `bytes` as text for line counting: decoded by their mark, lossy UTF-8 otherwise.
fn shown_text(bytes: &[u8]) -> Cow<'_, str> {
    text_encoding::decode(bytes).map_or_else(
        |_| String::from_utf8_lossy(bytes),
        |(text, _)| Cow::Owned(text),
    )
}

pub(super) fn tally_change(old: &str, new: &str) -> (u32, u32) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut removed = 0u32;
    let mut added = 0u32;
    let ops = lcs_ops(
        &old_lines
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>(),
        &new_lines
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>(),
    );
    for (kind, _, _) in ops {
        match kind {
            1 => removed = removed.saturating_add(1),
            2 => added = added.saturating_add(1),
            _ => {}
        }
    }
    (added, removed)
}

pub(super) fn apply_patch(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    selection: Option<&[String]>,
) -> PatchResult {
    let plan = match plan_patch(root, args, allow_outside) {
        Ok(plan) => plan,
        Err(err) => {
            return PatchResult {
                outcome: ToolOutcome::Error(err.to_string()),
                changes: Vec::new(),
            };
        }
    };
    let complete = selection.and_then(|_| plan.preview.complete());
    if let Some(ids) = selection {
        let Some(complete) = complete else {
            return PatchResult {
                outcome: ToolOutcome::Error(
                    "apply_patch preview was truncated; approve or deny the whole patch".to_owned(),
                ),
                changes: Vec::new(),
            };
        };
        let known: Vec<&str> = complete
            .files
            .iter()
            .flat_map(|file| file.hunks.iter().map(|hunk| hunk.id.as_str()))
            .collect();
        if let Some(unknown) = ids.iter().find(|id| !known.contains(&id.as_str())) {
            return PatchResult {
                outcome: ToolOutcome::Error(format!(
                    "apply_patch approval references unknown hunk `{unknown}`; re-run the edit"
                )),
                changes: Vec::new(),
            };
        }
    }
    // Compute the final bytes for each file (all files or selected preview hunks).
    type Target<'a> = (
        PathBuf,
        Option<String>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        &'a PlannedFile,
    );
    let mut targets: Vec<Target<'_>> = Vec::new();
    for (index, planned) in plan.files.iter().enumerate() {
        let display = &planned.state.requested;
        if let Some(ids) = selection {
            let shown = complete.and_then(|complete| complete.files.get(index));
            // The preview was built for the content approved; reject a concurrent edit.
            if let Some(preview) = shown
                && let Some(base) = preview.base_hash.as_deref()
            {
                let current_hash =
                    planned.state.original.as_deref().map(|text| {
                        content_hash(&text_encoding::encode(text, planned.state.encoding))
                    });
                if current_hash.as_deref() != Some(base) {
                    return PatchResult {
                        outcome: ToolOutcome::Error(format!(
                            "apply_patch {display}: file changed after the approval preview; re-run the edit"
                        )),
                        changes: Vec::new(),
                    };
                }
            }
            // Verify selected ids belong to this file or another file in the plan.
            match apply_selected_preview(planned, shown, ids) {
                Ok(Some(next)) => {
                    if next == planned.state.original {
                        continue;
                    }
                    let after_bytes = next
                        .as_ref()
                        .map(|text| text_encoding::encode_over(text, planned.state.encoding));
                    let before_bytes = planned.state.before_bytes.clone();
                    if after_bytes == before_bytes {
                        continue;
                    }
                    targets.push((
                        planned.state.resolved.clone(),
                        next,
                        before_bytes,
                        after_bytes,
                        planned,
                    ));
                }
                Ok(None) => continue,
                Err(err) => {
                    return PatchResult {
                        outcome: ToolOutcome::Error(err.to_string()),
                        changes: Vec::new(),
                    };
                }
            }
        } else {
            let after_bytes = planned
                .after
                .as_ref()
                .map(|text| text_encoding::encode_over(text, planned.state.encoding));
            let before_bytes = planned.state.before_bytes.clone();
            if after_bytes == before_bytes {
                continue;
            }
            targets.push((
                planned.state.resolved.clone(),
                planned.after.clone(),
                before_bytes,
                after_bytes,
                planned,
            ));
        }
    }
    if targets.is_empty() {
        return PatchResult {
            outcome: ToolOutcome::Done("apply_patch made no selected changes".to_owned()),
            changes: Vec::new(),
        };
    }
    // Apply all writes; on any failure restore what this call already changed.
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let executable: Vec<bool> = targets
        .iter()
        .map(|(path, ..)| is_executable(path))
        .collect();
    for (path, _, before, after, _) in &targets {
        let result = write_file_op(path, after.as_deref(), true);
        if let Err(err) = result {
            let mut rollback_failed = 0usize;
            for (done_path, old) in applied.iter().rev() {
                if write_file_op(done_path, old.as_deref(), true).is_err() {
                    rollback_failed += 1;
                }
            }
            let message = if rollback_failed == 0 {
                format!(
                    "apply_patch failed writing {}: {err}; earlier files were rolled back",
                    path.display()
                )
            } else {
                format!(
                    "apply_patch failed writing {}: {err}; rollback could not restore {rollback_failed} file(s)",
                    path.display()
                )
            };
            return PatchResult {
                outcome: ToolOutcome::Error(message),
                changes: Vec::new(),
            };
        }
        applied.push((path.clone(), before.clone()));
    }
    let mut changes = Vec::new();
    let mut summary = Vec::new();
    for ((_, next, before, after, planned), executable) in targets.iter().zip(executable) {
        let before_text = before.as_deref().map(shown_text).unwrap_or_default();
        let after_text = next.clone().unwrap_or_default();
        let (added, removed) = tally_change(&before_text, &after_text);
        if let Some(rel) = planned.state.rel.clone() {
            changes.push(FileChange {
                path: rel.clone(),
                before: before.clone().into(),
                after: after.clone().into(),
                added,
                removed,
                executable,
            });
            summary.push(format!("{rel} (+{added} -{removed})"));
        } else {
            summary.push(format!(
                "{} (+{added} -{removed})",
                planned.state.resolved.display()
            ));
        }
    }
    let text = format!(
        "applied patch to {}: {}",
        crate::count_noun(changes.len().max(summary.len()), "file", "files"),
        summary.join(", ")
    );
    let _ = &plan.root;
    PatchResult {
        outcome: ToolOutcome::Done(text),
        changes,
    }
}

/// `edit` accepts the same patch shapes as `apply_patch`, plus a single search/replace pair.
pub(super) fn plan_edit(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<ApprovalPreview, ToolError> {
    if args.get("patch").is_some()
        || args.get("diff").is_some()
        || args.get("edits").is_some()
        || args.get("blocks").is_some()
    {
        if args.get("blocks").and_then(Value::as_array).is_some() && args.get("path").is_none() {
            return Err("edit with `blocks` requires a `path`".into());
        }
        return patch_preview(root, args, allow_outside);
    }
    let Some(path) = pick_str(args, &["path", "file"]).filter(|p| !p.trim().is_empty()) else {
        return Err("edit requires `path`, `patch`, or `edits`".into());
    };
    if let Some(blocks) = args.get("blocks").and_then(Value::as_array) {
        let mut wrapped = serde_json::Map::new();
        wrapped.insert("path".into(), Value::String(path.to_owned()));
        wrapped.insert("blocks".into(), Value::Array(blocks.clone()));
        return patch_preview(root, &Value::Object(wrapped), allow_outside);
    }
    let Some(old) = pick_str(args, &["old_text", "search", "old_string", "find", "old"]) else {
        return Err("edit with `path` requires `old_text`/`search`/`old_string`".into());
    };
    let Some(new) = pick_str(
        args,
        &["new_text", "replace", "new_string", "replacement", "new"],
    ) else {
        return Err("edit with `path` requires `new_text`/`replace`/`new_string`".into());
    };
    if old.is_empty() {
        return Err("edit search text must not be empty".into());
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let payload = serde_json::json!({
        "path": path,
        "old_text": old,
        "new_text": new,
        "replace_all": replace_all,
    });
    patch_preview(root, &payload, allow_outside)
}

pub(super) fn apply_edit(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    selection: Option<&[String]>,
) -> PatchResult {
    if args.get("patch").is_some() || args.get("diff").is_some() || args.get("edits").is_some() {
        return apply_patch(root, args, allow_outside, selection);
    }
    if let Some(path) = pick_str(args, &["path", "file"]) {
        if let Some(blocks) = args.get("blocks").and_then(Value::as_array) {
            let payload = serde_json::json!({"path": path, "blocks": blocks});
            return apply_patch(root, &payload, allow_outside, selection);
        }
        let old = pick_str(args, &["old_text", "search", "old_string", "find", "old"]);
        let new = pick_str(
            args,
            &["new_text", "replace", "new_string", "replacement", "new"],
        );
        if let (Some(old), Some(new)) = (old, new) {
            let replace_all = args
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let payload = serde_json::json!({
                "path": path,
                "old_text": old,
                "new_text": new,
                "replace_all": replace_all,
            });
            return apply_patch(root, &payload, allow_outside, selection);
        }
    }
    PatchResult {
        outcome: ToolOutcome::Error(
            "edit requires `path` with `old_text`/`new_text`, `blocks`, or `patch`".to_owned(),
        ),
        changes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_root(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-patch", tag).canonical()
    }

    fn outcome_text(result: PatchResult) -> (String, &'static str, Vec<FileChange>) {
        let status = match &result.outcome {
            ToolOutcome::Done(_) => "done",
            ToolOutcome::Denied(_) => "denied",
            ToolOutcome::Error(_) => "error",
        };
        let text = match result.outcome {
            ToolOutcome::Done(t) | ToolOutcome::Denied(t) | ToolOutcome::Error(t) => t,
        };
        (text, status, result.changes)
    }

    #[test]
    fn unified_diff_creates_updates_and_deletes_atomically() {
        let root = find_root("unified");
        let _ = fs::write(root.join("a.txt"), "alpha\nbeta\ngamma\n");
        let _ = fs::write(root.join("gone.txt"), "bye\n");
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,4 @@\n alpha\n+inserted\n beta\n gamma\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+first\n+second\n--- a/gone.txt\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-bye\n";
        let result = apply_patch(&root, &serde_json::json!({"patch": patch}), false, None);
        let (text, status, changes) = outcome_text(result);
        assert_eq!(status, "done", "{text}");
        assert_eq!(changes.len(), 3);
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "alpha\ninserted\nbeta\ngamma\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).unwrap_or_default(),
            "first\nsecond\n"
        );
        assert!(!root.join("gone.txt").exists());
    }

    #[test]
    fn fuzzy_context_handles_whitespace_drift_and_bad_hunk_fails_atomically() {
        let root = find_root("fuzzy");
        let _ = fs::write(root.join("a.txt"), "  alpha  \n beta\n gamma\n");
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n alpha\n beta\n-gamma\n+delta\n";
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": patch}),
            false,
            None,
        ));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "  alpha  \n beta\ndelta\n"
        );

        let before = fs::read_to_string(root.join("a.txt")).unwrap_or_default();
        let bad = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n missing\n-delta\n+other\n";
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": bad}),
            false,
            None,
        ));
        assert_eq!(status, "error");
        assert!(text.contains("did not match"), "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            before
        );
    }

    #[test]
    fn search_replace_blocks_and_partial_hunk_approval() {
        let root = find_root("blocks");
        let _ = fs::write(
            root.join("b.txt"),
            "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\nthirteen\nfourteen\n",
        );
        let patch = "*** Update File: b.txt\n<<<<<<< SEARCH\none\n=======\nONE\n>>>>>>> REPLACE\n<<<<<<< SEARCH\nfourteen\n=======\nFOURTEEN\n>>>>>>> REPLACE\n";
        let preview =
            patch_preview(&root, &serde_json::json!({"patch": patch}), false).unwrap_or_default();
        assert_eq!(preview.files.len(), 1);
        assert_eq!(preview.files[0].hunks.len(), 2);
        let first = preview.files[0].hunks[0].id.clone();
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": patch}),
            false,
            Some(std::slice::from_ref(&first)),
        ));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("b.txt")).unwrap_or_default(),
            "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\nthirteen\nfourteen\n"
        );
    }

    #[test]
    fn edits_keep_crlf_and_per_line_endings() {
        let root = find_root("crlf");
        let _ = fs::write(root.join("a.txt"), "one\r\ntwo\r\nthree\r\n");
        let args = serde_json::json!({"path": "a.txt", "old_text": "two", "new_text": "2\n2b"});
        let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "one\r\n2\r\n2b\r\nthree\r\n"
        );
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n-one\n+1\n 2\n";
        let args = serde_json::json!({"patch": patch});
        let (text, status, _) = outcome_text(apply_patch(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "1\r\n2\r\n2b\r\nthree\r\n"
        );
        // A mixed file keeps the ending of every line the edit did not write.
        let _ = fs::write(root.join("m.txt"), "a\r\nb\nc\r\nd\r\n");
        let args = serde_json::json!({"path": "m.txt", "old_text": "d", "new_text": "D"});
        let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("m.txt")).unwrap_or_default(),
            "a\r\nb\nc\r\nD\r\n"
        );
    }

    #[test]
    fn edit_keeps_indentation_when_the_snippet_has_none() {
        let root = find_root("indent");
        let edit = |file: &str, old: &str, new: &str| {
            let _ = fs::write(root.join("a.py"), file);
            let args = serde_json::json!({"path": "a.py", "old_text": old, "new_text": new});
            let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
            assert_eq!(status, "done", "{text}");
            fs::read_to_string(root.join("a.py")).unwrap_or_default()
        };
        let file = "def f():\n    return None\n";
        assert_eq!(
            edit(file, "return None", "return 1"),
            "def f():\n    return 1\n"
        );
        assert_eq!(edit(file, "None", "1"), "def f():\n    return 1\n");
        assert_eq!(
            edit(file, "return None", "if x:\n    return 1"),
            "def f():\n    if x:\n        return 1\n"
        );
        assert_eq!(
            edit(
                "def f():\n    a = 1\n    return a\n",
                "a = 1\nreturn a",
                "a = 2\nreturn a"
            ),
            "def f():\n    a = 2\n    return a\n"
        );
    }

    #[test]
    fn symlink_targets_are_refused() {
        #[cfg(unix)]
        let root = find_root("symlink");
        let outside = find_root("symlink-outside");
        let _ = fs::write(outside.join("real.txt"), "old\n");
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(outside.join("real.txt"), root.join("link.txt"));
        #[cfg(unix)]
        {
            let patch = "--- a/link.txt\n+++ b/link.txt\n@@ -1,1 +1,1 @@\n-old\n+new\n";
            let (text, status, _) = outcome_text(apply_patch(
                &root,
                &serde_json::json!({"patch": patch}),
                false,
                None,
            ));
            assert_eq!(status, "error");
            assert!(text.contains("symlink"), "{text}");
            assert_eq!(
                fs::read_to_string(outside.join("real.txt")).unwrap_or_default(),
                "old\n"
            );
        }
    }
}

#[cfg(test)]
mod cut_selection_tests {
    use super::*;
    use serde_json::json;

    /// A change over the preview's cap can still be approved hunk by hunk: the hunks past the
    /// cap are applied or skipped by the same ids the whole diff shows.
    #[test]
    fn a_cut_preview_keeps_the_whole_change_and_applies_a_hunk_selection() {
        // Tools resolve against the canonical workspace root (`/tmp` is a link on macOS).
        let dir =
            lumen_common::testutil::TestDir::with_prefix("lumen-patch-cut", "select").canonical();
        let before: String = (0..600).map(|n| format!("line {n}\n")).collect();
        fs::write(dir.join("big.txt"), &before).expect("write");
        let added: String = (0..900).map(|n| format!("added {n}\n")).collect();
        let args = json!({"edits": [
            {"path": "big.txt", "old_text": "line 5\n", "new_text": "five\n"},
            {"path": "big.txt", "old_text": "line 500\n", "new_text": added},
        ]});
        let preview = patch_preview(&dir, &args, false).expect("preview");
        assert!(preview.truncated);
        let whole = preview.complete().expect("the rest");
        let lines: usize = whole.files[0].hunks.iter().map(|h| h.lines.len()).sum();
        assert!(lines > PREVIEW_MAX_LINES, "{lines}");
        let second = whole.files[0].hunks[1].id.clone();

        let done = apply_patch(&dir, &args, false, Some(&[second]));
        assert!(matches!(done.outcome, ToolOutcome::Done(_)));
        let after = fs::read_to_string(dir.join("big.txt")).expect("read");
        assert!(after.contains("line 5\n") && after.contains("added 899\n"));
    }
}
