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
        &self.notes.entries
    }

    /// Where the workspace's notes live.
    #[must_use]
    pub fn notes_dir(&self) -> PathBuf {
        self.cwd.join(NOTES_DIR)
    }

    /// Whether a note is shown with the side-by-side Markdown preview.
    #[must_use]
    pub fn notes_split(&self) -> bool {
        self.notes.split
    }

    /// True while the open viewer file is a workspace note and the split preview is on.
    #[must_use]
    pub fn note_split_active(&self) -> bool {
        self.notes.split
            && self
                .viewer
                .as_ref()
                .is_some_and(|viewer| !viewer.is_binary && is_note_path(&viewer.path))
    }

    /// Re-read `.lumen/notes` for the current workspace.
    pub fn refresh_notes(&mut self) {
        if self.headless {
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
        self.notes.entries = entries;
        self.notes.loaded_for = Some(self.cwd.clone());
        self.notes.dir_stamp = dir_stamp(&dir);
    }

    /// Per-tick housekeeping: refresh the list when the workspace or notes folder changed, and
    /// enter edit mode once a note opened for editing has loaded into the viewer.
    pub(crate) fn poll_notes(&mut self) -> bool {
        if self.headless {
            return false;
        }
        let mut changed = false;
        let dir = self.notes_dir();
        if self.notes.loaded_for.as_deref() != Some(self.cwd.as_path())
            || self.notes.dir_stamp != dir_stamp(&dir)
        {
            self.refresh_notes();
            changed = true;
        }
        let open_stamp = self
            .viewer
            .as_ref()
            .filter(|viewer| is_note_path(&viewer.path))
            .and_then(|viewer| {
                file_stamp(&self.cwd.join(&viewer.path))
                    .map(|(nanos, size)| (viewer.path.clone(), nanos, size))
            });
        if let Some(key) = open_stamp
            && self.notes.viewer_stamp.as_ref() != Some(&key)
        {
            self.notes.viewer_stamp = Some(key);
            self.refresh_notes();
            changed = true;
        }
        if let Some(pending) = self.notes.pending_edit.clone()
            && self
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == pending && !viewer.is_binary)
        {
            self.notes.pending_edit = None;
            if !self.edit_mode {
                self.enter_edit_mode();
            }
            changed = true;
        }
        changed
    }

    /// Show the Notes tab of the inspector (closing a clean viewer so the list is visible).
    pub fn show_notes(&mut self) {
        if self.editor.as_ref().is_some_and(|editor| editor.dirty) {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.save_or_discard_the_editor_buffer_before_leaving_the_file_viewer",
            ));
            self.set_inspector_tab(InspectorTab::Notes);
            return;
        }
        if self.viewer.is_some() {
            self.close_viewer();
        }
        self.refresh_notes();
        self.set_inspector_tab(InspectorTab::Notes);
    }

    /// Toggle the side-by-side Markdown preview for notes.
    pub fn toggle_notes_split(&mut self) {
        let next = !self.notes.split;
        self.set_notes_split(next);
    }

    pub fn set_notes_split(&mut self, on: bool) {
        self.notes.split = on;
        self.status = StatusMessage::info(if on {
            crate::i18n::tr("state.msg.notes_preview_split_on")
        } else {
            crate::i18n::tr("state.msg.notes_preview_split_off")
        });
    }

    /// Create a new markdown note in `.lumen/notes` and open it in the editor.
    pub fn new_note(&mut self) -> Option<String> {
        if self.editor.as_ref().is_some_and(|editor| editor.dirty) {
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
        if self.editor.as_ref().is_some_and(|editor| editor.dirty)
            && self
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path != rel)
        {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.save_or_discard_the_editor_buffer_before_opening_another_note",
            ));
            return;
        }
        self.notes.pending_edit = Some(rel.to_owned());
        self.inspector_open = true;
        self.set_focus(FocusArea::Files);
        self.open_file(rel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-notes", name)
    }

    fn settle(state: &mut State) {
        for _ in 0..400 {
            state.tick();
            if state.viewer.is_some() && state.edit_mode {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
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

    #[test]
    fn new_note_writes_in_workspace_and_opens_in_editor_with_split() {
        let dir = temp_dir("new");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        let rel = state.new_note().expect("note created");
        assert!(rel.starts_with(".lumen/notes/"));
        let file = dir.join(&rel);
        assert!(file.is_file());
        let text = fs::read_to_string(&file).unwrap_or_default();
        assert!(text.starts_with("# Note"));
        settle(&mut state);
        let viewer = state.inspector().viewer.expect("note opened");
        assert_eq!(viewer.path, rel);
        assert!(state.edit_mode);
        assert!(state.note_split_active());
        state.toggle_notes_split();
        assert!(!state.note_split_active());
        state.toggle_notes_split();
        assert!(state.note_split_active());
        assert_eq!(state.notes().len(), 1);
        assert_eq!(state.notes()[0].title, "Note");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_tracks_titles_and_workspace_switches() {
        let dir = temp_dir("list");
        let other = temp_dir("other");
        let notes = dir.join(NOTES_DIR);
        assert!(fs::create_dir_all(&notes).is_ok());
        assert!(fs::write(notes.join("plan.md"), "# Release plan\n\nBody").is_ok());
        assert!(fs::write(notes.join("scratch.md"), "no heading").is_ok());
        assert!(fs::write(notes.join("ignored.txt"), "x").is_ok());
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        state.refresh_notes();
        let entries = state.notes();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|entry| entry.title == "Release plan"));
        assert!(entries.iter().any(|entry| entry.title == "scratch"));
        assert!(!state.open_note("../plan.md"));
        assert!(!state.open_note("..\\plan.md"));
        assert!(state.open_note("plan.md"));
        settle(&mut state);
        assert!(state.edit_mode);
        assert_eq!(
            state.inspector().viewer.map(|viewer| viewer.path.clone()),
            Some(".lumen/notes/plan.md".to_owned())
        );
        state.show_notes();
        assert_eq!(state.inspector_tab(), InspectorTab::Notes);
        state.set_workspace(&other);
        state.tick();
        assert!(state.notes().is_empty());
        assert!(!state.open_note("plan.md"));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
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

    #[test]
    fn split_requires_a_note_and_preview_toggle_keeps_source() {
        let dir = temp_dir("split");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        assert!(!state.note_split_active());
        let note = dir.join(NOTES_DIR);
        assert!(fs::create_dir_all(&note).is_ok());
        assert!(fs::write(note.join("a.md"), "# A\n").is_ok());
        assert!(state.open_note("a.md"));
        settle(&mut state);
        assert!(state.note_split_active());
        assert!(state.notes_split());
        state.set_notes_split(false);
        assert!(!state.note_split_active());
        let _ = fs::remove_dir_all(&dir);
    }
}
