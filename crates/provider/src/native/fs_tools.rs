use super::error::ToolError;
use super::unseen::{Content, PREVIEW_TEXT_LIMIT};
use crate::config::{truncate_bytes, truncate_chars};
use crate::native::defs::{LIST_LIMIT, arg_str};
use crate::native::paths::{is_secret_path, protected_write_target, resolve_tool_path};
use lumen_common::text_encoding::{self, Encoding};
use lumen_workspace::search::{
    LinePattern, SearchBackend, SearchEvent, SearchOptions, repo_map, run_search,
};
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Largest read_file response (bytes) before truncation.
const FILE_READ_LIMIT: usize = 65_536;
/// Lines and bytes `read_file` returns when the model names no range.
const READ_PAGE_LINES: usize = 500;
const READ_PAGE_BYTES: usize = 16 * 1024;
/// Most directory entries list_dir reports before truncating.
const MAX_LIST_ENTRIES: usize = 1_000;
/// Largest file read_file accepts for a full rewrite or write_file content, in bytes.
pub(super) const MAX_FILE_CONTENT_BYTES: usize = 1_000_000;
/// Largest file search_files scans, in bytes.
const MAX_SEARCH_FILE_BYTES: u64 = 262_144;
/// Longest search_files match line shown, in characters.
const MAX_SEARCH_LINE_CHARS: usize = 200;
/// Most search_files matches returned before truncation.
const MAX_SEARCH_RESULTS: usize = 200;
/// Longest path shown in a tool refusal message, in characters.
const PATH_DISPLAY_CHARS: usize = 120;
static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Whether the file at `path` can be run as a program; always false where files carry no mode.
pub(super) fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Write `contents` to a unique sibling temp file, fsync it, then rename it over `target`, so a
/// crash leaves either the old file or the new one and never a truncated one.
pub(super) fn write_atomic(target: &Path, contents: &[u8]) -> std::io::Result<()> {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut opened = None;
    let mut tmp = PathBuf::new();
    for _ in 0..16 {
        let sequence = TMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut name = OsString::from(".");
        name.push(target.file_name().unwrap_or_default());
        name.push(format!(".tmp-{}-{sequence}", std::process::id()));
        let candidate = parent.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                opened = Some(file);
                tmp = candidate;
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    let Some(mut file) = opened else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create a unique temporary file",
        ));
    };
    let outcome = (|| -> std::io::Result<()> {
        file.write_all(contents)?;
        if let Ok(meta) = fs::metadata(target) {
            let _ = file.set_permissions(meta.permissions());
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, target)?;
        sync_parent(target);
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    outcome
}

fn sync_parent(target: &Path) {
    #[cfg(unix)]
    if let Some(parent) = target.parent()
        && let Ok(dir) = fs::File::open(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = target;
}
/// Most lines a ranged `read_file` returns in one call.
const READ_MAX_LINES: usize = 2_000;
/// Longest single line `read_file` shows as one row. A longer one is cut, and says so; stored
/// text of an earlier request continues on the next row instead.
const READ_LINE_BYTES: usize = 8 * 1024;
/// Default result cap for `glob`; larger values clamp to [`GLOB_MAX_LIMIT`].
const GLOB_DEFAULT_RESULTS: usize = 200;
const GLOB_MAX_LIMIT: usize = 1_000;
/// Directories `glob` does not descend into unless the pattern names them; hidden directories are
/// always skipped, like `search_files`.
const SKIPPED_DIRS: [&str; 5] = ["target", "node_modules", "dist", "build", "vendor"];

pub(crate) enum ToolOutcome {
    Done(String),
    Denied(String),
    Error(String),
}

pub(super) fn tool_list_dir(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let path = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let entries = match fs::read_dir(&target) {
        Ok(iter) => iter,
        Err(err) => return ToolOutcome::Error(format!("list_dir failed: {err}")),
    };
    let mut names: Vec<String> = Vec::new();
    let mut truncated = false;
    for entry in entries {
        if names.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        match entry {
            Ok(entry) => {
                let name = entry.file_name().to_string_lossy().to_string();
                match entry.file_type() {
                    Ok(ft) if ft.is_dir() => names.push(format!("{name}/")),
                    _ => names.push(name),
                }
            }
            Err(err) => return ToolOutcome::Error(format!("list_dir failed: {err}")),
        }
    }
    names.sort();
    if truncated {
        names.push("… [more entries truncated]".to_string());
    }
    if names.is_empty() {
        return ToolOutcome::Done("(empty directory)".to_string());
    }
    ToolOutcome::Done(truncate_bytes(&names.join("\n"), LIST_LIMIT))
}

fn optional_line_arg(args: &Value, key: &str) -> Result<Option<usize>, ToolError> {
    let Some(value) = args.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let Some(number) = value.as_u64() else {
        return Err(format!("read_file {key} must be a positive integer").into());
    };
    if number == 0 {
        return Err(format!("read_file {key} must be at least 1").into());
    }
    Ok(Some(usize::try_from(number).unwrap_or(usize::MAX)))
}

/// Read at most one row into `line` without letting an unterminated giant line grow the buffer.
/// With `split` the rest of an over-long line is the next row, cut between characters;
/// otherwise it is dropped and a note says how much.
fn read_bounded_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    split: bool,
) -> std::io::Result<usize> {
    line.clear();
    let mut limited = reader.take(READ_LINE_BYTES as u64);
    let read = limited.read_until(b'\n', line)?;
    if read == 0 {
        return Ok(0);
    }
    if line.last() != Some(&b'\n') && line.len() >= READ_LINE_BYTES {
        if split {
            while let Some(&byte) = reader.fill_buf()?.first()
                && byte & 0xC0 == 0x80
            {
                line.push(byte);
                reader.consume(1);
            }
        } else {
            // Do not show half a character where the cap fell inside one.
            let partial = match std::str::from_utf8(line) {
                Err(err) if err.error_len().is_none() => line.len() - err.valid_up_to(),
                _ => 0,
            };
            line.truncate(line.len() - partial);
            let left = drain_line_rest(reader)? + partial;
            if left > 0 {
                line.extend_from_slice(format!(" … [line cut: {left} bytes left]\n").as_bytes());
            }
        }
    }
    Ok(read)
}

/// Skip to the next line. Returns how many bytes of this one were dropped.
fn drain_line_rest(reader: &mut impl BufRead) -> std::io::Result<usize> {
    let mut dropped = 0;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(dropped);
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            reader.consume(position + 1);
            return Ok(dropped + position);
        }
        let consume = available.len();
        dropped += consume;
        reader.consume(consume);
    }
}

