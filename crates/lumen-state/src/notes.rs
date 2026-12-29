//! Markdown notes kept in the workspace under `.lumen/notes`.
//!
//! A note is a plain `.md` file: the inspector's Notes tab lists them, and opening one puts it in
//! the editor with a side-by-side live Markdown preview. The list re-reads the folder when its
//! modification time changes, so edits saved by the editor show up with their new title.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lumen_core::textutil::truncate_with;

use crate::status::StatusMessage;
use crate::types::FocusArea;
use crate::{InspectorTab, State};

/// Workspace-relative folder that holds the notes.
pub(crate) const NOTES_DIR: &str = ".lumen/notes";
/// Most notes listed at once (newest first).
const MAX_NOTES: usize = 300;
/// Bytes read from a note to find its title.
const TITLE_BYTES: usize = 2048;
/// Longest title shown for a note.
const TITLE_MAX: usize = 80;
/// Initial body of a new note.
const NEW_NOTE_BODY: &str = "# Note\n\n";

/// One markdown note in the workspace's notes folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteEntry {
    /// File name inside `.lumen/notes`, such as `note-1700000000.md`.
    pub file: String,
    /// Workspace-relative path the viewer opens.
    pub path: String,
    /// First Markdown heading, or the file stem when there is none.
    pub title: String,
    /// Last modification time in Unix seconds.
    pub modified: u64,
    pub size: u64,
}

#[derive(Debug)]
pub(crate) struct NotesState {
    pub(crate) entries: Vec<NoteEntry>,
    loaded_for: Option<PathBuf>,
    dir_stamp: Option<u128>,
    /// Side-by-side Markdown preview while a note is open in the editor.
    pub(crate) split: bool,
    /// Note path waiting for its viewer load so the editor can take over.
    pending_edit: Option<String>,
    /// The pending note opens with its heading selected, ready to be retyped.
    pending_title: bool,
    /// Modification stamp of the open note last seen, so a save refreshes its title.
    viewer_stamp: Option<(String, u128, u64)>,
}

impl Default for NotesState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            loaded_for: None,
            dir_stamp: None,
            split: true,
            pending_edit: None,
            pending_title: false,
            viewer_stamp: None,
        }
    }
}

fn ends_with_ignore_ascii_case(text: &str, suffix: &str) -> bool {
    text.len() >= suffix.len()
        && text.as_bytes()[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

/// `.lumen/notes` as a path prefix, accepting either separator and any ASCII case.
fn notes_prefix_matches(prefix: &str) -> bool {
    let expected = NOTES_DIR.as_bytes();
    let bytes = prefix.as_bytes();
    bytes.len() == expected.len()
        && bytes.iter().zip(expected).all(|(got, want)| {
            if *want == b'/' {
                *got == b'/' || *got == b'\\'
            } else {
                got.eq_ignore_ascii_case(want)
            }
        })
}

/// True for a workspace path inside `.lumen/notes` with a Markdown extension.
pub(crate) fn is_note_path(path: &str) -> bool {
    if !ends_with_ignore_ascii_case(path, ".md") && !ends_with_ignore_ascii_case(path, ".markdown")
    {
        return false;
    }
    let Some(prefix) = path.get(..NOTES_DIR.len()) else {
        return false;
    };
    if !notes_prefix_matches(prefix) {
        return false;
    }
    let rest = &path[NOTES_DIR.len()..];
    if !rest.starts_with(['/', '\\']) {
        return false;
    }
    let rest = &rest[1..];
    !rest.is_empty()
        && rest
            .split(['/', '\\'])
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A single file name (no directories, no traversal) ending in `.md` or `.markdown`.
fn clean_note_file(file: &str) -> Option<&str> {
    let trimmed = file.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '\0'])
        || trimmed.starts_with('.')
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    (lower.ends_with(".md") || lower.ends_with(".markdown")).then_some(trimmed)
}

fn dir_stamp(dir: &Path) -> Option<u128> {
    let modified = fs::metadata(dir).ok()?.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_nanos())
}

/// `(modified nanos, size)` of a file; `None` when it cannot be read.
fn file_stamp(path: &Path) -> Option<(u128, u64)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_nanos());
    Some((nanos, meta.len()))
}

/// The byte range of the first Markdown heading's text.
fn heading_range(text: &str) -> Option<std::ops::Range<usize>> {
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let title = body.trim_start().trim_start_matches('#');
        if body.trim_start().starts_with('#') && !title.trim().is_empty() {
            let from = start + body.len() - title.trim_start().len();
            return Some(from..start + body.trim_end().len());
        }
        start += line.len();
    }
    None
}

