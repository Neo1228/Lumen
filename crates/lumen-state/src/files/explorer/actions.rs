//! File-explorer actions: copy, delete, move, reveal, open-in, undo/redo and toolbar.

use std::path::{Component, Path, PathBuf};

use super::fs_ops::{
    DeleteOutcome, redo_in, undo_in, viewer_matches_trashed, work_delete, work_move_batch,
};
use super::model::{FileOp, join_rel, parent_of};
use super::view::OpenInApp;
use crate::State;
use crate::status::StatusMessage;

/// Resolve a relative workspace path for an external app, refusing absolute paths and traversal.
fn workspace_path(cwd: &Path, path: &str) -> Option<PathBuf> {
    let rel = Path::new(path.trim());
    if rel.as_os_str().is_empty()
        || rel.is_absolute()
        || rel
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(cwd.join(rel))
}

impl State {
    // ---- actions: copy, delete, move, open-in -----------------------------------------------

    pub fn copy_file_paths(&mut self, paths: &[String], relative: bool) {
        let mut lines = Vec::with_capacity(paths.len());
        for path in paths {
            if relative {
                lines.push(path.clone());
            } else {
                lines.push(
                    crate::common::absolute_in(&self.ws.cwd, path)
                        .display()
                        .to_string(),
                );
            }
        }
        if lines.is_empty() {
            return;
        }
        let what = if relative {
            if lines.len() == 1 {
                "relative path"
            } else {
                "relative paths"
            }
        } else if lines.len() == 1 {
            "path"
        } else {
            "paths"
        };
        self.copy_text(&lines.join("\n"), what);
    }

