//! Editable text buffer for Lumen's file viewer.
//!
//! This module is UI-free: it loads UTF-8 text files from within a canonical
//! working directory, tracks edits and disk conflicts, and saves atomically.
//! Cursors are byte offsets that always rest on UTF-8 character boundaries.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use unicode_segmentation::UnicodeSegmentation;

use crate::transaction::{Caret, History, Transaction};

mod encoding;
mod save_job;

pub use encoding::{Decoded, Encoding, Eol, decode, encode};
pub use save_job::{DISK_CHANGED, SaveReceipt, SaveRequest};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorState {
    pub path: String,
    pub text: String,
    pub original_text: String,
    pub original_hash: String,
    pub cursor: usize, // byte index on char boundary
    /// Selection anchor (byte index); the selection spans `anchor..cursor`.
    pub anchor: Option<usize>,
    pub dirty: bool,
    pub conflict: bool,
    /// How the file is encoded on disk; a save writes it back the same way.
    pub encoding: Encoding,
    /// The file's dominant line ending (the buffer itself always uses `\n`).
    pub eol: Eol,
    /// For a file that mixes CRLF and LF: the kind of each line break as read.
    pub mixed_eols: Option<Vec<bool>>,
    /// Modification time of the file when it was read or last saved.
    pub disk_mtime: Option<SystemTime>,
    /// For a `.ipynb` edited as cells: the notebook the buffer's text was made from. A save
    /// writes the notebook again, never the cell text.
    pub notebook: Option<String>,
    /// Undo and redo of this buffer, shared by every way of editing it.
    pub history: History,
}

