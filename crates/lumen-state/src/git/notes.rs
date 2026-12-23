//! Review notes on diff lines: a note names a file and a line, is kept per
//! repository on disk, and can be sent to the agent as one prompt.

use std::path::{Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

use super::diff::{DiffLayout, DiffSource, LineKind};
use crate::State;
use crate::status::StatusMessage;

/// Longest note body kept.
const MAX_NOTE_CHARS: usize = 4000;

/// Which side of a diff a note's line number counts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteSide {
    /// The old file: a removed line.
    Old,
    /// The new file: an added or unchanged line.
    New,
}

/// One note on one line of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNote {
    pub id: u64,
    pub path: String,
    pub line: u32,
    pub side: NoteSide,
    pub body: String,
    pub created: u64,
    /// Already sent to the agent.
    #[serde(default)]
    pub sent: bool,
    /// Last line of a range note (`0` for a note on one line); `line` is the first.
    #[serde(default)]
    pub end: u32,
    /// The code of the range, at most four lines (a final `…` when it was cut).
    #[serde(default)]
    pub quote: String,
    /// Marked resolved by the user.
    #[serde(default)]
    pub resolved: bool,
}

/// Lines of code a range note keeps as its quote.
pub(crate) const QUOTE_LINES: usize = 4;

impl ReviewNote {
    /// A quote-safe block an agent reads without guessing.
    pub fn format(&self) -> String {
        let escaped = self
            .body
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\r', "\\r")
            .replace('\n', "\\n");
        let removed = if self.side == NoteSide::Old {
            " (removed)"
        } else {
            ""
        };
        let place = if self.line == 0 {
            "Scope: file".to_owned()
        } else if self.is_range() {
            format!("Lines: {}-{}{removed}", self.line, self.end)
        } else {
            format!("Line: {}{removed}", self.line)
        };
        let quote = if self.quote.is_empty() {
            String::new()
        } else {
            let lines: Vec<String> = self.quote.lines().map(|l| format!("> {l}")).collect();
            format!("\nQuote:\n{}", lines.join("\n"))
        };
        format!(
            "File: {}\n{place}{quote}\nUser comment: \"{escaped}\"",
            self.path
        )
    }

    /// The note covers more than one line.
    pub fn is_range(&self) -> bool {
        self.end > self.line && self.line > 0
    }

    /// Last line the note covers.
    pub fn last_line(&self) -> u32 {
        if self.is_range() { self.end } else { self.line }
    }

    /// The quoted code, line by line.
    pub fn quote_lines(&self) -> Vec<&str> {
        self.quote.lines().collect()
    }
}

/// Why review notes could not be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotesSaveError {
    /// Serializing the notes failed.
    Encode(String),
    /// Creating the notes folder failed.
    Directory(String),
    /// Writing the notes file failed.
    Write(String),
}

impl std::fmt::Display for NotesSaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Encode(message) | Self::Directory(message) | Self::Write(message) => {
                f.write_str(message)
            }
        }
    }
}

impl std::error::Error for NotesSaveError {}

/// The notes of the open repository.
#[derive(Debug, Default)]
pub struct ReviewNotes {
    root: Option<PathBuf>,
    items: Vec<ReviewNote>,
    save: Option<Job<Result<(), NotesSaveError>>>,
    save_again: bool,
}

impl ReviewNotes {
    pub(crate) fn is_loaded(&self) -> bool {
        self.root.is_some()
    }

    pub(crate) fn install(&mut self, root: &Path, notes: Vec<ReviewNote>) {
        self.root = Some(root.to_path_buf());
        // Notes added before the read finished stay.
        let mut merged = notes;
        for note in std::mem::take(&mut self.items) {
            if !merged.iter().any(|n| n.id == note.id) {
                merged.push(note);
            }
        }
        self.items = merged;
    }

    pub fn all(&self) -> &[ReviewNote] {
        &self.items
    }

    /// Notes on `path`, by line.
    pub fn for_path(&self, path: &str) -> Vec<&ReviewNote> {
        let mut notes: Vec<&ReviewNote> = self.items.iter().filter(|n| n.path == path).collect();
        notes.sort_by_key(|n| (n.line, n.id));
        notes
    }

    pub fn count_for(&self, path: &str) -> usize {
        self.items.iter().filter(|n| n.path == path).count()
    }