/// The text of `bytes` and its encoding; `None` when they are not text. UTF-16 holding NUL
/// characters counts as binary, as a UTF-8 file with them does in previews.
fn marked_text(bytes: &[u8]) -> Option<(String, Encoding)> {
    text_encoding::decode(bytes)
        .ok()
        .filter(|(text, _)| !text.contains('\0'))
}

/// The file at `target` as `read_file` shows it: UTF-8 without a byte order mark. UTF-8 files
/// are streamed; UTF-16 text is decoded whole.
fn open_text(target: &Path) -> std::io::Result<Box<dyn BufRead>> {
    let mut file = fs::File::open(target)?;
    let mut head = Vec::new();
    (&mut file).take(3).read_to_end(&mut head)?;
    let encoding = text_encoding::detect(&head);
    file.seek(std::io::SeekFrom::Start(0))?;
    if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) {
        let mut bytes = Vec::new();
        (&mut file)
            .take(PREVIEW_TEXT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PREVIEW_TEXT_LIMIT {
            return Err(std::io::Error::other(format!(
                "UTF-16 file is larger than {PREVIEW_TEXT_LIMIT} bytes"
            )));
        }
        // Broken UTF-16 is shown as any other binary file is.
        let shown = marked_text(&bytes).map_or(bytes, |(text, _)| text.into_bytes());
        return Ok(Box::new(Cursor::new(shown)));
    }
    file.seek(std::io::SeekFrom::Start(encoding.bom().len() as u64))?;
    Ok(Box::new(BufReader::new(file)))
}

