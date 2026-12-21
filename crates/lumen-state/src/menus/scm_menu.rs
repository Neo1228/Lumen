//! Source Control context menus: a changed-file row (`scm.row.<Area>.<path>`) and a directory
//! row of the tree view (`scm.dir.<Area>.<path>`). Rows reuse the hover actions of the panel
//! (view, stage, unstage, discard) and add the path actions every file row offers.

use crate::State;
use crate::git::{ScmArea, ScmEntry, ScmKind};
use crate::status::StatusMessage;

use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

/// What a Source Control row menu entry does to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmRowOp {
    /// Open the diff (or the conflict view) of the row.
    View,
    /// Open the file itself in the editor.
    OpenFile,
    Stage,
    Unstage,
    /// Ask before discarding the change (or deleting an untracked file).
    Discard,
    CopyPath,
    CopyRelativePath,
    Reveal,
}

fn area_from_name(name: &str) -> Option<ScmArea> {
    ScmArea::ALL
        .into_iter()
        .find(|area| format!("{area:?}") == name)
}

/// `<Area>.<path>` of a row key tail.
fn split_key(tail: &str) -> Option<(ScmArea, String)> {
    let (area, path) = tail.split_once('.')?;
    Some((area_from_name(area)?, path.to_owned()))
}

fn op(area: ScmArea, path: &str, op: ScmRowOp) -> MenuAction {
    MenuAction::ScmRow {
        area,
        path: path.to_owned(),
        op,
    }
}

fn path_rows(
    area: ScmArea,
    path: &str,
    exists: bool,
    root: &std::path::Path,
    is_dir: bool,
) -> Vec<MenuEntry> {
    let absolute = root.join(path);
    let terminal_dir = if is_dir {
        absolute.clone()
    } else {
        absolute
            .parent()
            .map_or_else(|| root.to_path_buf(), std::path::Path::to_path_buf)
    };
    vec![
        after_separator(entry("Copy Path", op(area, path, ScmRowOp::CopyPath))),
        entry(
            "Copy Relative Path",
            op(area, path, ScmRowOp::CopyRelativePath),
        ),
        disabled_unless(
            entry(
                super::file_ops::reveal_label(),
                op(area, path, ScmRowOp::Reveal),
            ),
            exists,
        ),
        entry(
            "Open in Terminal",
            MenuAction::OpenInTerminal(terminal_dir.to_string_lossy().into_owned()),
        ),
    ]
}

impl State {
    pub(super) fn scm_find_entry(&self, area: ScmArea, path: &str) -> Option<ScmEntry> {
        if area == ScmArea::Branch {
            return self
                .scm_branch_entries()
                .into_iter()
                .find(|e| e.path == path)
                .cloned();
        }
        self.scm_snapshot()?
            .entries
            .iter()
            .find(|e| e.area == area && e.path == path)
            .cloned()
    }

    fn scm_row_kind(&self, area: ScmArea, path: &str) -> Option<ScmKind> {
        self.scm_find_entry(area, path).map(|e| e.kind)
    }

    /// Menu rows of a Source Control key, or `None` for any other key.
    pub(super) fn scm_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if let Some((area, path)) = key.strip_prefix("scm.dir.").and_then(split_key) {
            let mut rows = path_rows(area, &path, true, &self.scm_root(), true);
            if let Some(first) = rows.first_mut() {
                first.separator_before = false;
            }
            return Some(rows);
        }
        let (area, path) = key.strip_prefix("scm.row.").and_then(split_key)?;
        let kind = self.scm_row_kind(area, &path)?;
        let exists = kind != ScmKind::Deleted && self.scm_root().join(&path).exists();
        let mut rows = vec![entry("View Changes", op(area, &path, ScmRowOp::View))];
        rows.push(disabled_unless(
            entry("Open File", op(area, &path, ScmRowOp::OpenFile)),
            exists,
        ));
        match area {
            ScmArea::Staged => rows.push(after_separator(entry(
                "Unstage",
                op(area, &path, ScmRowOp::Unstage),
            ))),
            ScmArea::Changes | ScmArea::Untracked => rows.push(after_separator(entry(
                "Stage",
                op(area, &path, ScmRowOp::Stage),
            ))),
            _ => {}
        }
        if matches!(area, ScmArea::Changes | ScmArea::Untracked) {
            let label = if area == ScmArea::Untracked {
                "Delete Untracked File"
            } else if kind == ScmKind::Deleted {
                "Restore File"
            } else {
                "Discard Changes"
            };
            rows.push(MenuEntry {
                destructive: true,
                ..entry(label, op(area, &path, ScmRowOp::Discard))
            });
        }
        rows.extend(path_rows(area, &path, exists, &self.scm_root(), false));
        Some(rows)
    }
}

/// Run a Source Control row action; hands back every other action.
pub(super) fn run_action(state: &mut State, action: MenuAction) -> Result<(), MenuAction> {
    let MenuAction::ScmRow {
        area,
        path,
        op: what,
    } = action
    else {
        return Err(action);
    };
    match what {
        ScmRowOp::View => {
            if let Some(found) = state.scm_find_entry(area, &path) {
                state.scm_open_entry(&found);
            }
        }
        ScmRowOp::OpenFile => state.open_file(&path),
        ScmRowOp::Stage => state.scm_stage(&path),
        ScmRowOp::Unstage => {
            let old = state
                .scm_find_entry(area, &path)
                .and_then(|entry| entry.old_path);
            state.scm_unstage(&path, old.as_deref());
        }
        ScmRowOp::Discard => state.scm_request_discard(area, &path),
        ScmRowOp::CopyPath => {
            let absolute = state.scm_root().join(&path).display().to_string();
            state.copy_text(&absolute, "path");
        }
        ScmRowOp::CopyRelativePath => state.copy_text(&path, "relative path"),
        ScmRowOp::Reveal => {
            let absolute = state.scm_root().join(&path);
            state.status =
                StatusMessage::from(if super::file_ops::reveal_in_file_manager(&absolute) {
                    crate::i18n::tr_args(
                        "state.msg.revealed_rel",
                        &[(
                            "rel",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                        )],
                    )
                } else {
                    crate::i18n::tr("state.msg.could_not_open_the_file_manager")
                });
        }
    }
    Ok(())
}
