//! Diff viewer and review notes.

use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;
use crate::types::{FocusArea, ViewerState};

/// Most lines shown in the `/git diff` viewer.
const MAX_DIFF_LINES: usize = 3000;
/// Largest diff output copied into the `/git diff` viewer, in bytes.
const MAX_DIFF_OUTPUT_BYTES: usize = 300_000;

impl State {
    pub(crate) fn open_git_diff(&mut self, rest: &str) {
        let mut staged = false;
        let mut path: Option<String> = None;
        let parts = match crate::slash::words::split_words(rest) {
            Ok(parts) => parts,
            Err(err) => {
                self.push_system(format!("Usage: /diff [staged] [path]: {err}"));
                return;
            }
        };
        for part in parts {
            if part == "--staged" || part == "staged" || part == "--cached" || part == "cached" {
                staged = true;
            } else {
                path = Some(part);
            }
        }
        let mut args: Vec<&str> = lumen_core::git::DIFF_NO_COLOR.to_vec();
        if staged {
            args.push("--cached");
        }
        if let Some(path) = path.as_deref() {
            args.push("--");
            args.push(path);
        }
        self.git_task(&args, move |s, result| {
            let output = match result {
                Ok(text) => text,
                Err(err) => {
                    s.push_system(format!("Git diff failed: {err}"));
                    return;
                }
            };
            if !s.task_workspace_is_current() {
                s.push_system(crate::i18n::tr(
                    "korean.msg.git_diff_finished_after_the_workspace_ch",
                ));
                return;
            }
            s.show_git_diff(&output, staged);
        });
    }

    pub(super) fn show_git_diff(&mut self, output: &str, staged: bool) {
        if output.trim().is_empty() {
            self.push_system(crate::i18n::tr("korean.msg.no_diff_to_show"));
            return;
        }
        let path = if staged {
            "git diff --cached"
        } else {
            "git diff"
        };
        let all_lines: Vec<&str> = output.lines().collect();
        let truncated = all_lines.len() > MAX_DIFF_LINES || output.len() > MAX_DIFF_OUTPUT_BYTES;
        let lines: Vec<String> = all_lines
            .iter()
            .take(MAX_DIFF_LINES)
            .map(|line| (*line).to_owned())
            .collect();
        let size = output.len() as u64;
        self.drop_clean_editor();
        self.preview.viewer = Some(ViewerState {
            rev: 0,
            path: path.to_owned(),
            is_binary: false,
            size,
            lines: std::sync::Arc::new(lines),
            image_png: None,
            encoding: None,
            eol: None,
            truncated,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.reveal_inspector();
        self.preview.viewer_scroll = 0.0;
        self.set_focus(FocusArea::Viewer);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.viewing_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path_label(path)))),
            )],
        ));
        self.save();
    }

    pub(crate) fn handle_review_note(&mut self, rest: &str) {
        let note = rest.trim();
        if note.is_empty() {
            self.push_system(crate::i18n::tr(
                "korean.msg.usage_note_text_select_a_line_in_the_vie",
            ));
            return;
        }
        if self.turn_is_here() {
            self.push_system(crate::i18n::tr(
                "korean.msg.stop_the_active_turn_before_sending_a_re",
            ));
            return;
        }
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.push_system(crate::i18n::tr(
                "korean.msg.open_a_file_or_diff_and_select_a_line_to",
            ));
            return;
        };
        let line = viewer.selected_line.unwrap_or(0) + 1;
        let message = crate::i18n::tr_with(
            "korean.msg.review_note_on",
            &[("a1", &viewer.path), ("line", &line), ("note", &note)],
        );
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        self.start_chat(index, message);
    }
}