    pub fn delete_file_paths(&mut self, paths: &[String]) {
        let mut unique: Vec<String> = Vec::new();
        for path in paths {
            let path = path.trim_matches('/').to_owned();
            if !path.is_empty() && !unique.contains(&path) {
                unique.push(path);
            }
        }
        if unique.is_empty() {
            return;
        }
        let Some(trash) = self.files.trash_dir.clone() else {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.trash_is_unavailable_rm_can_delete_permanently",
            ));
            return;
        };
        let cwd = self.ws.cwd.clone();
        let work_paths = unique.clone();
        let label = if unique.len() == 1 {
            format!("Deleting {}", unique[0])
        } else {
            crate::i18n::tr_with("korean.msg.deleting_items", &[("count", &unique.len())])
        };
        self.spawn_task(
            label,
            move || work_delete(&cwd, &trash, &work_paths),
            move |s, outcome| s.land_delete_files(&unique, outcome),
        );
    }

    pub(super) fn land_delete_files(&mut self, requested: &[String], outcome: DeleteOutcome) {
        let current = self.task_workspace_is_current();
        if !outcome.trashed.is_empty() {
            let items = if current {
                if self.preview.viewer.as_ref().is_some_and(|viewer| {
                    outcome
                        .trashed
                        .iter()
                        .any(|item| viewer_matches_trashed(&viewer.path, item))
                }) {
                    self.close_viewer();
                }
                outcome.trashed
            } else {
                Vec::new()
            };
            if current && !items.is_empty() {
                let count = items.len();
                // Undo cannot take files back out of the Recycle Bin, so do not offer it there.
                let recycled = items
                    .iter()
                    .any(|item| item.in_trash == crate::os_ui::recycle_bin());
                self.push_file_op(FileOp::Trashed { items });
                self.files
                    .tree
                    .explorer
                    .selected
                    .retain(|path| !requested.iter().any(|removed| removed == path));
                self.files.tree.explorer.cursor = self.files.tree.explorer.selected.last().cloned();
                self.refresh_files();
                let done = if recycled {
                    crate::i18n::tr_args(
                        "platform.files.moved_to_recycle_bin",
                        &[(
                            "target",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&requested.join(", "))),
                        )],
                    )
                } else if count == 1 {
                    crate::i18n::tr_args(
                        "state.msg.moved_path_to_the_trash_undo_with_hint",
                        &[
                            (
                                "path",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(requested[0]))),
                            ),
                            (
                                "hint",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(undo_hint()))),
                            ),
                        ],
                    )
                } else {
                    crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.moved_count_items_to_the_trash_undo_with_hint",
                        &[
                            (
                                "count",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                            ),
                            (
                                "hint",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(undo_hint()))),
                            ),
                        ],
                    )
                };
                self.status = if outcome.failed.is_empty() {
                    StatusMessage::success(done)
                } else {
                    StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.done_arg0",
                        &[
                            (
                                "done",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&done)),
                            ),
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                    &(outcome.failed.join("; ")),
                                )),
                            ),
                        ],
                    ))
                };
                return;
            }
        }
        if !outcome.failed.is_empty() {
            self.status = StatusMessage::error(outcome.failed.join("; "));
        } else if !current {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.workspace_changed_nothing_was_deleted",
            ));
        }
    }

    pub fn move_file_paths(&mut self, paths: &[String], dest_dir: &str) {
        let dest = dest_dir.trim_matches('/');
        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut error: Option<String> = None;
        for path in paths {
            let path = path.trim_matches('/');
            if path.is_empty() {
                continue;
            }
            if path == dest || dest.starts_with(&format!("{path}/")) {
                error = Some(crate::i18n::tr_args(
                    "state.msg.cannot_move_path_into_itself",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    )],
                ));
                break;
            }
            if parent_of(path) == dest {
                continue;
            }
            let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
            let to = join_rel(dest, name);
            if pairs.iter().any(|(_, existing)| existing == &to) {
                continue;
            }
            pairs.push((path.to_owned(), to));
        }
        if let Some(message) = error {
            self.status = StatusMessage::error(message);
            return;
        }
        if pairs.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_move"));
            return;
        }
        let cwd = self.ws.cwd.clone();
        let work_pairs = pairs.clone();
        let dest = dest.to_owned();
        let label = if pairs.len() == 1 {
            crate::i18n::tr_with(
                "korean.msg.moving_to",
                &[("a1", &(pairs[0].0)), ("dest", &dest)],
            )
        } else {
            crate::i18n::tr_with(
                "korean.msg.moving_items_to",
                &[("count", &pairs.len()), ("dest", &dest)],
            )
        };
        self.spawn_task(
            label,
            move || work_move_batch(&cwd, &work_pairs),
            move |s, result| match result {
                Ok(()) => {
                    s.push_file_op(FileOp::Renamed {
                        pairs: pairs.clone(),
                    });
                    let done = if pairs.len() == 1 {
                        crate::i18n::tr_args(
                            "state.msg.moved_path_to_dest",
                            &[
                                (
                                    "path",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(pairs[0].0))),
                                ),
                                (
                                    "dest",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&dest)),
                                ),
                            ],
                        )
                    } else {
                        crate::i18n::tr_args(
                            "a11y_i18n.plural.state.msg.moved_count_items_to_dest",
                            &[
                                (
                                    "count",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                        &(pairs.len()),
                                    )),
                                ),
                                (
                                    "dest",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&dest)),
                                ),
                            ],
                        )
                    };
                    let select = pairs.last().map(|(_, to)| to.clone());
                    s.finish_tree_op(done, select.as_deref());
                }
                Err(err) => s.status = StatusMessage::error(err.to_string()),
            },
        );
    }

    /// "Reveal in Finder" for the first target path.
    pub fn reveal_file_path(&mut self, path: &str) {
        let Some(abs) = workspace_path(&self.ws.cwd, path) else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.path_must_be_inside_the_workspace_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
            return;
        };
        self.status =
            StatusMessage::from(if crate::menus::file_ops::reveal_in_file_manager(&abs) {
                crate::i18n::tr_args(
                    "state.msg.revealed_path",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    )],
                )
            } else {
                crate::i18n::tr("state.msg.could_not_open_the_file_manager")
            });
    }

    /// Open the workspace-relative `path` (the workspace itself when empty) in the Open in app `id`.
    pub fn open_in_registry_app(&mut self, id: &str, path: &str) {
        let target = if path.trim().is_empty() {
            self.ws.cwd.clone()
        } else if let Some(abs) = workspace_path(&self.ws.cwd, path) {
            abs
        } else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.path_must_be_inside_the_workspace_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
            return;
        };
        self.open_workspace_in(&target.to_string_lossy(), id);
    }

    pub fn open_in_app(&mut self, app: OpenInApp, path: &str) {
        let Some(abs) = workspace_path(&self.ws.cwd, path) else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.path_must_be_inside_the_workspace_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            ));
            return;
        };
        let mut command = lumen_common::proc::command(lumen_common::host::program(app.program()));
        command.args(app.launch_args(&abs));
        self.status = if crate::crash::spawn_reaped(command).is_some() {
            StatusMessage::success(crate::i18n::tr_args(
                "state.msg.opened_path_in_arg0",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    ),
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(app.label()))),
                    ),
                ],
            ))
        } else {
            StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_open_in_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(app.label()))),
                )],
            ))
        };
    }

    // ---- undo and redo ----------------------------------------------------------------------

    pub fn can_undo_file_op(&self) -> bool {
        !self.files.tree.explorer.history.is_empty()
    }

    pub fn can_redo_file_op(&self) -> bool {
        !self.files.tree.explorer.future.is_empty()
    }

    pub fn undo_file_op(&mut self) {
        let Some(op) = self.files.tree.explorer.history.last().cloned() else {
            self.status = StatusMessage::info(crate::status::nothing_to_undo());
            return;
        };
        self.replay_file_op(op, false);
    }

    pub fn redo_file_op(&mut self) {
        let Some(op) = self.files.tree.explorer.future.last().cloned() else {
            self.status = StatusMessage::info(crate::status::nothing_to_redo());
            return;
        };
        self.replay_file_op(op, true);
    }

    pub(super) fn replay_file_op(&mut self, op: FileOp, redo: bool) {
        let cwd = self.ws.cwd.clone();
        let work_op = op.clone();
        let label = if redo {
            format!("Redoing {}", op.describe())
        } else {
            format!("Undoing {}", op.describe())
        };
        let done_text = if redo {
            format!("Redid {}", op.describe())
        } else {
            format!("Undid {}", op.describe())
        };
        self.spawn_task(
            label,
            move || {
                if redo {
                    redo_in(&cwd, &work_op)
                } else {
                    undo_in(&cwd, &work_op)
                }
            },
            move |s, result| match result {
                Ok(()) => {
                    if redo {
                        s.files.tree.explorer.future.pop();
                        s.files.tree.explorer.history.push(op);
                    } else {
                        s.files.tree.explorer.history.pop();
                        s.files.tree.explorer.future.push(op);
                    }
                    s.close_viewer_if_missing();
                    s.finish_tree_op(done_text, None);
                }
                Err(err) => s.status = StatusMessage::error(err.to_string()),
            },
        );
    }

    pub(super) fn close_viewer_if_missing(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return;
        };
        let abs = self.ws.cwd.join(&viewer.path);
        if !abs.exists() {
            self.close_viewer();
        }
    }

    /// Whether any folder is expanded (the toolbar's Collapse All is disabled otherwise).
    pub fn file_any_expanded(&self) -> bool {
        !self.files.tree.expanded_dirs.is_empty()
    }

    pub fn file_collapse_all(&mut self) {
        self.files.tree.expanded_dirs.clear();
        self.bump_file_tree();
        self.file_rows_changed();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.collapsed_folders"));
    }

    /// Open the explorer toolbar menu at the top-right of the inspector.
    pub fn open_file_toolbar_menu(&mut self) {
        let widths = self.layout_widths();
        let x = (self.layout.viewport.0 - widths.inspector + 60.0).max(10.0);
        self.handle_context(x, 96.0, Some("files.toolbar".into()));
    }

    pub(crate) fn file_rows_changed(&mut self) {
        self.clear_missing_selection();
    }
}

fn undo_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘Z"
    } else {
        "Ctrl+Z"
    }
}