/// `read_file` with optional 1-based `offset` and `limit`. A ranged read streams the file so a
/// large file can be inspected without loading it whole; lines are returned numbered.
fn tool_read_file_range(
    target: &Path,
    path: &str,
    offset: Option<usize>,
    limit: Option<usize>,
    split: bool,
) -> ToolOutcome {
    let offset = offset.unwrap_or(1);
    let limit = limit.unwrap_or(READ_MAX_LINES).clamp(1, READ_MAX_LINES);
    let mut reader = match open_text(target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut line = Vec::new();
    let mut out = String::new();
    let mut number = 0usize;
    let mut kept = 0usize;
    let mut truncated = false;
    loop {
        match read_bounded_line(&mut reader, &mut line, split) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
        }
        number = number.saturating_add(1);
        if number < offset {
            continue;
        }
        if truncated || kept >= limit {
            // Keep counting, so the footer can name the file's length.
            truncated = true;
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\n', '\r']);
        let row = format!("{number:>5}| {text}\n");
        if out.len().saturating_add(row.len()) > FILE_READ_LIMIT {
            truncated = true;
            continue;
        }
        out.push_str(&row);
        kept = kept.saturating_add(1);
    }
    if kept == 0 {
        return ToolOutcome::Done(format!("(no content from line {offset} in {path})"));
    }
    if truncated {
        out.push_str(&page_footer(offset, kept, number));
        out.push('\n');
    }
    ToolOutcome::Done(out)
}

pub(super) fn tool_read_file(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return ToolOutcome::Error("read_file requires a non-empty path".to_string());
    };
    let offset = match optional_line_arg(args, "offset") {
        Ok(value) => value,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let limit = match optional_line_arg(args, "limit") {
        Ok(value) => value,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    // Text cut from an earlier request: its store sits outside the workspace and may itself be
    // under a secret-looking folder, and all of it has been in this conversation already.
    let shaken = path.starts_with(crate::spill::SCHEME);
    let target = if shaken {
        match crate::spill::resolve(path) {
            Some(stored) => stored,
            None => return ToolOutcome::Error(format!("read_file: nothing is stored at {path}")),
        }
    } else {
        match resolve_tool_path(root, path, allow_outside) {
            Ok(p) => p,
            // The full output of a command this process ran may always be read back.
            Err(err) => match super::shell::saved_output(path) {
                Some(saved) => saved,
                None => return ToolOutcome::Error(err.to_string()),
            },
        }
    };
    if !shaken && !allow_outside && is_secret_path(&target) {
        return ToolOutcome::Denied(secret_refusal("read_file", path));
    }
    if offset.is_some() || limit.is_some() {
        return tool_read_file_range(&target, path, offset, limit, shaken);
    }
    let reader = match open_text(&target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut limited = reader.take((READ_PAGE_BYTES as u64) + 1);
    let mut bytes = Vec::new();
    if let Err(err) = limited.read_to_end(&mut bytes) {
        return ToolOutcome::Error(format!("read_file failed: {err}"));
    }
    let fits = bytes.len() <= READ_PAGE_BYTES
        && bytes.iter().filter(|byte| **byte == b'\n').count() <= READ_PAGE_LINES;
    if fits {
        return ToolOutcome::Done(String::from_utf8_lossy(&bytes).into_owned());
    }
    read_first_page(&target, path, shaken)
}

fn page_footer(first: usize, kept: usize, total: usize) -> String {
    let last = first + kept.saturating_sub(1);
    format!(
        "… [truncated] lines {first}-{last} of {total}; continue with offset={}",
        last + 1
    )
}

/// The start of a file too long for one reply: whole lines, then the file's length and where
/// to continue.
fn read_first_page(target: &Path, path: &str, split: bool) -> ToolOutcome {
    let mut reader = match open_text(target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut line = Vec::new();
    let mut out = String::new();
    let (mut total, mut kept) = (0usize, 0usize);
    loop {
        match read_bounded_line(&mut reader, &mut line, split) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
        }
        total += 1;
        if kept + 1 < total || kept >= READ_PAGE_LINES {
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        if out.len() + text.len() <= READ_PAGE_BYTES {
            out.push_str(&text);
            kept += 1;
        }
    }
    if kept == 0 {
        return ToolOutcome::Done(format!(
            "(line 1 of {path} is longer than {READ_PAGE_BYTES} bytes; read it with offset=1)"
        ));
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&page_footer(1, kept, total));
    ToolOutcome::Done(out)
}

fn secret_refusal(tool: &str, path: &str) -> String {
    format!(
        "{tool} refuses {}: it looks like a credentials file. Ask the user to paste what you need, or run in Full mode",
        truncate_chars(path, PATH_DISPLAY_CHARS)
    )
}

fn protected_refusal(tool: &str, protected: &str) -> String {
    format!("{tool} refuses to modify {protected} inside the workspace")
}

/// Stable FNV-1a 64-bit content hash used as a lightweight edit snapshot anchor.
pub(crate) fn content_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 1469598103934665603;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("{hash:016x}")
}

fn check_expected_hash(target: &Path, args: &Value, tool: &str) -> Result<(), ToolError> {
    let Some(expected) = arg_str(args, "expected_hash").filter(|h| !h.trim().is_empty()) else {
        return Ok(());
    };
    let metadata = fs::metadata(target)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    if metadata.len() > FILE_READ_LIMIT as u64 {
        return Err(format!(
            "{tool} could not hash {}: file exceeds {} bytes",
            target.display(),
            FILE_READ_LIMIT
        )
        .into());
    }
    let file = fs::File::open(target)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((FILE_READ_LIMIT as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    if bytes.len() > FILE_READ_LIMIT {
        return Err(format!(
            "{tool} could not hash {}: file exceeds {FILE_READ_LIMIT} bytes",
            target.display()
        )
        .into());
    }
    let actual = content_hash(&bytes);
    if actual != expected.trim() {
        return Err(format!(
            "hash mismatch for {}: expected {expected}, actual {actual}",
            target.display()
        )
        .into());
    }
    Ok(())
}

pub(super) fn tool_file_hash(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return ToolOutcome::Error("file_hash requires a non-empty path".to_string());
    };
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    if !allow_outside && is_secret_path(&target) {
        return ToolOutcome::Denied(secret_refusal("file_hash", path));
    }
    let metadata = match fs::metadata(&target) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return ToolOutcome::Error("file_hash target is not a file".to_string()),
        Err(err) => return ToolOutcome::Error(format!("file_hash failed: {err}")),
    };
    if metadata.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return ToolOutcome::Error("file_hash refuses files over 1 MB".to_string());
    }
    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(err) => return ToolOutcome::Error(format!("file_hash read failed: {err}")),
    };
    ToolOutcome::Done(format!(
        "hash={} size={} path={}",
        content_hash(&bytes),
        bytes.len(),
        target.display()
    ))
}

/// A file-writing tool's result plus the change record for checkpoints.
pub(super) struct FileToolRun {
    pub outcome: ToolOutcome,
    pub change: Option<crate::types::FileChange>,
}

fn relative_for_change(root: &Path, target: &Path) -> Option<String> {
    target
        .strip_prefix(root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty() && !rel.starts_with('/'))
        .filter(|rel| !rel.split('/').any(|part| part == ".."))
}

fn bounded_old_bytes(target: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(target).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return None;
    }
    fs::read(target).ok()
}