    pub fn unsent(&self) -> usize {
        self.items.iter().filter(|n| !n.sent).count()
    }

    fn next_id(&self) -> u64 {
        self.items.iter().map(|n| n.id).max().unwrap_or(0) + 1
    }

    /// Files with notes, in the order of their first note.
    pub fn files(&self) -> Vec<&str> {
        let mut files: Vec<&str> = Vec::new();
        for note in &self.items {
            if !files.contains(&note.path.as_str()) {
                files.push(&note.path);
            }
        }
        files.sort_unstable();
        files
    }
}

/// FNV-1a: a stable name for a repository's notes file.
fn root_key(root: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn notes_path(data_dir: &Path, root: &Path) -> PathBuf {
    data_dir
        .join("review-notes")
        .join(format!("{}.json", root_key(root)))
}

/// Read the saved notes of `root`; a missing or unreadable file has none.
pub(crate) fn load_notes(data_dir: &Path, root: &Path) -> Vec<ReviewNote> {
    crate::persist::read_capped_at(&notes_path(data_dir, root), 4 * 1024 * 1024)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

impl State {
    /// Write the notes off the UI thread; a second change during a write queues one more write.
    fn notes_save(&mut self) {
        let Some(root) = self.scm.notes.root.clone() else {
            return;
        };
        if self.scm.notes.save.is_some() {
            self.scm.notes.save_again = true;
            return;
        }
        let path = notes_path(&self.data_dir, &root);
        let items = self.scm.notes.items.clone();
        self.scm.notes.save = Some(Job::spawn(crate::i18n::inherit(move || {
            let text = serde_json::to_string_pretty(&items)
                .map_err(|e| NotesSaveError::Encode(e.to_string()))?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| NotesSaveError::Directory(e.to_string()))?;
            }
            lumen_core::fsutil::write_atomic(&path, text)
                .map_err(|e| NotesSaveError::Write(e.to_string()))
        })));
    }

    /// Poll the notes write from `tick`. `true` when it finished.
    pub(crate) fn poll_notes_save(&mut self) -> bool {
        let Some(job) = self.scm.notes.save.take() else {
            return false;
        };
        match job.poll() {
            JobPoll::Pending => {
                self.scm.notes.save = Some(job);
                false
            }
            JobPoll::Lost => true,
            JobPoll::Done(result) => {
                if let Err(said) = result {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_save_review_notes_said",
                        &[(
                            "said",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&said)),
                        )],
                    ));
                }
                if std::mem::take(&mut self.scm.notes.save_again) {
                    self.notes_save();
                }
                true
            }
        }
    }

    pub(crate) fn notes_save_pending(&self) -> bool {
        self.scm.notes.save.is_some()
    }

    /// Open the note card under line `line` of the open diff (a click on its `+`).
    pub fn note_open(&mut self, line: usize) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let Some(code) = diff.lines.get(line) else {
            return;
        };
        let anchor = match (code.kind, code.old, code.new) {
            (LineKind::Meta, _, _) => return,
            (LineKind::Removed, Some(old), _) => (NoteSide::Old, old),
            (_, _, Some(new)) => (NoteSide::New, new),
            _ => return,
        };
        diff.selected = Some(line);
        diff.draft = Some(super::diff::DraftAnchor {
            line,
            side: anchor.0,
            number: anchor.1,
            edit: None,
            from: line,
            end_number: anchor.1,
        });
        self.scm.note.set_text("");
        self.scm.note.clear_history();
        self.diff_rebuild();
        self.diff_reveal_draft();
        self.scm_focus_field(super::scm::ScmField::Note);
    }

    /// The `+` of a line: opens a note on it. With Shift held it makes a range instead, from the
    /// line the draft or the last click is on to this one.
    pub fn note_open_press(&mut self, line: usize) {
        let shift = self
            .scm
            .depth
            .press_mods
            .take()
            .filter(|(_, _, at)| at.elapsed() < std::time::Duration::from_secs(3))
            .is_some_and(|(shift, _, _)| shift);
        if shift && self.note_extend_range(line) {
            return;
        }
        self.note_open(line);
    }

    /// Make the note being typed (or a new one starting at the selected line) cover the lines
    /// from its first line to `line`. `false` when there is nothing to extend or the lines have
    /// no common side.
    pub fn note_extend_range(&mut self, line: usize) -> bool {
        let Some(diff) = self.scm.diff.as_mut() else {
            return false;
        };
        let (side, first) = match diff.draft {
            Some(d) if d.edit.is_none() => (d.side, d.from),
            Some(_) => return false,
            None => {
                let Some(sel) = diff.selected else {
                    return false;
                };
                let side = match diff.lines.get(sel).map(|l| l.kind) {
                    Some(LineKind::Removed) => NoteSide::Old,
                    _ => NoteSide::New,
                };
                (side, sel)
            }
        };
        let Some((from, last)) = diff.range_bounds(side, first, line) else {
            return false;
        };
        let (Some(number), Some(end_number)) =
            (diff.number_on(side, from), diff.number_on(side, last))
        else {
            return false;
        };
        let keep = diff.draft.and_then(|d| d.edit);
        diff.selected = Some(last);
        diff.draft = Some(super::diff::DraftAnchor {
            line: last,
            side,
            number,
            edit: keep,
            from,
            end_number,
        });
        let fresh = self.scm.note.text().is_empty();
        if fresh {
            self.scm.note.clear_history();
        }
        self.diff_rebuild();
        self.diff_reveal_draft();
        self.scm_focus_field(super::scm::ScmField::Note);
        true
    }

    /// Cmd+Shift+A: add a note on the line last clicked.
    pub fn note_open_selected(&mut self) -> bool {
        let line = self.scm.diff.as_ref().and_then(|d| d.selected);
        match line {
            Some(line) => {
                self.note_open(line);
                true
            }
            None => {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.click_a_line_of_the_diff_first",
                ));
                false
            }
        }
    }

    /// Edit a note in place: its card becomes the draft card with the text filled in.
    pub fn note_edit(&mut self, id: u64) {
        let Some(note) = self.scm.notes.items.iter().find(|n| n.id == id).cloned() else {
            return;
        };
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let find = |number: u32| {
            diff.lines.iter().position(|l| match note.side {
                NoteSide::Old => l.kind == LineKind::Removed && l.old == Some(number),
                NoteSide::New => l.kind != LineKind::Removed && l.new == Some(number),
            })
        };
        let (Some(from), Some(line)) = (find(note.line), find(note.last_line())) else {
            return;
        };
        diff.selected = Some(line);
        diff.draft = Some(super::diff::DraftAnchor {
            line,
            side: note.side,
            number: note.line,
            edit: Some(id),
            from,
            end_number: note.last_line(),
        });
        self.scm.note.set_text(&note.body);
        self.scm.note.clear_history();
        self.diff_rebuild();
        self.diff_reveal_draft();
        self.scm_focus_field(super::scm::ScmField::Note);
    }

    pub fn note_cancel(&mut self) {
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.draft = None;
        }
        self.scm.note.set_text("");
        self.fields.kb_focus = None;
        self.diff_rebuild();
    }

    /// Save the typed note.
    pub fn note_submit(&mut self) {
        let body: String = self
            .scm
            .note
            .text()
            .trim()
            .chars()
            .take(MAX_NOTE_CHARS)
            .collect();
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let Some(draft) = diff.draft else {
            return;
        };
        if body.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.write_the_note_first"));
            return;
        }
        let path = diff.path.clone();
        diff.draft = None;
        let range_end = if draft.end_number > draft.number {
            draft.end_number
        } else {
            0
        };
        let quote = diff.range_quote(draft.side, draft.from, draft.line);
        if let Some(edit) = draft.edit {
            if let Some(note) = self.scm.notes.items.iter_mut().find(|n| n.id == edit) {
                note.body = body;
                note.sent = false;
                note.line = draft.number;
                note.end = range_end;
                note.quote = quote;
            }
            self.scm.note.set_text("");
            self.fields.kb_focus = None;
            self.diff_rebuild();
            self.notes_save();
            self.status =
                StatusMessage::success(crate::i18n::tr("state.msg.saved_the_review_note"));
            return;
        }
        let id = self.scm.notes.next_id();
        self.scm.notes.items.push(ReviewNote {
            id,
            path,
            line: draft.number,
            side: draft.side,
            body,
            created: now_secs(),
            sent: false,
            end: range_end,
            quote,
            resolved: false,
        });
        self.scm.note.set_text("");
        self.fields.kb_focus = None;
        self.diff_rebuild();
        self.notes_save();
        self.status = StatusMessage::success(crate::i18n::tr("state.msg.added_a_review_note"));
    }

    pub fn note_delete(&mut self, id: u64) {
        self.scm.notes.items.retain(|n| n.id != id);
        self.diff_rebuild();
        self.notes_save();
    }

    /// Toggle whether a note is resolved.
    pub fn note_toggle_resolved(&mut self, id: u64) {
        if let Some(note) = self.scm.notes.items.iter_mut().find(|note| note.id == id) {
            note.resolved = !note.resolved;
        }
        self.notes_save();
    }

    /// Drop every note on one file.
    pub fn note_clear_file(&mut self, path: &str) {
        self.scm.notes.items.retain(|n| n.path != path);
        self.diff_rebuild();
        self.notes_save();
    }

    pub fn notes_clear_all(&mut self) {
        self.scm.notes.items.clear();
        self.diff_rebuild();
        self.notes_save();
    }

    /// Drop the notes already sent to the agent.
    pub fn notes_clear_sent(&mut self) {
        let before = self.scm.notes.items.len();
        self.scm.notes.items.retain(|note| !note.sent);
        if self.scm.notes.items.len() != before {
            self.diff_rebuild();
            self.notes_save();
        }
    }

    /// The text of every note not sent yet, as the agent receives it.
    pub fn notes_prompt(&self) -> Option<String> {
        let unsent: Vec<String> = self
            .scm
            .notes
            .items
            .iter()
            .filter(|n| !n.sent)
            .map(ReviewNote::format)
            .collect();
        if unsent.is_empty() {
            return None;
        }
        Some(format!(
            "Review notes on the changes in this repository. Address each one:\n\n{}",
            unsent.join("\n\n")
        ))
    }

    /// Send the unsent notes to the agent as a prompt.
    pub fn notes_send(&mut self) {
        let Some(prompt) = self.notes_prompt() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_unsent_review_notes"));
            return;
        };
        if self.busy() {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.stop_the_active_turn_before_sending_review_notes",
            ));
            return;
        }
        if self.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if !self.start_chat(index, prompt) {
            return;
        }
        for note in &mut self.scm.notes.items {
            note.sent = true;
        }
        self.notes_save();
        self.status = StatusMessage::success(crate::i18n::tr(
            "state.msg.sent_the_review_notes_to_the_agent",
        ));
    }

    /// Copy the unsent notes to the clipboard.
    pub fn notes_copy(&mut self) {
        let Some(prompt) = self.notes_prompt() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_unsent_review_notes"));
            return;
        };
        self.status = StatusMessage::from(if self.clipboard_set(&prompt) {
            crate::i18n::tr("state.msg.copied_the_review_notes")
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Open the diff of a note's file and bring the note into view.
    pub fn note_jump(&mut self, id: u64) {
        let Some(note) = self.scm.notes.items.iter().find(|n| n.id == id).cloned() else {
            return;
        };
        let entry = self.scm.snapshot.as_ref().and_then(|s| {
            // The working tree version first: that is where the note was written.
            [
                super::scm::ScmArea::Changes,
                super::scm::ScmArea::Staged,
                super::scm::ScmArea::Untracked,
            ]
            .into_iter()
            .find_map(|area| {
                s.entries
                    .iter()
                    .find(|e| e.area == area && e.path == note.path)
            })
            .cloned()
        });
        let (source, old) = match entry {
            Some(e) => (
                match e.area {
                    super::scm::ScmArea::Staged => DiffSource::Staged,
                    super::scm::ScmArea::Untracked => DiffSource::Untracked,
                    _ => DiffSource::Unstaged,
                },
                e.old_path,
            ),
            None => (DiffSource::Unstaged, None),
        };
        self.set_inspector_tab(super::scm::InspectorTab::SourceControl);
        self.open_diff_for(&note.path, old.as_deref(), source, Some(id));
    }

    /// The layout new diffs open in, from Settings.
    pub(crate) fn default_diff_layout(&self) -> DiffLayout {
        match self.settings_ui.prefs.diff_default_view {
            crate::settings::DiffDefaultView::SideBySide => DiffLayout::Split,
            crate::settings::DiffDefaultView::Inline => DiffLayout::Inline,
        }
    }
}