fn note_title(path: &Path, file: &str) -> String {
    let mut head = String::new();
    if let Ok(handle) = fs::File::open(path) {
        let mut reader = handle.take(TITLE_BYTES as u64);
        let mut bytes = Vec::with_capacity(TITLE_BYTES);
        let _ = reader.read_to_end(&mut bytes);
        head = String::from_utf8_lossy(&bytes).into_owned();
    }
    for line in head.lines() {
        let line = line.trim();
        let hashes = line.chars().take_while(|ch| *ch == '#').count();
        if (1..=6).contains(&hashes) {
            let title = line[hashes..].trim();
            if !title.is_empty() {
                return truncate_with(title, TITLE_MAX, "…");
            }
        }
    }
    file.strip_suffix(".markdown")
        .or_else(|| file.strip_suffix(".md"))
        .unwrap_or(file)
        .to_owned()
}

impl State {
    /// The notes listed in the inspector (newest first).
    #[must_use]
    pub fn notes(&self) -> &[NoteEntry] {
        &self.ws.notes.entries
    }

    /// Where the workspace's notes live.
    #[must_use]
    pub fn notes_dir(&self) -> PathBuf {
        self.ws.cwd.join(NOTES_DIR)
    }

    /// Whether a note is shown with the side-by-side Markdown preview.
    #[must_use]
    pub fn notes_split(&self) -> bool {
        self.ws.notes.split
    }

    /// True while the open viewer file is a workspace note and the split preview is on.
    #[must_use]
    pub fn note_split_active(&self) -> bool {
        self.ws.notes.split
            && self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| !viewer.is_binary && is_note_path(&viewer.path))
    }

    /// Re-read `.lumen/notes` for the current workspace.
    pub fn refresh_notes(&mut self) {
        if self.host.headless {
            return;
        }
        let dir = self.notes_dir();
        let mut entries = Vec::new();
        if let Ok(read) = fs::read_dir(&dir) {
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if clean_note_file(&name).is_none() {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if !file_type.is_file() {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let path = dir.join(&name);
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |elapsed| elapsed.as_secs());
                entries.push(NoteEntry {
                    file: name.clone(),
                    path: format!("{NOTES_DIR}/{name}"),
                    title: note_title(&path, &name),
                    modified,
                    size: meta.len(),
                });
            }
        }
        entries.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.file.cmp(&b.file))
        });
        entries.truncate(MAX_NOTES);
        self.ws.notes.entries = entries;
        self.ws.notes.loaded_for = Some(self.ws.cwd.clone());
        self.ws.notes.dir_stamp = dir_stamp(&dir);
    }

    /// Per-tick housekeeping: refresh the list when the workspace or notes folder changed, and
    /// enter edit mode once a note opened for editing has loaded into the viewer.
    pub(crate) fn poll_notes(&mut self) -> bool {
        if self.host.headless {
            return false;
        }
        let mut changed = false;
        let dir = self.notes_dir();
        if self.ws.notes.loaded_for.as_deref() != Some(self.ws.cwd.as_path())
            || self.ws.notes.dir_stamp != dir_stamp(&dir)
        {
            self.refresh_notes();
            changed = true;
        }
        let open_stamp = self
            .preview
            .viewer
            .as_ref()
            .filter(|viewer| is_note_path(&viewer.path))
            .and_then(|viewer| {
                file_stamp(&self.ws.cwd.join(&viewer.path))
                    .map(|(nanos, size)| (viewer.path.clone(), nanos, size))
            });
        if let Some(key) = open_stamp
            && self.ws.notes.viewer_stamp.as_ref() != Some(&key)
        {
            self.ws.notes.viewer_stamp = Some(key);
            self.refresh_notes();
            changed = true;
        }
        if let Some(pending) = self.ws.notes.pending_edit.clone()
            && self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == pending && !viewer.is_binary)
        {
            self.ws.notes.pending_edit = None;
            if !self.code.edit_mode {
                self.enter_edit_mode();
            }
            if std::mem::take(&mut self.ws.notes.pending_title)
                && let Some(range) = self
                    .code
                    .editor
                    .as_ref()
                    .and_then(|editor| heading_range(&editor.text))
            {
                self.select_range(range.start, range.end);
            }
            changed = true;
        }
        changed
    }

    /// Show the Notes tab of the inspector (closing a clean viewer so the list is visible).
    pub fn show_notes(&mut self) {
        if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.save_or_discard_the_editor_buffer_before_leaving_the_file_viewer",
            ));
            self.set_inspector_tab(InspectorTab::Notes);
            return;
        }
        if self.preview.viewer.is_some() {
            self.close_viewer();
        }
        self.refresh_notes();
        self.set_inspector_tab(InspectorTab::Notes);
    }

    /// Toggle the side-by-side Markdown preview for notes.
    pub fn toggle_notes_split(&mut self) {
        let next = !self.ws.notes.split;
        self.set_notes_split(next);
    }

    pub fn set_notes_split(&mut self, on: bool) {
        self.ws.notes.split = on;
        self.status = StatusMessage::info(if on {
            crate::i18n::tr("state.msg.notes_preview_split_on")
        } else {
            crate::i18n::tr("state.msg.notes_preview_split_off")
        });
    }

    /// Create a new markdown note in `.lumen/notes` and open it in the editor.
    pub fn new_note(&mut self) -> Option<String> {
        if self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.save_or_discard_the_editor_buffer_before_creating_another_note",
            ));
            return None;
        }
        let dir = self.notes_dir();
        if let Err(err) = fs::create_dir_all(&dir) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_notes_folder_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return None;
        }
        let base = lumen_core::timeutil::now_secs();
        let mut name = format!("note-{base}.md");
        let mut bump = 2u64;
        while dir.join(&name).exists() {
            name = format!("note-{base}-{bump}.md");
            bump = bump.saturating_add(1);
        }
        let path = dir.join(&name);
        if let Err(err) = lumen_core::fsutil::write_atomic(&path, NEW_NOTE_BODY) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_note_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return None;
        }
        let rel = format!("{NOTES_DIR}/{name}");
        self.refresh_notes();
        self.open_note_file(&rel);
        Some(rel)
    }

    /// Rename a note: its name is its first heading, so open it with that text selected.
    pub fn rename_note(&mut self, file: &str) {
        self.ws.notes.pending_title = true;
        if self.open_note(file) {
            self.status = StatusMessage::info(crate::i18n::tr("fixup.notes.rename_hint"));
        } else {
            self.ws.notes.pending_title = false;
        }
    }

    /// Open an existing note from the notes folder by file name.
    pub fn open_note(&mut self, file: &str) -> bool {
        let Some(clean) = clean_note_file(file) else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.unknown_note"));
            return false;
        };
        if !fs::symlink_metadata(self.notes_dir().join(clean)).is_ok_and(|meta| meta.is_file()) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.note_not_found_clean",
                &[(
                    "clean",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&clean)),
                )],
            ));
            return false;
        }
        let rel = format!("{NOTES_DIR}/{clean}");
        self.open_note_file(&rel);
        true
    }

    fn open_note_file(&mut self, rel: &str) {
        if self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
            && self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path != rel)
        {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.save_or_discard_the_editor_buffer_before_opening_another_note",
            ));
            return;
        }
        self.ws.notes.pending_edit = Some(rel.to_owned());
        self.reveal_inspector();
        self.set_focus(FocusArea::Files);
        self.open_file(rel);
    }
}

