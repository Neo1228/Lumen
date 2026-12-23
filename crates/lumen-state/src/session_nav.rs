//! The one back/forward history, over every place the window showed: chat sessions and the
//! destinations that cover them (like a browser's page history).

use crate::{PageKind, State};

/// Oldest entries are dropped beyond this many.
pub(crate) const MAX_HISTORY: usize = 50;

/// Somewhere the user was. Sessions are ids, not indices: deleting or re-sorting sessions must
/// not repoint an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Chat(String),
    Page(PageKind),
}

#[derive(Default)]
pub(crate) struct SessionNav {
    pub(crate) back: Vec<Place>,
    forward: Vec<Place>,
    /// Set while `go_back` / `go_forward` navigate, so that is not recorded as a visit.
    replaying: bool,
}

impl SessionNav {
    /// Record a visit: `from` was left for another place.
    fn visit(&mut self, from: Place) {
        if self.replaying || matches!(&from, Place::Chat(id) if id.is_empty()) {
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
    /// The place on screen now.
    pub(crate) fn place(&self) -> Place {
        self.page().map_or_else(
            || {
                Place::Chat(
                    self.active_session()
                        .map(|session| session.id.clone())
                        .unwrap_or_default(),
                )
            },
            Place::Page,
        )
    }

    /// Record that `from` was left, unless navigation ended where it began.
    pub(crate) fn note_navigation(&mut self, from: Place) {
        if from != self.place() {
            self.session_nav.visit(from);
        }
    }

    /// A page was closed (not left for somewhere new). Closing back onto the place it was opened
    /// from steps back in history, so Back does not reopen what was just closed; Forward does.
    pub(crate) fn note_page_closed(&mut self, kind: PageKind) {
        let here = self.place();
        let nav = &mut self.session_nav;
        if !nav.replaying && nav.back.last() == Some(&here) {
            nav.back.pop();
            nav.forward.push(Place::Page(kind));
        } else {
            self.note_navigation(Place::Page(kind));
        }
    }

    /// Called when a tab switch changes the chat session.
    pub(crate) fn note_session_left(&mut self, left: Option<String>, entered: &str) {
        if let Some(left) = left
            && left != entered
        {
            self.session_nav.visit(Place::Chat(left));
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.session_nav
            .back
            .iter()
            .any(|place| self.place_exists(place))
    }

    pub fn can_go_forward(&self) -> bool {
        self.session_nav
            .forward
            .iter()
            .any(|place| self.place_exists(place))
    }

    pub fn go_back(&mut self) {
        self.replay(true);
    }

    pub fn go_forward(&mut self) {
        self.replay(false);
    }

    fn session_index(&self, id: &str) -> Option<usize> {
        self.sessions.iter().position(|session| session.id == id)
    }

    fn place_exists(&self, place: &Place) -> bool {
        match place {
            Place::Chat(id) => self.session_index(id).is_some(),
            Place::Page(_) => true,
        }
    }

    /// Move to the nearest history entry that still exists; the place left goes on the other stack.
    fn replay(&mut self, backwards: bool) {
        let current = self.place();
        loop {
            let stack = if backwards {
                &mut self.session_nav.back
            } else {
                &mut self.session_nav.forward
            };
            let Some(target) = stack.pop() else {
                return;
            };
            if target == current || !self.place_exists(&target) {
                continue;
            }
            let other = if backwards {
                &mut self.session_nav.forward
            } else {
                &mut self.session_nav.back
            };
            other.push(current);
            self.session_nav.replaying = true;
            match target {
                Place::Chat(id) => {
                    // Back onto the chat a page covers: close the page, so the Terminal, Editor
                    // or Diff tab it covered comes back instead of the conversation.
                    if self.page().is_some()
                        && self
                            .active_session()
                            .is_some_and(|session| session.id == id)
                    {
                        self.close_page();
                    } else if let Some(index) = self.session_index(&id) {
                        self.select_session(index);
                    }
                }
                Place::Page(kind) => self.open_page(kind),
            }
            self.session_nav.replaying = false;
            return;
        }
    }
}
