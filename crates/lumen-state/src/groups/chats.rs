//! The session list, the open one, usage totals, undo buffers and the sidebar search.

use std::cell::RefCell;
use std::collections::HashSet;

use crate::model::RewindBackup;
use crate::model::Session;
use crate::session_nav;
use crate::session_undo;

/// The session list, the open one, usage totals, undo buffers and the sidebar search.
pub(crate) struct ChatList {
    pub(crate) sessions: Vec<Session>,
    pub(crate) active: usize,
    pub(crate) search_preedit: String,
    pub(crate) search: String,
    pub(crate) searching: bool,
    /// Transcripts removed by `/rewind`, newest last, so a rewind can be restored.
    pub(crate) rewind_backups: Vec<RewindBackup>,
    pub(crate) search_cache: RefCell<Option<(String, u64, Vec<usize>)>>,
    pub(crate) session_nav: session_nav::SessionNav,
    /// Sessions removed by the latest delete, kept until [`session_undo::UNDO_WINDOW`] ends.
    pub(crate) deleted_sessions: Option<session_undo::DeletedSessions>,
    pub(crate) total_tokens: u64,
    pub(crate) total_cost: f64,
    counter: u64,
}

impl ChatList {
    pub(crate) fn new() -> Self {
        Self {
            sessions: Vec::new(),
            active: 0,
            search_preedit: String::new(),
            search: String::new(),
            searching: false,
            rewind_backups: Vec::new(),
            search_cache: RefCell::new(None),
            session_nav: Default::default(),
            deleted_sessions: None,
            total_tokens: 0,
            total_cost: 0.0,
            counter: 0,
        }
    }

    /// The open session's index, clamped to the list.
    pub(crate) fn active_index(&self) -> usize {
        self.active.min(self.sessions.len().saturating_sub(1))
    }

    pub(crate) fn active_session(&self) -> Option<&Session> {
        self.sessions.get(self.active_index())
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut Session> {
        let index = self.active_index();
        self.sessions.get_mut(index)
    }

    pub(crate) fn session_position(&self, id: &str) -> Option<usize> {
        self.sessions.iter().position(|session| session.id == id)
    }

    pub(crate) fn chat_title(&self, id: &str) -> Option<&str> {
        self.sessions
            .iter()
            .find(|session| session.id == id)
            .map(|session| session.title.as_str())
    }

    /// The serial of the newest session id handed out.
    pub(crate) fn serial(&self) -> u64 {
        self.counter
    }

    /// The serial for a new session id; it never goes back, so an id is not reused.
    pub(crate) fn next_serial(&mut self) -> u64 {
        self.counter = self.counter.saturating_add(1);
        self.counter
    }

    /// Continue from a stored serial, never below the number of sessions.
    pub(crate) fn load_serial(&mut self, stored: u64) {
        self.counter = stored.max(self.sessions.len() as u64);
    }

    /// Keep up with a serial another process stored.
    pub(crate) fn raise_serial(&mut self, stored: u64) {
        self.counter = self.counter.max(stored);
    }

    /// Restart the serial after the whole list was replaced.
    pub(crate) fn reset_serial(&mut self) {
        self.counter = self.sessions.len() as u64;
    }

    #[cfg(test)]
    pub(crate) fn set_serial(&mut self, serial: u64) {
        self.counter = serial;
    }

    /// Count the tokens and cost of one model call.
    pub(crate) fn add_usage(&mut self, tokens: u64, cost_usd: f64) {
        self.total_tokens = self.total_tokens.saturating_add(tokens);
        self.total_cost += cost_usd;
    }

    /// Give every session a unique id, replacing only missing and repeated ones.
    pub(crate) fn ensure_ids(&mut self) {
        let mut counter = self.counter;
        let mut kept: HashSet<String> = HashSet::new();
        let mut reserved: HashSet<String> = self
            .sessions
            .iter()
            .filter(|session| !session.id.is_empty())
            .map(|session| session.id.clone())
            .collect();
        for session in &mut self.sessions {
            if !session.id.is_empty() && kept.insert(session.id.clone()) {
                continue;
            }
            loop {
                counter = counter.saturating_add(1);
                let candidate = format!("s{counter}-{}", session.updated);
                if reserved.insert(candidate.clone()) {
                    if !session.id.is_empty() {
                        kept.insert(candidate.clone());
                    }
                    session.id = candidate;
                    break;
                }
            }
        }
        self.counter = counter.max(self.counter);
    }

    /// Number the sessions that have no id yet, continuing the store's counter.
    pub(crate) fn assign_missing_ids(&mut self) {
        for session in &mut self.sessions {
            if session.id.is_empty() {
                self.counter = self.counter.saturating_add(1);
                session.id = format!("s{}-{}", self.counter, session.updated);
            }
        }
    }
}
