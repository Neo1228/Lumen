//! State the file explorer keeps beyond the scanned tree, plus its small field helpers.

use std::time::{Duration, Instant};

use lumen_core::jobs::Job;
use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;

use super::super::git_status::GitRead;
use super::view::InlineMode;
use crate::file_trash::Trashed;

/// Longest history of reversible file operations.
pub(super) const HISTORY_MAX: usize = 50;
/// How long type-ahead keeps matching after the last character.
pub(super) const TYPEAHEAD_WINDOW: Duration = Duration::from_secs(1);
/// Pointer travel before a pressed explorer row becomes a drag.
pub(super) const FILE_DRAG_SLOP: f32 = 6.0;

/// A reversible file-tree operation kept on the undo stack.
#[derive(Clone, Debug)]
pub(crate) enum FileOp {
    /// Newly created empty file(s) or folder(s), workspace-relative.
    Created { paths: Vec<String>, is_dir: bool },
    /// Renames and moves: `(from, to)` workspace-relative pairs.
    Renamed { pairs: Vec<(String, String)> },
    /// Paths moved to the Trash.
    Trashed { items: Vec<Trashed> },
}

impl FileOp {
    pub(super) fn describe(&self) -> String {
        match self {
            Self::Created { paths, is_dir } => {
                let what = if *is_dir {
                    crate::i18n::tr("state.msg.folder")
                } else {
                    crate::i18n::tr("state.msg.file")
                };
                match paths.first() {
                    Some(path) => crate::i18n::tr_args(
                        "state.msg.creating_path",
                        &[(
                            "path",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                        )],
                    ),
                    None => crate::i18n::tr_args(
                        "state.msg.creating_what",
                        &[(
                            "what",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                        )],
                    ),
                }
            }
            Self::Renamed { pairs } => match pairs.first() {
                Some((from, to)) => crate::i18n::tr_args(
                    "state.msg.moving_from_to_to",
                    &[
                        (
                            "from",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&from)),
                        ),
                        ("to", crate::i18n::Arg::Str(&crate::i18n::display_arg(&to))),
                    ],
                ),
                None => crate::i18n::tr("state.msg.moving_files"),
            },
            Self::Trashed { items } => match items.len() {
                1 => crate::i18n::tr_args(
                    "state.msg.deleting_path",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(items
                                .first()
                                .map(|item| item.original.display().to_string())
                                .unwrap_or_default()),
                        )),
                    )],
                ),
                n => crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.deleting_count_items",
                    &[(
                        "count",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&n)),
                    )],
                ),
            },
        }
    }
}

/// An open inline input.
#[derive(Clone, Debug)]
pub(crate) struct InlineEdit {
    pub(crate) mode: InlineMode,
    pub(crate) target: String,
    pub(crate) field: TextField,
}

/// The explorer's name filter box.
#[derive(Clone, Debug)]
pub(crate) struct FileFilter {
    pub(crate) field: TextField,
    pub(crate) focused: bool,
}

/// A pressed row that may become a drag.
#[derive(Clone, Debug)]
pub(crate) struct FilePress {
    pub(crate) path: String,
    pub(crate) start: (f32, f32),
}

/// A drag in progress: the paths carried and the folder under the pointer.
#[derive(Clone, Debug)]
pub(crate) struct FileDrag {
    pub(crate) paths: Vec<String>,
    pub(crate) over: Option<String>,
}

/// Everything the file explorer keeps beyond the scanned tree.
#[derive(Default)]
pub(crate) struct ExplorerState {
    pub(crate) visible: ExplorerVisibility,
    pub(crate) selected: Vec<String>,
    pub(crate) cursor: Option<String>,
    pub(crate) anchor: Option<String>,
    pub(crate) inline: Option<InlineEdit>,
    pub(crate) filter: Option<FileFilter>,
    pub(crate) history: Vec<FileOp>,
    pub(crate) future: Vec<FileOp>,
    pub(crate) git: GitRead,
    /// The running read and the folder it reads.
    pub(crate) git_job: Option<(std::path::PathBuf, Job<GitRead>)>,
    /// A change arrived while the read ran: one more read follows it.
    pub(crate) git_dirty: bool,
    /// An observed change arrived while the read ran: one more read follows it after a rest.
    pub(crate) git_churn: bool,
    /// When the running read started.
    pub(crate) git_started: Option<Instant>,
    /// The folder last read and the earliest time an observed change may read it again.
    pub(crate) git_rest: Option<(std::path::PathBuf, Instant)>,
    /// A read put off until the rest is over.
    pub(crate) git_due: Option<Instant>,
    pub(crate) suppress_activate: bool,
    pub(crate) press: Option<FilePress>,
    pub(crate) drag: Option<FileDrag>,
    pub(crate) typeahead: (String, Option<Instant>),
    /// Hover-expand and edge-scroll timers of a row drag.
    pub(crate) assist: super::drag_assist::DragAssist,
}

/// Show-dotfiles and show-git-ignored switches (both on by default).
pub(crate) struct ExplorerVisibility {
    pub(crate) dotfiles: bool,
    pub(crate) ignored: bool,
}

impl Default for ExplorerVisibility {
    fn default() -> Self {
        Self {
            dotfiles: true,
            ignored: true,
        }
    }
}

impl std::fmt::Debug for ExplorerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExplorerState")
            .field("selected", &self.selected)
            .field("cursor", &self.cursor)
            .field("history", &self.history.len())
            .finish_non_exhaustive()
    }
}

pub(super) fn new_field(text: &str) -> TextField {
    let mut field = TextField::with_text(Lines::Single, text);
    field.move_doc_end(false);
    field
}

pub(super) fn edit_field(field: &mut TextField, key: &KeyInput) -> bool {
    match key {
        KeyInput::Text(text) => {
            let clean: String = text.chars().filter(|c| !c.is_control()).collect();
            if !clean.is_empty() {
                field.insert(&clean);
            }
        }
        KeyInput::Backspace => {
            field.backspace();
        }
        KeyInput::Delete => {
            field.delete_forward();
        }
        KeyInput::Left => field.move_left(false),
        KeyInput::Right => field.move_right(false),
        KeyInput::Home => field.move_line_start(false),
        KeyInput::End => field.move_line_end(false),
        KeyInput::Undo => {
            field.undo();
        }
        KeyInput::Redo => {
            field.redo();
        }
        KeyInput::SelectAll => field.select_all(),
        _ => return false,
    }
    true
}

pub(super) fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{}/{name}", parent.trim_end_matches('/'))
    }
}

pub(super) fn parent_of(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(dir, _)| dir.to_owned())
        .unwrap_or_default()
}

pub(super) fn inline_field(text: &str) -> TextField {
    let mut field = new_field(text);
    field.select_all();
    field
}

pub(crate) fn drop_dir_from_key(key: &str) -> Option<String> {
    if let Some(dir) = key.strip_prefix("dir.") {
        return Some(dir.trim_matches('/').to_owned());
    }
    if let Some(file) = key.strip_prefix("file.") {
        return Some(parent_of(file.trim_matches('/')));
    }
    None
}