fn file_change(
    root: &Path,
    target: &Path,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
) -> Option<crate::types::FileChange> {
    let (added, removed) =
        super::patch::line_counts(before.as_deref().unwrap_or_default(), Some(&after));
    Some(crate::types::FileChange {
        path: relative_for_change(root, target)?,
        before: before.into(),
        after: Some(after).into(),
        added,
        removed,
        executable: false,
    })
}

pub(super) fn run_write_file(root: &Path, args: &Value, allow_outside: bool) -> FileToolRun {
    let fail = |text: String| FileToolRun {
        outcome: ToolOutcome::Error(text),
        change: None,
    };
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return fail("write_file requires a non-empty path".to_string());
    };
    let Some(content) = arg_str(args, "content") else {
        return fail("write_file requires string content".to_string());
    };
    if content.len() > MAX_FILE_CONTENT_BYTES {
        return fail("write_file content exceeds 1 MB limit".to_string());
    }
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return fail(err.to_string()),
    };
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        return FileToolRun {
            outcome: ToolOutcome::Denied(protected_refusal("write_file", &protected)),
            change: None,
        };
    }
    if arg_str(args, "expected_hash").is_some() && !target.exists() {
        return fail(format!(
            "hash mismatch for {}: file does not exist",
            target.display()
        ));
    }
    if let Err(err) = check_expected_hash(&target, args, "write_file") {
        return fail(err.to_string());
    }
    let had_file = fs::symlink_metadata(&target).is_ok();
    let before = bounded_old_bytes(&target);
    let trackable = !had_file || before.is_some();
    let after = text_encoding::encode_over(content, text_encoding::file_encoding(&target));
    if let Some(parent) = target.parent()
        && !parent.exists()
        && let Err(err) = fs::create_dir_all(parent)
    {
        return fail(format!("write_file failed to create dir: {err}"));
    }
    match write_atomic(&target, &after) {
        Ok(()) => {
            let outcome = ToolOutcome::Done(format!(
                "wrote {} bytes to {} hash={}",
                after.len(),
                target.display(),
                content_hash(&after)
            ));
            let change = if trackable {
                file_change(root, &target, before, after)
            } else {
                None
            };
            FileToolRun { outcome, change }
        }
        Err(err) => fail(format!("write_file failed: {err}")),
    }
}

struct Replacement {
    target: PathBuf,
    content: String,
    encoding: Encoding,
    updated: String,
    occurrences: usize,
}

fn compute_replacement(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<Replacement, (ToolOutcome, String)> {
    let err = |text: String| (ToolOutcome::Error(text.clone()), text);
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return Err(err("replace_in_file requires a non-empty path".to_string()));
    };
    let Some(old_text) = arg_str(args, "old_text") else {
        return Err(err("replace_in_file requires string old_text".to_string()));
    };
    let Some(new_text) = arg_str(args, "new_text") else {
        return Err(err("replace_in_file requires string new_text".to_string()));
    };
    if old_text.is_empty() {
        return Err(err("replace_in_file old_text must not be empty".to_string()));
    }
    if new_text.len() > MAX_FILE_CONTENT_BYTES {
        return Err(err(
            "replace_in_file new_text exceeds 1 MB limit".to_string()
        ));
    }
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(e) => return Err(err(e.to_string())),
    };
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        let refusal = protected_refusal("replace_in_file", &protected);
        return Err((ToolOutcome::Denied(refusal.clone()), refusal));
    }
    let metadata = match fs::metadata(&target) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Err(err("replace_in_file target is not a file".to_string())),
        Err(e) => return Err(err(format!("replace_in_file failed: {e}"))),
    };
    if metadata.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return Err(err("replace_in_file refuses files over 1 MB".to_string()));
    }
    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(e) => return Err(err(format!("replace_in_file read failed: {e}"))),
    };
    let (content, encoding) = match text_encoding::decode(&bytes) {
        Ok(decoded) => decoded,
        Err(e) => return Err(err(format!("replace_in_file read failed: {e}"))),
    };
    if let Err(e) = check_expected_hash(&target, args, "replace_in_file") {
        return Err(err(e.to_string()));
    }
    let occurrences = content.matches(old_text).count();
    if occurrences == 0 {
        return Err(err("replace_in_file old_text not found".to_string()));
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if occurrences > 1 && !replace_all {
        return Err(err(format!(
            "replace_in_file old_text matched {occurrences} times; add more context or set replace_all"
        )));
    }
    let updated = if replace_all {
        content.replace(old_text, new_text)
    } else {
        content.replacen(old_text, new_text, 1)
    };
    Ok(Replacement {
        target,
        content,
        encoding,
        updated,
        occurrences,
    })
}