/// The buffer's text for a decoded file, and the notebook behind it for a `.ipynb`.
fn buffer_text(path: &str, text: String) -> (String, Option<String>) {
    if path.to_ascii_lowercase().ends_with(".ipynb")
        && let Some(cells) = crate::notebook::to_percent(&text)
    {
        return (cells, Some(text));
    }
    (text, None)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// FNV-1a 64-bit offset basis.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64-bit prime.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Attempts to create a unique sibling temp file before giving up.
const TEMP_FILE_ATTEMPTS: u32 = 16;
/// How old an mtime must be before an equal one proves the content is unchanged.
const MTIME_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

/// Stable FNV-1a 64-bit hash rendered as 16 lowercase hex digits.
pub fn content_hash(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hash = FNV_OFFSET_BASIS;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut hash = FNV_OFFSET_BASIS;
    let mut chunk = [0u8; crate::READ_CHUNK_BYTES];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                for byte in &chunk[..n] {
                    hash ^= u64::from(*byte);
                    hash = hash.wrapping_mul(FNV_PRIME);
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(format!("{hash:016x}"))
}

/// Load a UTF-8 text file under `cwd`, rejecting traversal, symlinks that
/// leave `cwd`, NUL bytes, files larger than `max_bytes`, and non-UTF-8 data.
pub fn load(cwd: &Path, path: &str, max_bytes: usize) -> Result<EditorState, String> {
    let (resolved, stored_path) = resolve_path(cwd, path)?;
    let (doc, hash) = read_document(&resolved, Some(max_bytes))?;
    let (text, notebook) = buffer_text(&stored_path, doc.text);
    Ok(EditorState {
        path: stored_path,
        text: text.clone(),
        original_text: text,
        notebook,
        original_hash: hash,
        cursor: 0,
        anchor: None,
        dirty: false,
        conflict: false,
        encoding: doc.encoding,
        eol: doc.eol,
        mixed_eols: doc.mixed,
        disk_mtime: modified(&resolved),
        history: History::default(),
    })
}

impl EditorState {
    /// A buffer for a file that does not exist yet: nothing is on disk until it is saved. Its
    /// folder has to exist. A save refuses to replace a file that appeared meanwhile.
    #[must_use]
    pub fn unsaved_file(path: String, text: String) -> Self {
        Self {
            path,
            text,
            original_text: String::new(),
            original_hash: String::new(),
            cursor: 0,
            anchor: None,
            dirty: true,
            conflict: false,
            encoding: Encoding::default(),
            eol: Eol::default(),
            mixed_eols: None,
            disk_mtime: None,
            notebook: None,
            history: History::default(),
        }
    }

    /// Whether the file of this buffer has not been written yet: only the user's own save may
    /// create it.
    #[must_use]
    pub fn never_saved(&self) -> bool {
        self.original_hash.is_empty()
    }

    /// Take back the newest step and put the caret where it started. `false` with nothing to
    /// undo.
    pub fn undo(&mut self) -> Option<Transaction> {
        let step = self.history.undo(&mut self.text)?;
        self.place(step.before.primary);
        Some(step)
    }

    /// Make the newest undone step again and put the caret where it ended.
    pub fn redo(&mut self) -> Option<Transaction> {
        let step = self.history.redo(&mut self.text)?;
        self.place(step.after.primary);
        Some(step)
    }

    fn place(&mut self, caret: Caret) {
        self.cursor = caret.cursor;
        self.clamp_cursor();
        self.anchor = caret
            .anchor
            .filter(|anchor| *anchor != self.cursor && self.text.is_char_boundary(*anchor));
        self.dirty = self.text != self.original_text;
    }
    pub fn insert_char(&mut self, ch: char) {
        if ch == '\0' {
            return;
        }
        self.clamp_cursor();
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
        self.mark_dirty();
    }

    pub fn insert_str(&mut self, text: &str) {
        let cleaned: String = text.chars().filter(|ch| *ch != '\0').collect();
        if cleaned.is_empty() {
            return;
        }
        self.clamp_cursor();
        self.text.insert_str(self.cursor, &cleaned);
        self.cursor += cleaned.len();
        self.mark_dirty();
    }

    pub fn backspace(&mut self) {
        self.clamp_cursor();
        if self.cursor == 0 {
            return;
        }
        let Some((start, _)) = self.text[..self.cursor].grapheme_indices(true).next_back() else {
            return;
        };
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.mark_dirty();
    }

    pub fn delete_forward(&mut self) {
        self.clamp_cursor();
        let Some(next) = self.text[self.cursor..].graphemes(true).next() else {
            return;
        };
        let end = self.cursor + next.len();
        self.text.replace_range(self.cursor..end, "");
        self.mark_dirty();
    }

    pub fn insert_newline(&mut self) {
        self.insert_char('\n');
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        if self.cursor == 0 {
            return;
        }
        if let Some((start, _)) = self.text[..self.cursor].grapheme_indices(true).next_back() {
            self.cursor = start;
        }
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        if let Some(next) = self.text[self.cursor..].graphemes(true).next() {
            self.cursor += next.len();
        }
    }

    pub fn move_line_start(&mut self) {
        self.clamp_cursor();
        self.cursor = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |index| index + 1);
    }

    pub fn move_line_end(&mut self) {
        self.clamp_cursor();
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        self.cursor = self.text[start..]
            .find('\n')
            .map_or(self.text.len(), |index| start + index);
    }

    pub fn move_up(&mut self) {
        self.clamp_cursor();
        let cursor = self.cursor;
        let line_start = self.text[..cursor].rfind('\n').map_or(0, |index| index + 1);
        if line_start == 0 {
            return;
        }
        let column = self.text[line_start..cursor].chars().count();
        let prev_line_end = line_start - 1;
        let prev_line_start = self.text[..prev_line_end]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let prev_line = &self.text[prev_line_start..prev_line_end];
        self.cursor = prev_line_start + byte_for_column(prev_line, column);
    }

    pub fn move_down(&mut self) {
        self.clamp_cursor();
        let cursor = self.cursor;
        let line_start = self.text[..cursor].rfind('\n').map_or(0, |index| index + 1);
        let Some(offset) = self.text[cursor..].find('\n') else {
            return;
        };
        let line_end = cursor + offset;
        let column = self.text[line_start..cursor].chars().count();
        let next_line_start = line_end + 1;
        let next_line_end = self.text[next_line_start..]
            .find('\n')
            .map_or(self.text.len(), |index| next_line_start + index);
        let next_line = &self.text[next_line_start..next_line_end];
        self.cursor = next_line_start + byte_for_column(next_line, column);
    }

    /// The bytes a save would write: the buffer in the file's own encoding and line endings.
    pub fn encoded(&self) -> Vec<u8> {
        if let Some(base) = &self.notebook {
            let json = self.disk_text();
            return encode(&json, self.encoding, self.eol, base, None);
        }
        encode(
            &self.text,
            self.encoding,
            self.eol,
            &self.original_text,
            self.mixed_eols.as_deref(),
        )
    }

    /// The file as text, as a save would write it: the buffer, or the notebook its cells make.
    #[must_use]
    pub fn disk_text(&self) -> String {
        match &self.notebook {
            Some(base) => {
                crate::notebook::from_percent(&self.text, base).unwrap_or_else(|| base.clone())
            }
            None => self.text.clone(),
        }
    }

    /// Whether the file on disk differs from what was read: by size/mtime first, by content when
    /// those moved. A file that vanished counts as changed.
    pub fn changed_on_disk(&self, cwd: &Path) -> bool {
        // Never saved: only a file that appeared meanwhile is a change.
        if self.never_saved() {
            return cwd.join(&self.path).exists();
        }
        let Ok((target, _)) = resolve_path(cwd, &self.path) else {
            return true;
        };
        // A write in the same clock tick as the read keeps the mtime (NTFS ticks are coarse),
        // so a freshly written file is compared by content too.
        let settled = |time: SystemTime| time.elapsed().is_ok_and(|age| age >= MTIME_SETTLE);
        if modified(&target) == self.disk_mtime && self.disk_mtime.is_some_and(settled) {
            return false;
        }
        hash_file(&target).map_or(true, |hash| hash != self.original_hash)
    }

    /// Save only when the on-disk bytes still match `original_hash`.
    /// On mismatch, sets `conflict` and returns `Err("disk changed")`.
    pub fn save(&mut self, cwd: &Path) -> Result<(), String> {
        self.save_now(cwd, false)
    }

    /// Overwrite the file regardless of external disk changes.
    pub fn force_save(&mut self, cwd: &Path) -> Result<(), String> {
        self.save_now(cwd, true)
    }

    fn save_now(&mut self, cwd: &Path, force: bool) -> Result<(), String> {
        let request = self.save_request(cwd, force)?;
        match request.run() {
            Ok(receipt) => {
                self.apply_save(receipt);
                Ok(())
            }
            Err(err) => {
                if err == DISK_CHANGED {
                    self.conflict = true;
                }
                Err(err)
            }
        }
    }

    /// Write the buffer, encoded as the open file is, to `path` under `cwd` (Vim's `:w <file>`),
    /// leaving this buffer, its file and its dirty state alone. Returns the workspace-relative
    /// path written and the byte count. Refuses paths outside `cwd`, directories, and an existing
    /// file unless `overwrite`; the errors are `outside`, `directory`, `exists`, `same` (the open file
    /// itself) or a message.
    pub fn write_copy(
        &self,
        cwd: &Path,
        path: &str,
        overwrite: bool,
    ) -> Result<(String, usize), String> {
        let (target, stored) = resolve_path(cwd, path).map_err(|err| {
            if err.contains("outside cwd") || err.contains("traversal") {
                "outside".to_owned()
            } else {
                err
            }
        })?;
        if stored == self.path {
            return Err("same".to_owned());
        }
        match fs::metadata(&target) {
            Ok(meta) if meta.is_dir() => return Err("directory".to_owned()),
            Ok(_) if !overwrite => return Err("exists".to_owned()),
            _ => {}
        }
        let bytes = self.encoded();
        write_atomic(&target, &bytes)?;
        Ok((stored, bytes.len()))
    }

    #[cfg(test)]
    /// Re-read the file from disk, resetting edits and conflict state.
    pub fn reload(&mut self, cwd: &Path) -> Result<(), String> {
        self.reload_with_limit(cwd, None)
    }

    /// Like `Self::reload`, but rejects files larger than `max_bytes`.
    pub fn reload_with_limit(
        &mut self,
        cwd: &Path,
        max_bytes: Option<usize>,
    ) -> Result<(), String> {
        let (target, _) = resolve_path(cwd, &self.path)?;
        let (doc, hash) = read_document(&target, max_bytes)?;
        let (text, notebook) = buffer_text(&self.path, doc.text);
        self.text.clone_from(&text);
        self.original_text = text;
        self.notebook = notebook;
        self.original_hash = hash;
        self.encoding = doc.encoding;
        self.eol = doc.eol;
        self.mixed_eols = doc.mixed;
        self.disk_mtime = modified(&target);
        self.history.clear();
        self.dirty = false;
        self.conflict = false;
        if self.cursor > self.text.len() {
            self.cursor = self.text.len();
        }
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
        Ok(())
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn clamp_cursor(&mut self) {
        if self.cursor > self.text.len() {
            self.cursor = self.text.len();
        }
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }
}

fn byte_for_column(line: &str, column: usize) -> usize {
    line.char_indices()
        .nth(column)
        .map_or(line.len(), |(index, _)| index)
}

/// Directories outside the workspace whose files the editor may also open: the application's
/// local copies of remote files.
static EXTERNAL_ROOTS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Let the editor open and save files below `root` (a canonical path). Their paths stay
/// absolute.
pub fn allow_external_root(root: &Path) {
    if let Ok(mut roots) = EXTERNAL_ROOTS.lock()
        && !roots.iter().any(|known| known == root)
    {
        roots.push(root.to_path_buf());
    }
}

/// Is canonical `path` below a directory given to [`allow_external_root`]?
#[must_use]
pub fn in_external_root(path: &Path) -> bool {
    EXTERNAL_ROOTS
        .lock()
        .is_ok_and(|roots| roots.iter().any(|root| path.starts_with(root)))
}

fn resolve_path(cwd: &Path, path: &str) -> Result<(PathBuf, String), String> {
    if path.is_empty() {
        return Err("path is empty".to_owned());
    }
    if path.contains('\0') {
        return Err("path contains NUL byte".to_owned());
    }
    if Path::new(path)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("path traversal rejected".to_owned());
    }
    let root = lumen_core::paths::canonicalize(cwd)
        .map_err(|err| format!("could not resolve cwd: {err}"))?;
    let raw = Path::new(path);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };

    let resolved = match lumen_core::paths::canonicalize(&candidate) {
        Ok(resolved) => resolved,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            if let Ok(meta) = fs::symlink_metadata(&candidate)
                && meta.file_type().is_symlink()
            {
                return Err("broken symlink rejected".to_owned());
            }
            let parent = candidate
                .parent()
                .ok_or_else(|| "path has no parent".to_owned())?;
            let Some(name) = candidate.file_name() else {
                return Err("path has no file name".to_owned());
            };
            let parent = lumen_core::paths::canonicalize(parent)
                .map_err(|err| format!("could not resolve parent: {err}"))?;
            if !parent.starts_with(&root) {
                return Err("path outside cwd rejected".to_owned());
            }
            parent.join(name)
        }
        Err(err) => return Err(format!("could not resolve path: {err}")),
    };

    if !resolved.starts_with(&root) {
        // A mirrored remote file keeps its absolute path as the buffer's name.
        if raw.is_absolute() && in_external_root(&resolved) {
            let stored = resolved.display().to_string();
            return Ok((resolved, stored));
        }
        return Err("path outside cwd rejected".to_owned());
    }
    let relative = resolved
        .strip_prefix(&root)
        .map_err(|_outside| "path outside cwd rejected".to_owned())?;
    let stored_path = normalize_relative(relative)?;
    Ok((resolved, stored_path))
}

