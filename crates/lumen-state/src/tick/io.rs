//! Results of the file-tree scan, file open and diagnostics workers.

use std::sync::mpsc::TryRecvError;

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
        if self.diag.auto_pending && !self.diag.running {
            self.diag.auto_pending = false;
            self.run_diagnostics(false);
            changed = true;
        }
        let pending = self.approval.gate.pending_count();
        if pending != self.approval.last_pending {
            self.approval.last_pending = pending;
            self.sync_approval_notifications();
            changed = true;
        }
        changed
    }

    fn poll_scan_results(&mut self) -> bool {
        let Some(rx) = self.tree.scan_rx.take() else {
            return false;
        };
        let mut changed = false;
        while let Ok(result) = rx.try_recv() {
            self.tree.pending_scans = self.tree.pending_scans.saturating_sub(1);
            if result.epoch != self.tree.epoch {
                continue;
            }
            self.tree.loading_dirs.remove(&result.dir);
            if let Some(error) = result.error {
                if result.dir.is_empty() {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_list_workspace_error",
                        &[(
                            "error",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&error)),
                        )],
                    ));
                }
            } else {
                let dir = result.dir;
                if result.offset == 0 {
                    self.tree.dir_children.insert(dir.clone(), result.entries);
                } else {
                    let list = self.tree.dir_children.entry(dir.clone()).or_default();
                    let existing = list.len();
                    if result.offset == existing {
                        list.extend(result.entries);
                    }
                }
                if result.has_more {
                    self.tree.dir_more.insert(dir);
                } else {
                    self.tree.dir_more.remove(&dir);
                }
                self.bump_file_tree();
                self.file_rows_changed();
            }
            changed = true;
        }
        self.tree.scan_rx = Some(rx);
        changed
    }

    fn poll_open_results(&mut self) -> bool {
        let Some(rx) = self.tree.open_rx.take() else {
            return false;
        };
        let mut changed = false;
        while let Ok(result) = rx.try_recv() {
            self.tree.pending_open = self.tree.pending_open.saturating_sub(1);
            changed = true;
            if result.seq != self.tree.open_seq {
                continue;
            }
            if let Some(error) = result.error {
                self.restore_scroll = None;
                self.tree.pending_open_line = None;
                self.tools.tabs.pending_preview_intent = false;
                self.tools.tabs.pending_new_preview = false;
                self.status = StatusMessage::from(error);
                continue;
            }
            self.show_opened_file(result);
        }
        self.tree.open_rx = Some(rx);
        if self.tree.pending_open == 0 && self.restoring_buffers() {
            if let Some(path) = self.take_restore_next() {
                self.open_file(&path);
            }
            changed = true;
        }
        changed
    }

    /// Put a freshly read file into the viewer and focus it.
    fn show_opened_file(&mut self, result: crate::files::OpenResult) {
        self.begin_opened_tab();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.viewing_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(result.path))),
            )],
        ));
        self.remember_file(&result.path);
        let selected_line = self.tree.pending_open_line.take().map(|line| line - 1);
        let lower = result.path.to_lowercase();
        let markdown = !result.is_binary
            && (lower.ends_with(".md")
                || lower.ends_with(".markdown")
                || (!result.truncated
                    && lower.ends_with(".ipynb")
                    && lumen_editor::notebook::notebook_to_markdown(&result.lines.join("\n"))
                        .is_some()));
        let explicit_preview = std::mem::take(&mut self.tree.pending_preview);
        let default_view = self.settings_ui.prefs.markdown_default_view;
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
        self.viewer = Some(ViewerState {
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
            self.inspector_open = true;
        }
        self.viewer_preview = want_preview;
        self.viewer_split_preview = want_split;
        let max_scroll = self.viewer_content_bound();
        let restored = self.restore_scroll.take();
        let wanted = restored.or_else(|| {
            let line = selected_line.filter(|_| !want_preview)?;
            Some(self.viewer_scroll_for_line(line))
        });
        self.viewer_scroll = wanted.unwrap_or(0.0).clamp(0.0, max_scroll);
        self.set_focus(FocusArea::Viewer);
        self.picker = PickerKind::None;
        self.finish_opened_tab();
        if let Some(path) = self.viewer.as_ref().map(|viewer| viewer.path.clone()) {
            self.show_editor_centre(&path);
        }
        self.after_file_shown();
        self.save();
    }

    fn poll_diagnostics_result(&mut self) -> bool {
        let Some(rx) = self.diag.rx.take() else {
            return false;
        };
        match rx.try_recv() {
            Ok(diagnostics) => {
                self.diag.running = false;
                self.diag.completed = true;
                let count = diagnostics.len();
                let print = self.diag.requested;
                let summary = diagnostics_summary(&diagnostics);
                self.diagnostics = diagnostics;
                self.status = StatusMessage::from(if count == 0 {
                    crate::i18n::tr("state.msg.no_diagnostics")
                } else {
                    crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.count_diagnostics",
                        &[(
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        )],
                    )
                });
                if print {
                    self.push_system(if count == 0 {
                        crate::i18n::tr("korean.msg.diagnostics_clean_0_findings")
                    } else {
                        format!("Diagnostics ({count}):\n{}", summary)
                    });
                    self.diag.requested = false;
                }
                true
            }
            Err(TryRecvError::Empty) => {
                self.diag.rx = Some(rx);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.diag.running = false;
                self.status = StatusMessage::error(crate::i18n::tr(
                    "state.msg.diagnostics_failed_worker_stopped_without_results",
                ));
                true
            }
        }
    }
}
