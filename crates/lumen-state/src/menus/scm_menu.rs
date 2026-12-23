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
    /// Resolve a delete/modify conflict by keeping the file.
    KeepFile,
    /// Resolve a delete/modify conflict by accepting the deletion.
    KeepDeletion,
    /// Append the path to the repository's `.gitignore`.
    AddToGitignore,
    /// Check out the recorded commit of the submodule.
    UpdateSubmodule,
}

/// What a History commit row menu entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmCommitOp {
    CopyHash,
    CopyMessage,
    /// Open the commit's page on the remote host.
    OpenRemote,
    /// Ask the agent to explain the commit.
    Explain,
    /// Name a new branch that starts at the commit.
    CreateBranch,
    /// Merge the commit into the current branch.
    Merge,
    /// Rebase the current branch onto the commit.
    Rebase,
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

    /// Menu rows of a History commit row (`scm.commit.<id>`).
    fn scm_commit_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let id = key.strip_prefix("scm.commit.")?;
        if id.len() < 7 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.scm.depth.commits.iter().find(|c| c.id == id)?;
        let commit = |op| MenuAction::ScmCommit {
            id: id.to_owned(),
            op,
        };
        Some(vec![
            entry(
                &crate::i18n::tr("git.history.open_remote"),
                commit(ScmCommitOp::OpenRemote),
            ),
            entry(
                &crate::i18n::tr("git.history.copy_hash"),
                commit(ScmCommitOp::CopyHash),
            ),
            entry(
                &crate::i18n::tr("git.history.copy_message"),
                commit(ScmCommitOp::CopyMessage),
            ),
            after_separator(entry(
                &crate::i18n::tr("git.history.explain"),
                commit(ScmCommitOp::Explain),
            )),
            after_separator(entry(
                &crate::i18n::tr("git.history.create_branch"),
                commit(ScmCommitOp::CreateBranch),
            )),
            entry(
                &crate::i18n::tr("git.history.merge"),
                commit(ScmCommitOp::Merge),
            ),
            entry(
                &crate::i18n::tr("git.history.rebase"),
                commit(ScmCommitOp::Rebase),
            ),
        ])
    }

    /// Run a row of the History commit menu.
    fn scm_run_commit_op(&mut self, id: &str, op: ScmCommitOp) {
        match op {
            ScmCommitOp::CopyHash => self.scm_copy_commit_id(id),
            ScmCommitOp::CopyMessage => self.git_task(
                &["log", "-1", "--format=%B", id],
                |s, result| match result {
                    Ok(text) => {
                        let ok = s.clipboard_set(text.trim_end());
                        s.status = StatusMessage::from(if ok {
                            crate::i18n::tr("git.history.message_copied")
                        } else {
                            crate::status::copy_failed().to_owned()
                        });
                    }
                    Err(err) => s.status = StatusMessage::error(err.to_string()),
                },
            ),
            ScmCommitOp::OpenRemote => {
                let id = id.to_owned();
                let remote = self
                    .scm_snapshot()
                    .and_then(|s| s.remote.clone())
                    .unwrap_or_else(|| "origin".to_owned());
                self.git_task(&["remote", "get-url", &remote], move |s, result| {
                    let url = result
                        .ok()
                        .and_then(|text| lumen_integrations::forge::parse_remote(text.trim()))
                        .and_then(|remote| remote.commit_url(&id));
                    s.status = match url {
                        Some(url) if crate::os::open_in_browser(&url) => {
                            StatusMessage::success(url)
                        }
                        Some(_) => StatusMessage::error(crate::i18n::tr(
                            "state.msg.browser_open_external_failed",
                        )),
                        None => StatusMessage::error(crate::i18n::tr("git.history.no_remote")),
                    };
                });
            }
            ScmCommitOp::CreateBranch => self.scm_branch_begin_create_at(id),
            ScmCommitOp::Merge => self.scm_commit_merge(id),
            ScmCommitOp::Rebase => self.scm_commit_rebase(id),
            ScmCommitOp::Explain => {
                let subject = self
                    .scm
                    .depth
                    .commits
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.subject.clone())
                    .unwrap_or_default();
                let prompt = crate::i18n::tr_args(
                    "git.history.explain_prompt",
                    &[
                        ("id", crate::i18n::Arg::Str(id)),
                        (
                            "subject",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&subject)),
                        ),
                    ],
                );
                self.send_prompt_text(&prompt);
            }
        }
    }

    /// Menu rows of a Source Control key, or `None` for any other key.
    pub(super) fn scm_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if let Some(rows) = self.scm_commit_menu_entries(key) {
            return Some(rows);
        }
        if let Some((area, path)) = key.strip_prefix("scm.dir.").and_then(split_key) {
            let mut rows = path_rows(area, &path, true, &self.scm_root(), true);
            if area == ScmArea::Untracked {
                rows.insert(
                    0,
                    entry(
                        &crate::i18n::tr("git.scm.add_gitignore"),
                        op(area, &path, ScmRowOp::AddToGitignore),
                    ),
                );
            }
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
            ScmArea::Conflicts if self.scm_conflict_is_deletion(&path) => {
                rows.push(disabled_unless(
                    after_separator(entry(
                        &crate::i18n::tr("git.conflict.keep_file"),
                        op(area, &path, ScmRowOp::KeepFile),
                    )),
                    exists,
                ));
                rows.push(entry(
                    &crate::i18n::tr("git.conflict.keep_deletion"),
                    op(area, &path, ScmRowOp::KeepDeletion),
                ));
            }
            ScmArea::Conflicts => rows.push(after_separator(entry(
                &crate::i18n::tr("git.conflict.mark_resolved"),
                op(area, &path, ScmRowOp::Stage),
            ))),
            _ => {}
        }
        if area == ScmArea::Untracked {
            rows.push(entry(
                &crate::i18n::tr("git.scm.add_gitignore"),
                op(area, &path, ScmRowOp::AddToGitignore),
            ));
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
        if self.scm_submodule_label(&path).is_some() {
            rows.push(entry(
                &crate::i18n::tr("git.submodule.update"),
                op(area, &path, ScmRowOp::UpdateSubmodule),
            ));
        }
        rows.extend(path_rows(area, &path, exists, &self.scm_root(), false));
        Some(rows)
    }
}

/// Run a Source Control row action; hands back every other action.
pub(super) fn run_action(state: &mut State, action: MenuAction) -> Result<(), MenuAction> {
    if let MenuAction::ScmCommit { id, op } = &action {
        state.scm_run_commit_op(id, *op);
        return Ok(());
    }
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
        ScmRowOp::UpdateSubmodule => state.scm_submodule_update(Some(&path)),
        ScmRowOp::KeepFile => state.scm_conflict_keep_file(&path),
        ScmRowOp::KeepDeletion => state.scm_conflict_keep_deletion(&path),
        ScmRowOp::AddToGitignore => {
            let is_dir = state.scm_root().join(&path).is_dir();
            state.scm_add_to_gitignore(&path, is_dir);
        }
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