pub(super) fn run_replace_in_file(root: &Path, args: &Value, allow_outside: bool) -> FileToolRun {
    let replacement = match compute_replacement(root, args, allow_outside) {
        Ok(replacement) => replacement,
        Err((outcome, _)) => {
            return FileToolRun {
                outcome,
                change: None,
            };
        }
    };
    let before = text_encoding::encode(&replacement.content, replacement.encoding);
    let after = text_encoding::encode_over(&replacement.updated, replacement.encoding);
    match write_atomic(&replacement.target, &after) {
        Ok(()) => {
            let outcome = ToolOutcome::Done(format!(
                "replaced {} in {} ({} -> {} bytes) hash={}",
                crate::count_noun(replacement.occurrences, "occurrence", "occurrences"),
                replacement.target.display(),
                before.len(),
                after.len(),
                content_hash(&after)
            ));
            let change = file_change(root, &replacement.target, Some(before), after);
            FileToolRun { outcome, change }
        }
        Err(err) => FileToolRun {
            outcome: ToolOutcome::Error(format!("replace_in_file write failed: {err}")),
            change: None,
        },
    }
}

/// Preview for `write_file` or `replace_in_file`; never runs the tool.
pub(super) fn preview_write_or_replace(
    root: &Path,
    tool: &str,
    args: &Value,
    allow_outside: bool,
) -> Result<Option<crate::types::ApprovalPreview>, String> {
    match tool {
        "write_file" => {
            let path = arg_str(args, "path")
                .filter(|p| !p.trim().is_empty())
                .ok_or_else(|| "write_file requires a non-empty path".to_string())?;
            let content = arg_str(args, "content")
                .ok_or_else(|| "write_file requires string content".to_string())?;
            let target = resolve_tool_path(root, path, allow_outside).map_err(|e| e.to_string())?;
            let display = relative_for_change(root, &target).unwrap_or_else(|| path.to_owned());
            // A binary or very large file being replaced is described, not shown as absent.
            let before = Content::read(&target);
            if matches!(before, Content::Opaque { .. }) {
                let after = Content::of_bytes(content.as_bytes().to_vec());
                let side = super::patch::Side::of(&display, before, after);
                return Ok(Some(super::patch::sides_preview(vec![side])));
            }
            let encoding = before.encoding();
            let content = match encoding {
                Encoding::Utf8 => content,
                _ => content.strip_prefix('\u{feff}').unwrap_or(content),
            };
            if before.text() == Some(content) {
                return Ok(None);
            }
            Ok(Some(super::patch::single_file_preview(
                &display,
                before.text(),
                Some(content),
                encoding,
            )))
        }
        "replace_in_file" => {
            let replacement =
                compute_replacement(root, args, allow_outside).map_err(|(_, message)| message)?;
            let display = relative_for_change(root, &replacement.target)
                .unwrap_or_else(|| arg_str(args, "path").unwrap_or("file").to_owned());
            if replacement.content == replacement.updated {
                return Ok(None);
            }
            Ok(Some(super::patch::single_file_preview(
                &display,
                Some(&replacement.content),
                Some(&replacement.updated),
                replacement.encoding,
            )))
        }
        _ => Ok(None),
    }
}

