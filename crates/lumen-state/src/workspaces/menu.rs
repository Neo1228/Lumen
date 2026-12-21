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

    /// Keyboard route to the context menu of the active workspace card (the pointer opens it on
    /// right-click): the menu opens beside the sidebar, since the card's rect is not known here.
    pub fn open_active_workspace_menu(&mut self) {
        let Some(index) = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .position(|row| row.active)
        else {
            return;
        };
        let (_, height) = self.panels().viewport;
        self.handle_context(
            lumen_core::layout::RAIL_W + 24.0,
            (height * 0.35).max(60.0),
            Some(format!("ws.card.{index}")),
        );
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

    /// Notes and colours saved per worktree path (Edit Details).
    pub(crate) fn nav_prefs_for_details(
        &self,
    ) -> (
        std::collections::BTreeMap<String, String>,
        std::collections::BTreeMap<String, String>,
    ) {
        let prefs = &self.nav.list.prefs;
        (prefs.notes.clone(), prefs.colors.clone())
    }

    /// Menu row: pin the worktree to the top of its list, or unpin it.
    pub fn toggle_workspace_pin(&mut self, path: &str) {
        let pinned = &mut self.nav.list.prefs.pinned;
        if !pinned.remove(path) {
            pinned.insert(path.to_owned());
        }
        self.save_nav_prefs();
    }

    /// Menu row: mark finished work in the worktree unread (the title turns bold and the card
    /// gets its unread dot), or read. The open workspace is always read.
    pub fn toggle_workspace_unread(&mut self, path: &str) {
        if self.nav.list.unread.contains_key(path) {
            self.clear_workspace_unread(path);
        } else {
            self.mark_workspace_unread(std::path::Path::new(path), "lumen");
        }
    }

    /// Menu row: silence or restore notifications from the worktree.
    pub fn toggle_workspace_mute(&mut self, path: &str) {
        let muted = self.is_workspace_muted(std::path::Path::new(path));
        self.set_workspace_muted_path(path, !muted);
    }

    /// Edit Details: the display name, notes and accent colour of a worktree. Empty values reset.
    pub fn set_workspace_details(&mut self, path: &str, title: &str, notes: &str, color: &str) {
        let notes = crate::util::shorten(notes.trim(), 600);
        let prefs = &mut self.nav.list.prefs;
        if notes.is_empty() {
            prefs.notes.remove(path);
        } else {
            prefs.notes.insert(path.to_owned(), notes);
        }
        let color = color.trim();
        if color.is_empty() {
            prefs.colors.remove(path);
        } else {
            prefs.colors.insert(path.to_owned(), color.to_owned());
        }
        self.set_workspace_title(path, title);
    }

    /// Edit Details: the reviews and tasks attached to a worktree. An empty list clears them.
    pub fn set_workspace_links(&mut self, path: &str, links: Vec<super::attach::WorkspaceLink>) {
        let prefs = &mut self.nav.list.prefs;
        if links.is_empty() {
            prefs.links.remove(path);
        } else {
            prefs.links.insert(path.to_owned(), links);
        }
        self.save_nav_prefs();
    }

    /// Reviews and tasks attached to the worktree at `path`.
    pub fn workspace_links(&self, path: &str) -> Vec<super::attach::WorkspaceLink> {
        self.nav
            .list
            .prefs
            .links
            .get(path)
            .cloned()
            .unwrap_or_default()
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

    /// The delete chord: with a workspace context menu open it deletes that row's workspace,
    /// otherwise it confirms deleting the current one.
    pub(crate) fn delete_workspace_by_chord(&mut self) {
        if self.input().context_menu.is_some() {
            self.delete_menu_workspace();
        } else {
            self.run_surface_action("workspace.delete");
        }
    }

    /// `workspace.delete`: run the enabled Delete row of the workspace context menu that is open.
    pub(crate) fn delete_menu_workspace(&mut self) {
        let Some(key) = self.input().context_menu.and_then(|menu| menu.key.clone()) else {
            return;
        };
        let delete = self.context_menu_entries(&key).into_iter().find(|entry| {
            entry.enabled && matches!(entry.action, crate::menus::MenuAction::RemoveWorkspace(_))
        });
        if let Some(entry) = delete {
            self.run_menu_action(entry.action);
        }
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
        let delete_branch = self.settings_ui().workflow().delete_branch_on_remove;
        self.spawn_task(
            label,
            move || {
                worktree_scan::remove_with_branch(
                    &root,
                    &canonical,
                    branch.as_deref(),
                    false,
                    delete_branch,
                )
            },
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
