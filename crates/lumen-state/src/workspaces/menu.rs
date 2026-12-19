//! Workspace card actions behind the row context menu: open, rename, copy path, open in a
//! terminal, sleep, archive and remove. These live on the card's context menu instead of
//! hover-only buttons.

use std::fs;
use std::path::PathBuf;

use crate::State;
use crate::status::StatusMessage;
use lumen_workspace::worktree_scan;

use super::list::WorkspaceRowView;

impl State {
    /// Row of the workspace list at the flat index the sidebar keys cards by.
    pub fn workspace_row_view(&self, index: usize) -> Option<WorkspaceRowView> {
        self.workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .nth(index)
    }

    /// Set the display title of the worktree at `path`; an empty title returns to the folder name.
    pub fn set_workspace_title(&mut self, path: &str, title: &str) {
        let title = crate::util::shorten(title.trim(), 80);
        let prefs = &mut self.nav.list.prefs;
        if title.is_empty() {
            prefs.titles.remove(path);
        } else {
            prefs.titles.insert(path.to_owned(), title.clone());
        }
        self.save_nav_prefs();
        self.status = StatusMessage::info(if title.is_empty() {
            crate::i18n::tr("state.msg.workspace_name_reset")
        } else {
            crate::i18n::tr_args(
                "state.msg.workspace_renamed_to_title",
                &[(
                    "title",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&title)),
                )],
            )
        });
    }

    /// Menu row: switch to the workspace and prefill `/worktree rename <name>` in the composer.
    pub(crate) fn rename_workspace_row(&mut self, path: &str) {
        let current = self.cwd.to_string_lossy().into_owned();
        if current != path {
            self.open_workspace_row(path);
        }
        let target = PathBuf::from(path);
        let active = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        if active != fs::canonicalize(&target).unwrap_or_else(|_| target.clone()) {
            return;
        }
        let name = self
            .nav
            .list
            .prefs
            .titles
            .get(path)
            .cloned()
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| {
                target
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
            });
        self.prefill_composer(&format!("/worktree rename {name}"));
    }

    /// Menu row: open a terminal in the worktree at `path`.
    pub(crate) fn open_workspace_terminal(&mut self, path: &str) {
        let target = PathBuf::from(path);
        if !target.is_dir() {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.folder_missing_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
            return;
        }
        self.nav.list.prefs.sleeping.remove(path);
        let canonical = fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        self.set_workspace(&target);
        let active = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        if active != canonical {
            return;
        }
        self.open_terminal();
    }

    /// Menu row: remove the worktree at `path` on a worker. A dirty worktree is refused unless
    /// the cleanup dialog forces it, so no uncommitted work disappears from one menu press.
    pub(crate) fn remove_workspace_row(&mut self, path: &str) {
        let target = PathBuf::from(path);
        let canonical = fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        if self.cwd.starts_with(&canonical) {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.switch_to_another_workspace_first",
            ));
            return;
        }
        let found = self.nav.list.repos.iter().find_map(|repo| {
            if repo.root == canonical {
                return None;
            }
            repo.items.iter().find_map(|item| {
                let item_path = &item.entry.path;
                (*item_path == canonical || item_path.to_string_lossy() == path).then(|| {
                    (
                        repo.root.clone(),
                        item.entry.branch.clone(),
                        item_path
                            .file_name()
                            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                    )
                })
            })
        });
        let Some((root, branch, name)) = found else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.the_main_checkout_stays_in_the_list",
            ));
            return;
        };
        let removed_path = path.to_owned();
        let label = format!("Removing {name}");
        self.spawn_task(
            label,
            move || worktree_scan::remove(&root, &canonical, branch.as_deref(), false),
            move |s, result| match result {
                Ok(()) => {
                    let prefs = &mut s.nav.list.prefs;
                    prefs.sleeping.remove(&removed_path);
                    prefs.archived.remove(&removed_path);
                    prefs.titles.remove(&removed_path);
                    s.save_nav_prefs();
                    s.request_workspace_scan();
                    s.status = StatusMessage::success(crate::i18n::tr_args(
                        "state.msg.removed_workspace_name",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                        )],
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_remove_name_err",
                        &[
                            (
                                "name",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                            ),
                            (
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            ),
                        ],
                    ));
                }
            },
        );
    }
}