fn segment_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut retry = 0usize;
    while ni < name.len() {
        if pi < pattern.len() && (pattern[pi] == '?' || pattern[pi] == name[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < pattern.len() && pattern[pi] == '*' {
            star = Some(pi);
            pi += 1;
            retry = ni;
        } else if let Some(star_at) = star {
            retry += 1;
            ni = retry;
            pi = star_at + 1;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == '*' {
        pi += 1;
    }
    pi == pattern.len()
}

fn glob_match(segments: &[&str], path: &[&str]) -> bool {
    fn go(
        pattern: &[&str],
        path: &[&str],
        pi: usize,
        si: usize,
        memo: &mut HashMap<(usize, usize), bool>,
    ) -> bool {
        if let Some(known) = memo.get(&(pi, si)) {
            return *known;
        }
        let matched = if pi == pattern.len() {
            si == path.len()
        } else if pattern[pi] == "**" {
            go(pattern, path, pi + 1, si, memo)
                || (si < path.len() && go(pattern, path, pi, si + 1, memo))
        } else {
            si < path.len()
                && segment_matches(pattern[pi], path[si])
                && go(pattern, path, pi + 1, si + 1, memo)
        };
        memo.insert((pi, si), matched);
        matched
    }
    go(segments, path, 0, 0, &mut HashMap::new())
}

fn glob_skips_dir(name: &str, pattern: &str) -> bool {
    name.starts_with('.') || (SKIPPED_DIRS.contains(&name) && !pattern.contains(name))
}

struct GlobWalk<'a> {
    base: &'a Path,
    root: &'a Path,
    pattern: &'a [&'a str],
    pattern_text: &'a str,
    allow_hidden: bool,
    cap: usize,
    out: Vec<String>,
}

impl GlobWalk<'_> {
    fn visit(&mut self, dir: &Path, relative: &mut Vec<String>) {
        if self.out.len() >= self.cap {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        children.sort();
        for child in children {
            if self.out.len() >= self.cap {
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if meta.is_dir() {
                if glob_skips_dir(name, self.pattern_text) {
                    continue;
                }
                relative.push(name.to_string());
                self.visit(&child, relative);
                relative.pop();
            } else if meta.is_file() {
                if name.starts_with('.') && !self.allow_hidden {
                    continue;
                }
                let mut candidate: Vec<&str> = relative.iter().map(String::as_str).collect();
                candidate.push(name);
                if glob_match(self.pattern, &candidate) {
                    let display = child
                        .strip_prefix(self.root)
                        .or_else(|_| child.strip_prefix(self.base))
                        .unwrap_or(&child)
                        .to_string_lossy()
                        .replace('\\', "/");
                    self.out.push(display);
                }
            }
        }
    }
}

pub(super) fn tool_glob(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let Some(pattern_text) = arg_str(args, "pattern").filter(|pattern| !pattern.trim().is_empty())
    else {
        return ToolOutcome::Error("glob requires a non-empty pattern".to_string());
    };
    if pattern_text.contains('\0') {
        return ToolOutcome::Error("glob pattern contains NUL byte".to_string());
    }
    let normalized = pattern_text.trim().replace('\\', "/");
    let pattern_segments: Vec<&str> = normalized
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    if pattern_segments.is_empty() {
        return ToolOutcome::Error("glob pattern is empty".to_string());
    }
    let base_arg = arg_str(args, "path")
        .filter(|path| !path.trim().is_empty())
        .unwrap_or(".");
    let base = match resolve_tool_path(root, base_arg, allow_outside) {
        Ok(path) => path,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    match fs::metadata(&base) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return ToolOutcome::Error("glob path is not a directory".to_string()),
        Err(err) => return ToolOutcome::Error(format!("glob failed: {err}")),
    }
    let max_results =
        args.get("max_results")
            .and_then(Value::as_u64)
            .map_or(GLOB_DEFAULT_RESULTS, |value| {
                usize::try_from(value)
                    .unwrap_or(GLOB_MAX_LIMIT)
                    .clamp(1, GLOB_MAX_LIMIT)
            });
    let allow_hidden = pattern_segments
        .iter()
        .any(|segment| segment.starts_with('.'));
    let mut walk = GlobWalk {
        base: &base,
        root,
        pattern: &pattern_segments,
        pattern_text: &normalized,
        allow_hidden,
        cap: max_results.saturating_add(1),
        out: Vec::new(),
    };
    walk.visit(&base, &mut Vec::new());
    if walk.out.is_empty() {
        return ToolOutcome::Done("(no matches)".to_string());
    }
    let mut text = walk
        .out
        .iter()
        .take(max_results)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if walk.out.len() > max_results {
        text.push_str("\n… [more matches truncated]");
    }
    ToolOutcome::Done(truncate_bytes(&text, LIST_LIMIT))
}

/// Search a directory with the workspace search engine (`.gitignore` aware, ripgrep when
/// installed), the same one the Search panel uses. The bool says matches were left out.
fn search_tree(
    root: &Path,
    dir: &Path,
    options: &SearchOptions,
) -> Result<(Vec<String>, bool), String> {
    let prefix = dir.strip_prefix(root).unwrap_or(dir);
    let cancel = super::cancel::current().unwrap_or_default();
    let mut found = Vec::new();
    let done = run_search(dir, options, SearchBackend::Auto, &cancel, &mut |event| {
        if let SearchEvent::Matches { path, matches } = event {
            let shown = prefix.join(&path).to_string_lossy().replace('\\', "/");
            found.extend(matches.into_iter().map(|hit| {
                let text = truncate_chars(hit.line_content.trim(), MAX_SEARCH_LINE_CHARS);
                (shown.clone(), hit.line, text)
            }));
        }
    });
    if let Some(error) = done.error {
        return Err(error);
    }
    found.sort();
    // One output line per file line, however often the query occurs in it.
    found.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let lines = found
        .into_iter()
        .map(|(path, line, text)| format!("{path}:{line}: {text}"))
        .collect();
    Ok((lines, done.truncated))
}

/// Search one file; the bool says matches were left out.
fn search_file_contents(
    root: &Path,
    path: &Path,
    pattern: &LinePattern,
    max_results: usize,
    allow_outside: bool,
) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    // `symlink_metadata`: a link inside the workspace may point anywhere (`~/.ssh`, `/etc`); never follow it.
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (out, false);
    };
    if meta.file_type().is_symlink() {
        return (out, false);
    }
    if !meta.is_file()
        || meta.len() > MAX_SEARCH_FILE_BYTES
        || (!allow_outside && is_secret_path(path))
    {
        return (out, false);
    }
    let Ok(bytes) = fs::read(path) else {
        return (out, false);
    };
    let Some((text, _)) = marked_text(&bytes) else {
        return (out, false);
    };
    let relative = path
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned());
    for (line_index, line) in text.lines().enumerate() {
        if !pattern.is_match(line) {
            continue;
        }
        if out.len() >= max_results {
            return (out, true);
        }
        out.push(format!(
            "{relative}:{}: {}",
            line_index + 1,
            truncate_chars(line.trim(), MAX_SEARCH_LINE_CHARS)
        ));
    }
    (out, false)
}

