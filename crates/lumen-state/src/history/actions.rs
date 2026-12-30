//! What the history page does with its rows: open, select, fork, delete and export.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_common::text::title_slug;
use lumen_core::session::fresh_session_id;
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::model::{Msg, RoleKind, Session};
use crate::session::shareable_text;
use crate::status::StatusMessage;

/// Data-directory subfolder for exported transcripts.
const EXPORTS_DIR: &str = "exports";

impl State {
    /// Open session `session_id` in the chat tab and close the page.
    pub fn history_open(&mut self, session_id: &str) {
        let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.session_no_longer_exists"));
            return;
        };
        self.select_session(index);
    }

    pub fn history_toggle_select(&mut self, session_id: &str) {
        if self.pages.history.selected.contains(session_id) {
            self.pages.history.selected.remove(session_id);
        } else {
            self.pages.history.selected.insert(session_id.to_owned());
        }
    }

    /// Select every currently visible row; when all are selected, clear them.
    pub fn history_select_all(&mut self) {
        let rows = self.history_rows();
        let all_selected = !rows.is_empty()
            && rows
                .iter()
                .all(|row| self.pages.history.selected.contains(&row.session_id));
        if all_selected {
            for row in &rows {
                self.pages.history.selected.remove(&row.session_id);
            }
        } else {
            for row in rows {
                self.pages.history.selected.insert(row.session_id);
            }
        }
    }

    pub fn history_clear_selection(&mut self) {
        self.pages.history.selected.clear();
    }

    /// Fork session `session_id` into a new session at the top of the list, keeping the source.
    pub fn history_fork(&mut self, session_id: &str) -> Option<String> {
        let mut source = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)?
            .clone();
        let Some(messages) = self.transcript(&source).map(std::borrow::Cow::into_owned) else {
            self.history_unreadable(&source.title);
            return None;
        };
        source.messages = messages;
        let serial = self.chats.next_serial();
        let fork_id = fresh_session_id(serial);
        let title = format!("{} (fork)", shorten(&source.title, 48));
        let fork = Session {
            extra: Default::default(),
            id: fork_id.clone(),
            parent_id: Some(source.id.clone()),
            title: title.clone(),
            badge: source.badge,
            badge_color: source.badge_color,
            messages: source.messages,
            updated: now_secs(),
            unread: false,
        };
        self.chats.sessions.insert(0, fork);
        self.chats.active = self.chats.active.saturating_add(1);
        if let Some(meta) = self.pages.history.meta.get(session_id).cloned() {
            self.pages.history.meta.insert(fork_id, meta);
        }
        self.sync_open_tabs();
        self.pages.history.last_action = format!("Forked {title}");
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.forked_session_title",
            &[(
                "title",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&title)),
            )],
        ));
        self.save();
        Some(title)
    }

    pub fn history_delete(&mut self, session_id: &str) {
        let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            return;
        };
        self.delete_session_at(index);
        self.pages.history.selected.remove(session_id);
        self.pages.history.last_action = lumen_i18n::tr_args(
            "state.msg.deleted_count_session",
            &[("count", lumen_i18n::Arg::Str("1"))],
        );
    }

    /// Delete every selected session, newest-index first so indices stay valid.
    pub fn history_delete_selected(&mut self) -> usize {
        // Rows the filters hide stay: the button acts on what the page shows.
        let mut targets: Vec<usize> = self
            .history_selected_shown()
            .map(|(index, _)| index)
            .collect();
        targets.sort_unstable_by(|a, b| b.cmp(a));
        let count = targets.len();
        for (nth, index) in targets.into_iter().enumerate() {
            let id = self
                .chats
                .sessions
                .get(index)
                .map(|session| session.id.clone())
                .unwrap_or_default();
            self.delete_session_now(index, nth > 0);
            self.pages.history.selected.remove(&id);
        }
        let message = if count == 1 {
            lumen_i18n::tr_args(
                "state.msg.deleted_count_session",
                &[(
                    "count",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                )],
            )
        } else {
            lumen_i18n::tr_args(
                "a11y_i18n.plural.state.msg.deleted_count_sessions",
                &[(
                    "count",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                )],
            )
        };
        self.pages.history.last_action = message.clone();
        self.status = StatusMessage::info(message);
        count
    }

    fn history_unreadable(&mut self, title: &str) {
        self.status = StatusMessage::error(lumen_i18n::tr_with(
            "korean.msg.the_transcript_of_could_not_be_read_back",
            &[("a1", &title)],
        ));
    }

    /// Export one session's transcript as Markdown under `<data dir>/exports/`.
    pub fn history_export(&mut self, session_id: &str) -> bool {
        let Some(session) = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)
        else {
            return false;
        };
        let path = self.host.data_dir.join(EXPORTS_DIR).join(format!(
            "{}-transcript.md",
            title_slug(&shareable_text(&session.title))
        ));
        let Some(body) = self
            .transcript(session)
            .map(|messages| shareable_text(&session_markdown(&session.title, &messages)))
        else {
            let title = session.title.clone();
            self.history_unreadable(&title);
            return false;
        };
        let shown = path.display().to_string();
        self.pages.history.last_action = format!("Exported {shown}");
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.exporting_to", &[("shown", &shown)]),
            move || {
                path.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| lumen_core::fsutil::write_atomic(&path, &body))
                    .map_err(|err| err.to_string())
            },
            move |s, written| match written {
                Ok(()) => {
                    s.status = StatusMessage::success(lumen_i18n::tr_args(
                        "state.msg.exported_shown",
                        &[(
                            "shown",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&shown)),
                        )],
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.export_failed_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    ));
                }
            },
        );
        true
    }

    /// Whether the bulk-delete button is armed for its confirming second press.
    pub fn history_delete_selected_armed_state(&self) -> bool {
        self.pages
            .history
            .confirm_delete
            .is_some_and(|at| at.elapsed() < Duration::from_secs(6))
    }

    /// First press arms the bulk delete; a second press within six seconds deletes the selection.
    /// Returns true when the sessions were deleted.
    pub fn history_delete_selected_armed(&mut self) -> bool {
        if self.history_delete_selected_armed_state() {
            self.pages.history.confirm_delete = None;
            self.history_delete_selected();
            true
        } else {
            self.pages.history.confirm_delete = Some(Instant::now());
            self.pages.history.last_action = lumen_i18n::tr("session.undo.press_again");
            false
        }
    }

    /// Export every selected session, one Markdown file each.
    pub fn history_export_selected(&mut self) -> usize {
        let dir = self.host.data_dir.join(EXPORTS_DIR);
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut unreadable = None;
        for (_, session) in self.history_selected_shown() {
            match self.transcript(session) {
                Some(messages) => files.push((
                    dir.join(format!(
                        "{}-transcript.md",
                        title_slug(&shareable_text(&session.title))
                    )),
                    shareable_text(&session_markdown(&session.title, &messages)),
                )),
                None => unreadable = Some(session.title.clone()),
            }
        }
        if let Some(title) = unreadable {
            self.history_unreadable(&title);
            return 0;
        }
        if files.is_empty() {
            return 0;
        }
        let count = files.len();
        let dir_owned = dir;
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.exporting_sessions", &[("count", &count)]),
            move || {
                fs::create_dir_all(&dir_owned).map_err(|err| err.to_string())?;
                for (path, body) in &files {
                    lumen_core::fsutil::write_atomic(path, body.as_bytes())
                        .map_err(|err| err.to_string())?;
                }
                Ok::<usize, String>(count)
            },
            move |s, written| match written {
                Ok(n) => {
                    s.pages.history.last_action = format!("Exported {n} sessions");
                    s.status = StatusMessage::success(lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.exported_n_sessions",
                        &[("n", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&n)))],
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.export_failed_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    ));
                }
            },
        );
        count
    }
}

fn shorten(text: &str, max: usize) -> String {
    lumen_core::textutil::ellipsize(text, max)
}

fn session_markdown(title: &str, messages: &[Msg]) -> String {
    let mut out = format!("# {title}\n\n");
    for msg in messages {
        let who = match msg.role {
            RoleKind::User => "User",
            RoleKind::Assistant => "Assistant",
            RoleKind::System => "System",
        };
        out.push_str(&format!("## {who}\n\n{}\n\n", msg.text));
    }
    out
}