#[cfg(test)]
#[cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]
mod tests {
    use super::*;
    use crate::State;

    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-notes", name)
    }

    #[test]
    fn note_paths_and_file_names_are_checked() {
        assert!(is_note_path(".lumen/notes/a.md"));
        assert!(is_note_path(".lumen\\notes\\a.markdown"));
        assert!(is_note_path(".lumen/notes/A.MD"));
        assert!(is_note_path(".LUMEN/Notes/sub/a.md"));
        assert!(!is_note_path(".lumen/notes/a.txt"));
        assert!(!is_note_path(".lumen/notes2/a.md"));
        assert!(!is_note_path("docs/a.md"));
        assert!(!is_note_path(".lumen/notes/../../Secret.md"));
        assert!(!is_note_path(".lumen/notes/./a.md"));
        assert!(!is_note_path(".lumen/notes//a.md"));
        assert!(!is_note_path(".lumen/notes/"));
        assert_eq!(clean_note_file("a.md"), Some("a.md"));
        assert_eq!(clean_note_file("../a.md"), None);
        assert_eq!(clean_note_file("dir/a.md"), None);
        assert_eq!(clean_note_file(".hidden.md"), None);
        assert_eq!(clean_note_file("a.txt"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_note_cannot_read_outside_the_workspace() {
        let dir = temp_dir("symlink");
        let outside = dir.join("outside");
        let notes = dir.join(NOTES_DIR);
        assert!(fs::create_dir_all(&outside).is_ok());
        assert!(fs::create_dir_all(&notes).is_ok());
        let secret = outside.join("secret.md");
        assert!(fs::write(&secret, "# Top secret\nbody").is_ok());
        std::os::unix::fs::symlink(&secret, notes.join("leak.md")).expect("symlink");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        state.refresh_notes();
        assert!(state.notes().is_empty(), "{:?}", state.notes());
        assert!(!state.open_note("leak.md"));
        let _ = fs::remove_dir_all(&dir);
    }
}