pub(super) fn tool_search_files(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let Some(query) = arg_str(args, "query").filter(|q| !q.trim().is_empty()) else {
        return ToolOutcome::Error("search_files requires a non-empty query".to_string());
    };
    let target_arg = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, target_arg, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let ignore_case = args
        .get("ignore_case")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let max_results = args
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, MAX_SEARCH_RESULTS as u64) as usize;
    let literal = args
        .get("literal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut options = SearchOptions::new(query);
    options.use_regex = !literal;
    options.case_sensitive = !ignore_case;
    options.max_results = max_results;
    options.exclude_pattern = SKIPPED_DIRS.join(",");
    let invalid = |error: String| {
        ToolOutcome::Error(if literal {
            error
        } else {
            format!("invalid regex: {error} (literal=true searches the text as written)")
        })
    };
    let pattern = match LinePattern::new(&options) {
        Ok(pattern) => pattern,
        Err(error) => return invalid(error),
    };
    let (matches, truncated) = if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir()) {
        match search_tree(root, &target, &options) {
            Ok(found) => found,
            Err(error) => return invalid(error),
        }
    } else {
        search_file_contents(root, &target, &pattern, max_results, allow_outside)
    };
    if matches.is_empty() {
        return ToolOutcome::Done("(no matches)".to_string());
    }
    let mut text = matches.join("\n");
    if truncated {
        text.push_str("\n… [more matches truncated]");
    }
    ToolOutcome::Done(truncate_bytes(&text, LIST_LIMIT))
}

/// Files the symbol map lists unless the call asks for more.
const MAP_FILES: u64 = 40;
/// Most files one symbol map lists.
const MAX_MAP_FILES: u64 = 400;
/// Room left under `LIST_LIMIT` for the truncation note.
const MAP_NOTE_BYTES: usize = 128;

