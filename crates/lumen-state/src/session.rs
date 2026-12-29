//! Session list operations: select, fork, compact, export, rewind.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::tabs::TabKind;
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::model::{
    Msg, NEW_SESSION_TITLE, REWIND_BACKUP_LIMIT, RewindBackup, RoleKind, Session, reply_excerpt,
};
use crate::status::StatusMessage;
use crate::types::{FocusArea, PickerKind};
use crate::util::shorten;
use lumen_core::session::fresh_session_id;

/// Data-directory subfolder for exported transcripts.
const EXPORTS_DIR: &str = "exports";

/// `text` without secrets or home paths, as every export leaves this computer by default.
pub(crate) fn shareable_text(text: &str) -> String {
    lumen_share::redact_text(text, crate::util::home_dir().as_deref()).0
}

impl State {
    pub fn filtered_sessions(&self) -> Vec<usize> {
        let query = self.chats.search.trim().to_lowercase();
        if query.is_empty() {
            return (0..self.chats.sessions.len()).collect();
        }
        // Searching lowercases every message; reuse the answer until the query or transcript changes.
        let fingerprint = lumen_core::session::sessions_shape(&self.chats.sessions);
        if let Some((cached_query, cached_fp, hits)) = self.chats.search_cache.borrow().as_ref()
            && *cached_fp == fingerprint
            && *cached_query == query
        {
            return hits.clone();
        }
        let hits: Vec<usize> = self
            .chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| {
                session.title.to_lowercase().contains(&query)
                    || self.transcript_contains(session, &query)
            })
            .map(|(index, _)| index)
            .collect();
        *self.chats.search_cache.borrow_mut() = Some((query, fingerprint, hits.clone()));
        hits
    }

    pub fn select_session(&mut self, index: usize) {
        if index < self.chats.sessions.len() {
            let from = self.place();
            let entered = self.chats.sessions[index].id.clone();
            self.hydrate_session(&entered);
            self.drop_page();
            let left = self.draft_key();
            self.chats.active = index;
            self.follow_draft(&left);
            self.set_focused_group(PRIMARY_GROUP);
            self.palette.close();
            self.transcript.jump_to_end();
            self.layout.sidebar_scroll = 0;
            self.set_focus(FocusArea::Chat);
            self.layout
                .bench
                .show_in_primary(TabKind::Session(entered.clone()));
            self.frame.context_menu = None;
            self.layout.focused_seam = None;
            self.composer.preedit.clear();
            self.transcript.code_wrap_blocks.clear();
            self.chat_find_session_changed();
            let session_id = self.chats.sessions[index].id.clone();
            self.transcript.selection.current = None;
            self.chats.sessions[index].unread = false;
            for entry in &mut self.attention.inbox {
                if entry.session_id == session_id {
                    entry.read = true;
                }
            }
            self.sync_open_tabs();
            self.note_navigation(from);
            self.save();
        }
    }

    pub fn start_search(&mut self) {
        self.chats.searching = true;
        self.chats.search.clear();
        self.chats.search_preedit.clear();
        self.palette.picker = PickerKind::None;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
    }

    /// Focus the session search without touching a query already typed (a press on the field).
    pub fn focus_search(&mut self) {
        if self.chats.searching {
            self.palette.picker = PickerKind::None;
            self.set_focus(FocusArea::Chat);
            self.set_focused_group(PRIMARY_GROUP);
        } else {
            self.start_search();
        }
    }

    /// Empty the search query and keep the field open for typing.
    pub fn clear_search(&mut self) {
        self.chats.search.clear();
        self.chats.search_preedit.clear();
        self.chats.searching = true;
        self.chats.search_cache.borrow_mut().take();
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
    }

    /// Insert a session at `index`.
    pub(crate) fn insert_session(&mut self, index: usize, session: Session) {
        self.chats.sessions.insert(index, session);
    }

    /// Open an empty chat. A turn running elsewhere keeps running.
    pub fn new_session(&mut self) {
        let serial = self.chats.next_serial();
        let badge = (b'A' + ((serial % 26) as u8)) as char;
        let session = Session {
            id: fresh_session_id(serial),
            parent_id: None,
            title: NEW_SESSION_TITLE.into(),
            badge: badge.to_string(),
            badge_color: (serial % 5) as u8,
            messages: Vec::new(),
            updated: now_secs(),
            unread: false,
        };
        let new_id = session.id.clone();
        let from = self.place();
        self.drop_page();
        let left = self.draft_key();
        self.insert_session(0, session);
        self.chats.active = 0;
        self.follow_draft(&left);
        self.layout
            .bench
            .show_in_primary(TabKind::Session(new_id.clone()));
        self.note_navigation(from);
        self.sync_open_tabs();
        self.chats.searching = false;
        self.chats.search.clear();
        self.chats.search_preedit.clear();
        self.palette.picker = PickerKind::None;
        self.transcript.jump_to_end();
        self.chat_find_session_changed();
        self.status = match self.turn_elsewhere() {
            Some(title) => StatusMessage::info(crate::i18n::tr_args(
                "state.msg.other_chat_still_working",
                &[(
                    "title",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&shorten(title, 42))),
                )],
            )),
            None => StatusMessage::from(NEW_SESSION_TITLE),
        };
        self.save();
    }

    /// A new session at the top of the list that the desktop does not switch to (a phone
    /// started it). Returns its index.
    pub(crate) fn new_background_session(&mut self) -> usize {
        let serial = self.chats.next_serial();
        let badge = (b'A' + ((serial % 26) as u8)) as char;
        let session = Session {
            id: fresh_session_id(serial),
            parent_id: None,
            title: NEW_SESSION_TITLE.into(),
            badge: badge.to_string(),
            badge_color: (serial % 5) as u8,
            messages: Vec::new(),
            updated: now_secs(),
            unread: true,
        };
        if !self.chats.sessions.is_empty() {
            self.chats.active = self.chats.active.saturating_add(1);
        }
        self.insert_session(0, session);
        self.sync_open_tabs();
        0
    }

    pub(super) fn fork_session(&mut self, title: Option<&str>) -> Option<String> {
        self.fork_active(title, None)
    }

    /// Fork the active session keeping messages up to and including assistant message `index`.
    /// False (and no change) when `index` is missing or not an assistant message.
    pub fn fork_session_at(&mut self, index: usize) -> bool {
        let is_assistant = self
            .active_session()
            .and_then(|session| session.messages.get(index))
            .is_some_and(|message| message.role == RoleKind::Assistant);
        is_assistant && self.fork_active(None, Some(index + 1)).is_some()
    }

    fn fork_active(&mut self, title: Option<&str>, keep: Option<usize>) -> Option<String> {
        let mut source = self.active_session()?.clone();
        if let Some(keep) = keep {
            source.messages.truncate(keep);
        }
        // A compaction still running fills its placeholder in this chat only.
        crate::chat_compact::retire_pending(&mut source.messages);
        let serial = self.chats.next_serial();
        let new_title = title
            .map(|t| shorten(t, 64))
            .unwrap_or_else(|| format!("{} (fork)", shorten(&source.title, 48)));
        let fork_id = fresh_session_id(serial);
        let fork = Session {
            id: fork_id.clone(),
            parent_id: Some(source.id.clone()),
            title: new_title.clone(),
            badge: source.badge,
            badge_color: source.badge_color,
            messages: source.messages,
            updated: now_secs(),
            unread: false,
        };
        if self.shake_held().contains(&source.id) {
            self.set_shake_held(&fork_id, true);
        }
        let from = self.place();
        self.drop_page();
        let left = self.draft_key();
        self.insert_session(0, fork);
        self.chats.active = 0;
        self.follow_draft(&left);
        self.layout
            .bench
            .show_in_primary(TabKind::Session(fork_id.clone()));
        self.note_navigation(from);
        self.sync_open_tabs();
        self.transcript.jump_to_end();
        self.chat_find_session_changed();
        self.set_focus(FocusArea::Chat);
        self.status = StatusMessage::success(crate::i18n::tr_with(
            "korean.msg.forked_session",
            &[("new_title", &new_title)],
        ));
        self.save();
        Some(new_title)
    }

    /// Deterministic local compaction (the fallback when no model is available). The model-backed
    /// `/compact` path lives in `slash_compact`.
    pub(super) fn compact_current(&mut self, focus: &str) -> bool {
        self.stop_turn_here();
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let start = crate::chat_context::live_start(&session.messages);
        let total = session.messages.len();
        if total - start <= 6 {
            return false;
        }
        let cut = total - 4;
        let summary = crate::chat_compact::local_summary(&session.messages[start..cut], focus);
        session.messages.insert(cut, Msg::system(summary));
        session.updated = now_secs();
        let id = session.id.clone();
        self.chat.checkpoints.move_rows(&id, cut, true);
        self.transcript.jump_to_end();
        self.status = StatusMessage::success("Compacted context");
        self.chat.context.invalidate();
        self.save();
        true
    }

    pub(super) fn session_tree_text(&self) -> String {
        fn render(
            parent: Option<&str>,
            depth: usize,
            active_index: usize,
            sessions: &[Session],
            seen: &mut HashSet<usize>,
            out: &mut Vec<String>,
        ) {
            for (index, session) in sessions.iter().enumerate() {
                if seen.contains(&index) {
                    continue;
                }
                let is_root = match parent {
                    None => {
                        session.parent_id.is_none()
                            || !sessions.iter().any(|other| {
                                session
                                    .parent_id
                                    .as_deref()
                                    .is_some_and(|pid| pid == other.id)
                            })
                    }
                    Some(pid) => session.parent_id.as_deref() == Some(pid),
                };
                if !is_root {
                    continue;
                }
                seen.insert(index);
                let mark = if index == active_index { "*" } else { " " };
                out.push(format!(
                    "{}{mark} {}  {}  ({} msgs)",
                    "  ".repeat(depth),
                    session.id,
                    shorten(&session.title, 48),
                    session.messages.len()
                ));
                if !session.id.is_empty() {
                    render(
                        Some(session.id.as_str()),
                        depth + 1,
                        active_index,
                        sessions,
                        seen,
                        out,
                    );
                }
            }
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        render(
            None,
            0,
            self.active_index(),
            &self.chats.sessions,
            &mut seen,
            &mut out,
        );
        if out.is_empty() {
            crate::i18n::tr("korean.msg.session_tree_is_empty")
        } else {
            out.join("\n")
        }
    }

    /// Write the active transcript as markdown. Without `target` it goes to `<data dir>/exports/`
    /// (never the workspace, which would pollute `git status`); an explicit path is honoured.
    pub(super) fn export_markdown(&mut self, target: &str) {
        // `/export --raw [path]` keeps secrets and home paths; every other export hides them.
        let target = target.trim();
        match target.strip_prefix("--raw") {
            Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
                self.export_transcript(rest.trim(), false);
            }
            _ => self.export_transcript(target, true),
        }
    }

    /// [`Self::export_markdown`] with redaction chosen by the caller.
    pub(super) fn export_transcript(&mut self, target: &str, redact: bool) {
        let Some(session) = self.active_session() else {
            return;
        };
        let mut out = format!("# {}\n\n", session.title);
        for msg in &session.messages {
            let who = match msg.role {
                RoleKind::User => "User",
                RoleKind::Assistant => "Assistant",
                RoleKind::System => "System",
            };
            out.push_str(&format!("## {who}\n\n{}\n\n", msg.text));
        }
        let (out, title) = if redact {
            (shareable_text(&out), shareable_text(&session.title))
        } else {
            (out, session.title.clone())
        };
        let slug: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "session" } else { slug };
        let target = if target.trim().is_empty() {
            String::new()
        } else {
            match crate::slash::words::one_path(target, "/export [path]") {
                Ok(path) => path,
                Err(message) => {
                    self.push_system(message);
                    return;
                }
            }
        };
        let target = target.as_str();
        let unnamed = target.is_empty();
        let path = if target.is_empty() {
            self.host
                .data_dir
                .join(EXPORTS_DIR)
                .join(format!("{slug}-transcript.md"))
        } else {
            let given = PathBuf::from(target);
            if given.is_absolute() {
                given
            } else {
                self.ws.cwd.join(given)
            }
        };
        // The write (a long transcript, a slow disk) runs off the UI thread; the result is posted
        // in the session that asked for it.
        let shown = path.display().to_string();
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.exporting_to", &[("shown", &shown)]),
            move || {
                path.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| {
                        // The default name comes from the title, which chats can share.
                        let path = if unnamed {
                            free_export_path(&path, &out)?
                        } else {
                            path.clone()
                        };
                        lumen_core::fsutil::write_atomic(&path, &out)?;
                        Ok(path)
                    })
                    .map_err(|err| err.to_string())
            },
            move |s, written| {
                match written {
                    Ok(path) => s.push_system(format!("Exported {}", path.display())),
                    Err(err) => s.push_system(format!("Export failed: {err}")),
                }
                s.status = StatusMessage::ready();
            },
        );
    }

    /// `/clear` and the palette's clear: a running reply is not thrown away unasked.
    pub(super) fn clear_unless_running(&mut self) {
        if self.turn_is_here() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
            return;
        }
        let id = self.active_session_id();
        self.hydrate_session(&id);
        let kept = self
            .active_session()
            .map(|session| session.messages.clone())
            .unwrap_or_default();
        self.clear_current();
        if !kept.is_empty() {
            self.keep_rewound(id, kept, true);
            self.status = StatusMessage::success(crate::i18n::tr("fixup.depth.session.cleared"));
        }
    }

    pub(super) fn clear_current(&mut self) {
        self.stop_turn_here();
        if let Some(session) = self.active_session_mut() {
            session.messages.clear();
        }
        self.transcript_cut(0);
        self.status = StatusMessage::success("Cleared");
        self.palette.picker = PickerKind::None;
        self.save();
    }

    /// Export the active transcript as markdown under `<data dir>/exports/` (composer button
    /// and palette).
    pub fn export_current(&mut self) {
        self.palette.picker = PickerKind::None;
        self.export_markdown("");
    }

    pub(super) fn copy_last(&mut self) {
        if self.copy_chat_selection() {
            return;
        }
        let text = self
            .active_session()
            .and_then(|session| {
                session
                    .messages
                    .iter()
                    .rev()
                    .find(|m| m.role == RoleKind::Assistant && !m.text.trim().is_empty())
            })
            .map(|m| m.text.clone());
        if let Some(text) = text {
            if self.clipboard_set(&text) {
                self.status =
                    StatusMessage::success(crate::i18n::tr("korean.msg.copied_last_answer"));
            } else {
                self.status = StatusMessage::error(crate::status::copy_failed());
            }
        } else {
            self.status = StatusMessage::info(crate::i18n::tr("korean.msg.nothing_to_copy"));
        }
    }

    /// Whether the code block `key` wraps long lines in the active session.
    pub fn code_wrap(&self, key: &str) -> bool {
        let active = self.active_session().map(|s| s.id.as_str()).unwrap_or("");
        self.transcript.code_wrap_session == active
            && self.transcript.code_wrap_blocks.contains(key)
    }

    /// Changes whenever a toggle or a session switch changes which blocks wrap (cache key for
    /// layouts that measure fenced blocks).
    pub fn code_wrap_signature(&self) -> usize {
        let active = self.active_session().map(|s| s.id.as_str()).unwrap_or("");
        if self.transcript.code_wrap_session == active {
            self.transcript.code_wrap_blocks.len() + 1
        } else {
            0
        }
    }

    /// Flip line wrapping for the code block `key`; the set resets when the session changes.
    pub fn toggle_code_wrap(&mut self, key: &str) {
        let active = self
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        if self.transcript.code_wrap_session != active {
            self.transcript.code_wrap_blocks.clear();
            self.transcript.code_wrap_session = active;
        }
        if !self.transcript.code_wrap_blocks.remove(key) {
            self.transcript.code_wrap_blocks.insert(key.to_owned());
        }
    }

    /// Quote message `index` of the active session into the composer, ready for the user's answer.
    /// Returns false for a missing or empty message.
    pub fn reply_to_message(&mut self, index: usize) -> bool {
        let Some(message) = self.active_session().and_then(|s| s.messages.get(index)) else {
            return false;
        };
        let excerpt = reply_excerpt(&message.text);
        if excerpt.is_empty() {
            return false;
        }
        let head = if message.role == RoleKind::User {
            "> Replying to my earlier message:".to_owned()
        } else {
            format!(
                "> Replying to the earlier message from {}:",
                self.model_label()
            )
        };
        let quoted: Vec<String> = excerpt
            .lines()
            .map(|line| {
                if line.trim().is_empty() {
                    ">".to_owned()
                } else {
                    format!("> {line}")
                }
            })
            .collect();
        let mut text = format!("{head}\n{}\n\n", quoted.join("\n"));
        text.push_str(&self.composer.draft);
        self.composer.cursor = text.len() - self.composer.draft.len();
        self.composer.draft = text;
        self.set_focus(FocusArea::Chat);
        self.status = StatusMessage::info(crate::i18n::tr("korean.msg.replying_to_message"));
        true
    }

    /// Quote the selected chat text into the composer as a block quote. False without a selection.
    pub fn quote_chat_selection(&mut self) -> bool {
        let Some(selected) = self.chat_selection_text() else {
            return false;
        };
        let quoted: Vec<String> = selected
            .trim()
            .lines()
            .map(|line| {
                if line.trim().is_empty() {
                    ">".to_owned()
                } else {
                    format!("> {line}")
                }
            })
            .collect();
        if quoted.is_empty() {
            return false;
        }
        // Words from a file preview say which file, and need the composer on screen.
        let from = self.preview_selection_path().map(str::to_owned);
        let mut text = format!("{}\n\n", quoted.join("\n"));
        if let Some(path) = &from {
            text.insert_str(0, &format!("`{path}`\n"));
            self.show_chat_for_composer();
        }
        text.push_str(&self.composer.draft);
        self.composer.cursor = text.len() - self.composer.draft.len();
        self.composer.draft = text;
        self.composer.draft_dirty = true;
        self.clear_chat_selection();
        self.set_focus(FocusArea::Chat);
        true
    }

    /// Rewind the active session to just before user message `index`: later messages move to the
    /// rewind backup and the message text returns to the composer. False if `index` is not a user message.
    pub fn rewind_to_message(&mut self, index: usize) -> bool {
        self.stop_turn_here();
        self.checkpoint_commit_stopping();
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let Some(target) = session.messages.get(index) else {
            return false;
        };
        if target.role != RoleKind::User {
            return false;
        }
        let text = target.text.clone();
        let removed = session.messages.split_off(index);
        session.updated = now_secs();
        let session_id = session.id.clone();
        let active_id = session_id.clone();
        self.keep_rewound(session_id, removed, false);
        self.transcript_cut(index);
        self.composer.draft = text;
        self.composer.caret_to_end();
        self.palette.picker = PickerKind::None;
        let file_restore = self
            .chat
            .checkpoints
            .request_message_rewind(&active_id, index);
        match file_restore {
            Ok(count) => {
                let text = crate::i18n::tr_with(
                    "korean.msg.rewound_confirm_restoring_file_s_with_re",
                    &[("count", &count)],
                );
                self.status = StatusMessage::info(self.with_restore_warning(text));
            }
            Err(_) => {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "korean.msg.rewound_rewind_restore_brings_it_back",
                ));
            }
        }
        self.save();
        true
    }

    /// Rewind `back` user turns from the end (1 = the last user message).
    pub(super) fn rewind_turns(&mut self, back: usize) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        let target = session
            .messages
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, m)| m.role == RoleKind::User)
            .nth(back.saturating_sub(1))
            .map(|(index, _)| index);
        match target {
            Some(index) => self.rewind_to_message(index),
            None => {
                self.status = StatusMessage::info(crate::i18n::tr("korean.msg.nothing_to_rewind"));
                false
            }
        }
    }

    /// Keep messages cut from `session_id` so `/rewind restore` can put them back. `cleared`
    /// marks a whole transcript, which returns in front of anything written since.
    fn keep_rewound(&mut self, session_id: String, messages: Vec<Msg>, cleared: bool) {
        self.chats.rewind_backups.push(RewindBackup {
            session_id,
            messages,
            cleared,
        });
        if self.chats.rewind_backups.len() > REWIND_BACKUP_LIMIT {
            self.chats.rewind_backups.remove(0);
        }
    }

    /// Put back the transcript removed by the latest rewind or clear of the active session.
    pub(super) fn restore_rewind(&mut self) -> bool {
        let active = self
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let Some(position) = self
            .chats
            .rewind_backups
            .iter()
            .rposition(|backup| backup.session_id == active)
        else {
            self.status = StatusMessage::info("Nothing to restore");
            return false;
        };
        let backup = self.chats.rewind_backups.remove(position);
        // Only the rewound message the composer was handed back is dropped; typed text stays.
        let handed_back = !backup.cleared
            && backup
                .messages
                .first()
                .is_some_and(|message| message.text == self.composer.draft);
        if let Some(session) = self.active_session_mut() {
            if backup.cleared {
                session.messages.splice(0..0, backup.messages);
            } else {
                session.messages.extend(backup.messages);
            }
            session.updated = now_secs();
        }
        if handed_back {
            self.composer.draft.clear();
            self.composer.cursor = 0;
        }
        // Rows moved (a cleared chat comes back above) or came back.
        self.transcript_cut(0);
        self.status = StatusMessage::info(crate::i18n::tr("korean.msg.rewind_restored"));
        self.save();
        true
    }

    pub(super) fn delete_current(&mut self) {
        let index = self.active_index();
        if self.turn_is_here() {
            self.open_confirm_delete_session(index);
            return;
        }
        self.delete_current_now(false);
    }

    pub(crate) fn delete_current_now(&mut self, batch: bool) {
        self.stop_turn_here();
        let index = self.active_index();
        if self.chats.sessions.len() <= 1 {
            if let Some(kept) = self.active_session().cloned()
                && (!kept.messages.is_empty()
                    || self
                        .chat
                        .turn
                        .queue
                        .iter()
                        .any(|pending| pending.session.as_ref() == Some(&kept.id)))
            {
                self.keep_deleted(index, kept, batch);
            }
            self.clear_current();
            return;
        }
        if index < self.chats.sessions.len() {
            let left = self.draft_key();
            let removed = self.chats.sessions.remove(index);
            self.layout
                .bench
                .close(&TabKind::Session(removed.id.clone()));
            self.chats.active = index.min(self.chats.sessions.len().saturating_sub(1));
            self.follow_draft(&left);
            // A delete from a page (History) must not pull the user off it.
            if self.page().is_none() {
                self.select_center_chat();
            } else {
                self.sync_open_tabs();
            }
            self.keep_deleted(index, removed, batch);
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.session_deleted"));
            self.palette.picker = PickerKind::None;
            self.save();
        }
    }
}

/// `path`, or its next `-2`, `-3`, … sibling that no other export holds. The returned file is
/// reserved; a sibling already holding `text` is used again.
fn free_export_path(path: &std::path::Path, text: &str) -> std::io::Result<PathBuf> {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut candidate = path.to_path_buf();
    let mut number = 1u32;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(err),
            Err(_) if fs::read(&candidate).is_ok_and(|held| held == text.as_bytes()) => {
                return Ok(candidate);
            }
            Err(_) => {
                number = number.saturating_add(1);
                candidate = path.with_file_name(format!("{stem}-{number}.md"));
            }
        }
    }
}
