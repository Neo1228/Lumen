//! Back/forward history over the sessions the user selected (like a browser's page history).

use crate::State;

/// Oldest entries are dropped beyond this many.
pub(crate) const MAX_HISTORY: usize = 50;

/// Session ids, not indices: deleting or re-sorting sessions must not repoint an entry.
#[derive(Default)]
pub(crate) struct SessionNav {
    pub(crate) back: Vec<String>,
    forward: Vec<String>,
    /// Set while `go_back_session` / `go_forward_session` select, so they are not recorded as visits.
    replaying: bool,
}

impl SessionNav {
    /// Record a visit: `from` was left for another session.
    fn visit(&mut self, from: String) {
        if self.replaying {
            return;
        }
        if self.back.last() != Some(&from) {
            self.back.push(from);
            if self.back.len() > MAX_HISTORY {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }
}

impl State {
    /// Called by `select_session` with the id of the session being left.
    pub(crate) fn note_session_left(&mut self, left: Option<String>, entered: &str) {
        if let Some(left) = left
            && left != entered
        {
            self.session_nav.visit(left);
        }
    }

    pub fn can_go_back_session(&self) -> bool {
        self.session_nav
            .back
            .iter()
            .any(|id| self.session_index(id).is_some())
    }

    pub fn can_go_forward_session(&self) -> bool {
        self.session_nav
            .forward
            .iter()
            .any(|id| self.session_index(id).is_some())
    }

    pub fn go_back_session(&mut self) {
        self.replay_session(true);
    }

    pub fn go_forward_session(&mut self) {
        self.replay_session(false);
    }

    fn session_index(&self, id: &str) -> Option<usize> {
        self.sessions.iter().position(|session| session.id == id)
    }

    /// Move to the nearest history entry that still exists; the session left goes on the other stack.
    fn replay_session(&mut self, backwards: bool) {
        let current = self.active_session().map(|session| session.id.clone());
        loop {
            let stack = if backwards {
                &mut self.session_nav.back
            } else {
                &mut self.session_nav.forward
            };
            let Some(id) = stack.pop() else {
                return;
            };
            let Some(index) = self.session_index(&id) else {
                continue;
            };
            if let Some(current) = current {
                let other = if backwards {
                    &mut self.session_nav.forward
                } else {
                    &mut self.session_nav.back
                };
                other.push(current);
            }
            self.session_nav.replaying = true;
            self.select_session(index);
            self.session_nav.replaying = false;
            return;
        }
    }
}