pub(super) fn tool_symbol_map(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let target_arg = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, target_arg, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let max_files = args
        .get("max_files")
        .and_then(Value::as_u64)
        .unwrap_or(MAP_FILES)
        .clamp(1, MAX_MAP_FILES) as usize;
    // Inside the workspace the map keeps workspace paths and the root's ignore files.
    let canonical = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let inside = target
        .strip_prefix(&canonical)
        .or_else(|_| target.strip_prefix(root))
        .ok();
    let (base, scope) = match inside {
        Some(relative) => (
            canonical.as_path(),
            relative.to_string_lossy().replace('\\', "/"),
        ),
        None if target.is_dir() => (target.as_path(), String::new()),
        None => (
            target.parent().unwrap_or(&target),
            target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    };
    let map = repo_map(
        base,
        &scope,
        &SKIPPED_DIRS,
        max_files,
        LIST_LIMIT - MAP_NOTE_BYTES,
        &std::sync::atomic::AtomicBool::new(false),
    );
    if map.files == 0 && !map.truncated {
        return ToolOutcome::Done("(no symbols)".to_string());
    }
    let mut text = map.text;
    if map.truncated {
        text.push_str("… [more files truncated; pass a narrower path]");
    }
    ToolOutcome::Done(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_and_search_caps_stay_in_order() {
        const {
            assert!(FILE_READ_LIMIT > 0);
            assert!(
                FILE_READ_LIMIT <= MAX_FILE_CONTENT_BYTES,
                "read cap must not exceed the content cap"
            );
            assert!(
                MAX_SEARCH_FILE_BYTES >= FILE_READ_LIMIT as u64,
                "search must be able to probe at least one read window"
            );
            assert!(MAX_LIST_ENTRIES > 0);
            assert!(MAX_SEARCH_RESULTS <= MAX_LIST_ENTRIES);
        }
    }
}

#[cfg(test)]
mod paging_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_long_file_is_returned_one_page_at_a_time() {
        let dir = std::env::temp_dir().join(format!("lumen-paging-{}", std::process::id()));
        fs::create_dir_all(&dir).ok();
        // Tools take the canonical root; the temporary folder can sit behind a link.
        let dir = lumen_common::paths::canonicalize(&dir).expect("canonical folder");
        let body: String = (1..=1200).map(|n| format!("line {n}\n")).collect();
        fs::write(dir.join("long.txt"), body).ok();
        let read = |args| match tool_read_file(&dir, &args, false) {
            ToolOutcome::Done(text) => text,
            ToolOutcome::Denied(text) | ToolOutcome::Error(text) => text,
        };
        let first = read(json!({"path": "long.txt"}));
        assert!(first.starts_with("line 1\n"));
        assert!(
            first.ends_with("lines 1-500 of 1200; continue with offset=501"),
            "{first}"
        );
        let next = read(json!({"path": "long.txt", "offset": 501, "limit": 2}));
        assert!(next.contains("501| line 501"));
        assert!(next.contains("lines 501-502 of 1200"), "{next}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    #[test]
    fn the_symbol_map_answers_with_workspace_paths() {
        let dir = TestDir::with_prefix("lumen-tools", "symbol-map");
        fs::create_dir_all(dir.join("src")).expect("folder");
        fs::write(dir.join("src/a.rs"), "fn alpha() {}\n").expect("write");
        fs::write(dir.join("src/b.rs"), "fn beta() {}\n").expect("write");
        let root = lumen_common::paths::canonicalize(&dir).expect("canonical folder");
        let map = |args| match tool_symbol_map(&root, &args, false) {
            ToolOutcome::Done(text) => text,
            ToolOutcome::Denied(text) | ToolOutcome::Error(text) => text,
        };
        assert_eq!(
            map(json!({})),
            "src/a.rs\n fn alpha 1\nsrc/b.rs\n fn beta 1\n"
        );
        assert_eq!(map(json!({"path": "src/b.rs"})), "src/b.rs\n fn beta 1\n");
        assert!(map(json!({"max_files": 1})).contains("truncated"));
        assert!(map(json!({"path": ".."})).contains("escapes workspace root"));
    }

    #[test]
    fn search_reads_a_regex_unless_asked_for_text() {
        let dir = TestDir::with_prefix("lumen-agent-search", "regex");
        let root = dir.canonical();
        fs::write(
            root.join("a.rs"),
            "fn one() {}\nfn two() {}\nlet a = \"fn (\";\n",
        )
        .expect("write");
        for path in [".", "a.rs"] {
            let search = |extra: Value| {
                let mut args = json!({"path": path});
                for (key, value) in extra.as_object().expect("object") {
                    args[key] = value.clone();
                }
                tool_search_files(&root, &args, false)
            };
            let ToolOutcome::Done(found) = search(json!({"query": r"fn \w+\("})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:1: fn one() {}\na.rs:2: fn two() {}");
            let ToolOutcome::Done(found) = search(json!({"query": "fn (", "literal": true})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:3: let a = \"fn (\";");
            let ToolOutcome::Error(error) = search(json!({"query": "fn ("})) else {
                panic!("an unclosed group is an error, not an empty result");
            };
            assert_eq!(
                error,
                "invalid regex: unclosed group (literal=true searches the text as written)"
            );
            let ToolOutcome::Done(found) = search(json!({"query": "fn", "max_results": 1})) else {
                panic!("search failed");
            };
            assert_eq!(found, "a.rs:1: fn one() {}\n… [more matches truncated]");
        }
    }

    #[test]
    fn search_reads_marked_files_with_their_line_numbers() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-agent-search", "utf16");
        let root = dir.canonical();
        for (name, encoding) in [
            ("le.txt", Encoding::Utf16Le),
            ("be.txt", Encoding::Utf16Be),
            ("bom.txt", Encoding::Utf8Bom),
        ] {
            fs::write(
                root.join(name),
                encode("needle 😀\r\nno\r\nneedle\r\n", encoding),
            )
            .expect("write");
            let args = json!({"path": name, "query": "^needle"});
            let ToolOutcome::Done(found) = tool_search_files(&root, &args, false) else {
                panic!("search failed");
            };
            assert_eq!(found, format!("{name}:1: needle 😀\n{name}:3: needle"));
        }
    }
}