fn normalize_relative(relative: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(segment) => {
                let segment = segment
                    .to_str()
                    .ok_or_else(|| "path is not valid UTF-8".to_owned())?;
                parts.push(segment.to_owned());
            }
            _ => return Err("invalid relative path".to_owned()),
        }
    }
    if parts.is_empty() {
        return Err("path is not a file".to_owned());
    }
    Ok(parts.join("/"))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// Read and decode a file; also the hash of its raw bytes (for disk-conflict checks).
fn read_document(path: &Path, max_bytes: Option<usize>) -> Result<(Decoded, String), String> {
    let metadata = fs::metadata(path).map_err(|err| format!("could not read file: {err}"))?;
    if !metadata.is_file() {
        return Err("path is not a regular file".to_owned());
    }
    if let Some(limit) = max_bytes
        && metadata.len() > limit as u64
    {
        return Err("file exceeds max_bytes".to_owned());
    }
    let file = fs::File::open(path).map_err(|err| format!("could not read file: {err}"))?;
    let mut bytes = Vec::new();
    let cap = max_bytes
        .map(|limit| (limit as u64).saturating_add(1))
        .unwrap_or(u64::MAX);
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("could not read file: {err}"))?;
    if let Some(limit) = max_bytes
        && bytes.len() > limit
    {
        return Err("file exceeds max_bytes".to_owned());
    }
    let hash = hash_bytes(&bytes);
    Ok((decode(&bytes)?, hash))
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "target has no parent directory".to_owned())?;
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let mut temp_path = PathBuf::new();
    let mut file = None;
    for _ in 0..TEMP_FILE_ATTEMPTS {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".lumen-edit-{pid}-{nanos}-{counter}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(opened) => {
                temp_path = candidate;
                file = Some(opened);
                break;
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("could not create temp file: {err}")),
        }
    }
    let Some(mut file) = file else {
        return Err("could not create unique temp file".to_owned());
    };
    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("could not write temp file: {err}"));
    }
    drop(file);
    if let Ok(meta) = fs::metadata(target) {
        let _ = fs::set_permissions(&temp_path, meta.permissions());
    }
    // The user's own save: a tool call running meanwhile did not write it.
    lumen_core::guarded::wrote(target);
    if let Err(err) = fs::rename(&temp_path, target) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("could not replace file: {err}"));
    }
    // Make the rename itself durable (best effort: some filesystems cannot sync a directory).
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests;
