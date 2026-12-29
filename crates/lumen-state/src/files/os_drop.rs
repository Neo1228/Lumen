//! OS drag-and-drop into explorer folders and copying files to the OS clipboard.

use std::path::{Path, PathBuf};

use crate::State;
use crate::status::StatusMessage;

use super::clipboard_files::{self, host_platform};
use super::explorer::drop_dir_from_key;
use super::import;

impl State {
    /// Resolve the explorer folder under the drop pointer, if the drop is over the file tree.
    fn os_drop_folder(&self) -> Option<String> {
        if !self.layout.inspector_open {
            return None;
        }
        let key = self.frame.hovered.as_deref()?;
        let dir = drop_dir_from_key(key)?;
        if dir.is_empty()
            || self.files.tree.dir_children.contains_key(dir.as_str())
            || self.files.tree.expanded_dirs.contains(dir.as_str())
        {
            Some(dir)
        } else {
            None
        }
    }

    /// True while the pointer is inside the open Files inspector pane.
    fn pointer_in_file_tree(&self, x: f32, y: f32) -> bool {
        if !self.layout.inspector_open || self.inspector_tab() != crate::git::InspectorTab::Files {
            return false;
        }
        let widths = self.layout_widths();
        if widths.inspector <= 0.0 {
            return false;
        }
        let left = self.layout.viewport.0.max(1.0) - widths.inspector;
        x >= left
            && x <= self.layout.viewport.0.max(1.0)
            && y >= 0.0
            && y <= self.layout.viewport.1.max(1.0)
    }

    /// The sidebar column under the pointer, when it is open and the pointer is inside it.
    fn pointer_in_sidebar(&self, x: f32, y: f32) -> bool {
        let widths = self.layout_widths();
        widths.sidebar > 0.0
            && x >= widths.rail
            && x < widths.rail + widths.sidebar
            && y >= 0.0
            && y <= self.layout.viewport.1.max(1.0)
    }

    /// True while an OS folder drag hovers the sidebar: the view paints the drop overlay.
    #[must_use]
    pub fn sidebar_drop_hover(&self) -> bool {
        self.frame.os_drop_sidebar_hover
    }

    /// Track an OS drag over the window so the explorer row and the sidebar drop target under
    /// the pointer are hit-tested.
    pub fn os_file_hover(&mut self, path: Option<PathBuf>, x: f32, y: f32) {
        self.frame.os_drop_sidebar_hover = path.is_some() && self.pointer_in_sidebar(x, y);
        self.handle_pointer_move(x, y);
    }

    /// Handle a dropped OS path: a folder dropped on the sidebar opens Add Project prefilled
    /// with it; a drop on the file tree imports into that folder; otherwise the existing
    /// open/attach behaviour runs.
    pub fn os_file_dropped(&mut self, path: PathBuf, x: f32, y: f32) {
        self.frame.os_drop_sidebar_hover = false;
        self.handle_pointer_move(x, y);
        if self.pointer_in_sidebar(x, y) {
            self.drop_folder_on_sidebar(&path);
            return;
        }
        if let Some(dir) = self.os_drop_folder() {
            self.import_paths_into_folder(&dir, vec![path]);
            return;
        }
        if self.pointer_in_file_tree(x, y) {
            self.import_paths_into_folder("", vec![path]);
            return;
        }
        self.attach_dropped_path(&path);
    }

    /// Sidebar drop: a folder opens the Add Project dialog with its path filled in; any other
    /// path gets the "drop a folder" hint.
    fn drop_folder_on_sidebar(&mut self, path: &Path) {
        if path.is_dir() {
            self.open_add_repo_with_path(path);
        } else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.drop_a_folder_to_add_it_as_a_project",
            ));
        }
    }

    /// Copy OS `sources` into workspace folder `dir_rel`, refreshing the tree afterwards.
    pub fn import_paths_into_folder(&mut self, dir_rel: &str, sources: Vec<PathBuf>) {
        if sources.is_empty() {
            return;
        }
        let cwd = self.ws.cwd.clone();
        let dir = dir_rel.trim_matches('/').to_owned();
        let target_for_done = dir.clone();
        self.spawn_task(
            "import files",
            move || {
                let result = import::import_paths(&cwd, &dir, &sources);
                (dir, result)
            },
            move |state, (dir, result): (String, Result<import::ImportReport, String>)| {
                match result {
                    Ok(report) if report.imported.is_empty() => {
                        state.status = StatusMessage::info(if report.skipped.is_empty() {
                            crate::i18n::tr("state.msg.nothing_imported")
                        } else {
                            crate::i18n::tr("state.msg.import_skipped")
                        });
                    }
                    Ok(report) => {
                        state.status = StatusMessage::success(import::describe(&report));
                        // Expand the target folder and rescan it plus the root.
                        if !dir.is_empty() {
                            state.files.tree.expanded_dirs.insert(dir.clone());
                        }
                        if let Ok(root) = lumen_common::paths::canonicalize(&state.ws.cwd) {
                            state.request_dir_scan(root.clone(), String::new());
                            if !dir.is_empty() {
                                state.files.tree.dir_more.remove(&dir);
                                state.request_dir_scan(root, target_for_done);
                            }
                        }
                        state.start_file_git_job();
                        state.bump_file_tree();
                        state.file_rows_changed();
                    }
                    Err(err) => {
                        state.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.import_failed_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            },
        );
    }

    /// Copy selected workspace files to the OS clipboard as file items (folders excluded).
    pub fn copy_files_to_os_clipboard(&mut self, rel_paths: &[String]) {
        let mut files: Vec<PathBuf> = Vec::new();
        for rel in rel_paths {
            let abs = if Path::new(rel).is_absolute() {
                PathBuf::from(rel)
            } else {
                self.ws.cwd.join(rel)
            };
            if abs.is_file() {
                files.push(abs);
            }
        }
        if files.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.no_files_to_copy_to_the_clipboard",
            ));
            return;
        }
        let refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let Some(command) = clipboard_files::file_clipboard_command(&refs, host_platform()) else {
            return;
        };
        let what = if files.len() == 1 {
            crate::i18n::tr("state.msg.file_copied_to_clipboard").to_owned()
        } else {
            crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.files_copied_to_clipboard",
                &[("n", crate::i18n::Arg::Usize(files.len()))],
            )
            .to_owned()
        };
        self.spawn_task(
            "copy files",
            move || clipboard_files::run_file_clipboard(&command),
            move |state, result: Result<(), String>| {
                state.status = match result {
                    Ok(()) => StatusMessage::success(what),
                    Err(err) => StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.copy_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    )),
                };
            },
        );
    }
}
