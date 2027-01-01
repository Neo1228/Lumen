//! Results of the file-tree scan, file open and diagnostics workers.

use std::sync::mpsc::TryRecvError;

use lumen_editor::diagnostics::Checked;

use crate::State;
use crate::lsp::diagnostics_summary;
use crate::status::StatusMessage;
use crate::types::{FocusArea, PickerKind, ViewerState};

impl State {
    pub(super) fn poll_async_io(&mut self) -> bool {
        let mut changed = self.poll_scan_results();
        if self.poll_file_watcher() {
            changed = true;
        }
        if self.poll_open_results() {
            changed = true;
        }
        if self.poll_file_git_status() {
            changed = true;
        }
        if self.poll_diagnostics_result() {
            changed = true;
        }
        if self.code.diag.auto_pending && !self.code.diag.running {
            self.code.diag.auto_pending = false;
            self.run_diagnostics(false);
            changed = true;
        }
        let pending = self.chat.approval.gate.pending_count();
        if pending != self.chat.approval.last_pending {
            self.chat.approval.last_pending = pending;
            self.sync_approval_notifications();
            changed = true;
        }
        changed
    }

    fn poll_scan_results(&mut self) -> bool {
        let Some(rx) = self.files.tree.scan_rx.take() else {
            return false;
        };
        let mut changed = false;
        while let Ok(result) = rx.try_recv() {
            self.files.tree.pending_scans = self.files.tree.pending_scans.saturating_sub(1);
            if result.epoch != self.files.tree.epoch {
                continue;
            }
            self.files.tree.loading_dirs.remove(&result.dir);
            if let Some(error) = result.error {
                if result.dir.is_empty() {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.could_not_list_workspace_error",
                        &[(
                            "error",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                        )],
                    ));
                }
            } else {
                let dir = result.dir;
                if result.offset == 0 {
                    self.files
                        .tree
                        .dir_children
                        .insert(dir.clone(), result.entries);
                } else {
                    let list = self.files.tree.dir_children.entry(dir.clone()).or_default();
                    let existing = list.len();
                    if result.offset == existing {
                        list.extend(result.entries);
                    }
                }
                if result.has_more {
                    self.files.tree.dir_more.insert(dir);
                } else {
                    self.files.tree.dir_more.remove(&dir);
                }
                self.bump_file_tree();
                self.file_rows_changed();
            }
            changed = true;
        }
        self.files.tree.scan_rx = Some(rx);
        changed
    }

    fn poll_open_results(&mut self) -> bool {
        let Some(rx) = self.files.tree.open_rx.take() else {
            return false;
        };
        let mut changed = false;
        while let Ok(result) = rx.try_recv() {
            self.files.tree.pending_open = self.files.tree.pending_open.saturating_sub(1);
            changed = true;
            if result.seq != self.files.tree.open_seq {
                continue;
            }
            if let Some(error) = result.error {
                self.ws.restore_scroll = None;
                self.files.tree.pending_open_line = None;
                self.code.tools.tabs.pending_preview_intent = false;
                self.code.tools.tabs.pending_new_preview = false;
                self.status = StatusMessage::from(error);
                continue;
            }
            self.show_opened_file(result);
            self.trim_tab_text();
        }
        self.files.tree.open_rx = Some(rx);
        if self.files.tree.pending_open == 0 && self.restoring_buffers() {
            if let Some(path) = self.take_restore_next() {
                self.reopen_file(&path);
            }
            changed = true;
        }
        changed
    }

    /// Put a freshly read file into the viewer and focus it.
    fn show_opened_file(&mut self, result: crate::files::OpenResult) {
        self.begin_opened_tab();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.viewing_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(result.path))),
            )],
        ));
        self.remember_file(&result.path);
        let selected_line = self
            .files
            .tree
            .pending_open_line
            .take()
            .map(|line| line - 1);
        let lower = result.path.to_lowercase();
        let markdown = !result.is_binary
            && (lower.ends_with(".md")
                || lower.ends_with(".markdown")
                || (!result.truncated
                    && lower.ends_with(".ipynb")
                    && lumen_editor::notebook::notebook_to_markdown(&result.lines.join("\n"))
                        .is_some()));
        let explicit_preview = std::mem::take(&mut self.files.tree.pending_preview);
        let default_view = self.app.settings_ui.prefs.markdown_default_view;
        let (want_preview, want_split) = if !markdown {
            (false, false)
        } else if explicit_preview {
            (true, false)
        } else {
            match default_view {
                crate::settings::MarkdownDefaultView::Source => (false, false),
                crate::settings::MarkdownDefaultView::Preview => (true, false),
                crate::settings::MarkdownDefaultView::Split => (false, true),
            }
        };
        self.drop_clean_editor();
        self.preview.viewer = Some(ViewerState {
            rev: 0,
            path: result.path,
            is_binary: result.is_binary,
            size: result.size,
            lines: std::sync::Arc::new(result.lines),
            image_png: result.image_png,
            encoding: result.encoding,
            eol: result.eol,
            truncated: result.truncated,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line,
        });
        if !self.editor_in_centre() {
            self.reveal_inspector();
        }
        self.preview.viewer_preview = want_preview;
        self.preview.viewer_split_preview = want_split;
        let max_scroll = self.viewer_content_bound();
        let restored = self.ws.restore_scroll.take();
        let wanted = restored.or_else(|| {
            let line = selected_line.filter(|_| !want_preview)?;
            Some(self.viewer_scroll_for_line(line))
        });
        self.preview.viewer_scroll = wanted.unwrap_or(0.0).clamp(0.0, max_scroll);
        self.set_focus(FocusArea::Viewer);
        self.palette.picker = PickerKind::None;
        self.finish_opened_tab();
        if let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        {
            self.show_editor_centre(&path);
        }
        self.after_file_shown();
        self.save();
    }

    fn poll_diagnostics_result(&mut self) -> bool {
        let Some(rx) = self.code.diag.rx.take() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Checked {
                diagnostics,
                failure,
            }) => {
                self.code.diag.running = false;
                self.code.diag.completed = true;
                let count = diagnostics.len();
                let print = self.code.diag.requested;
                let summary = diagnostics_summary(&diagnostics);
                self.code.diagnostics = diagnostics;
                let failed = failure.as_ref().map(|why| {
                    let why = lumen_core::visible::reveal(why);
                    lumen_i18n::tr_with("editor_files.check.failed", &[("why", &why)])
                });
                self.code.diag.failure = failure;
                self.status = match &failed {
                    Some(failed) => StatusMessage::error(failed.clone()),
                    None if count == 0 => {
                        StatusMessage::from(lumen_i18n::tr("state.msg.no_diagnostics"))
                    }
                    None => StatusMessage::from(lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.count_diagnostics",
                        &[(
                            "count",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                        )],
                    )),
                };
                if print {
                    let found = (count > 0).then(|| format!("Diagnostics ({count}):\n{summary}"));
                    let lines: Vec<String> = failed.into_iter().chain(found).collect();
                    self.push_system(if lines.is_empty() {
                        lumen_i18n::tr("korean.msg.diagnostics_clean_0_findings")
                    } else {
                        lines.join("\n")
                    });
                    self.code.diag.requested = false;
                }
                true
            }
            Err(TryRecvError::Empty) => {
                self.code.diag.rx = Some(rx);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.code.diag.running = false;
                self.status = StatusMessage::error(lumen_i18n::tr(
                    "state.msg.diagnostics_failed_worker_stopped_without_results",
                ));
                true
            }
        }
    }
}
