use super::*;

/// One transcript find hit: `len` characters at `start` in message `msg`'s plain text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatFindMatch {
    pub msg: usize,
    pub start: usize,
    pub len: usize,
}

/// What the chat find bar paints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatFindBarView {
    pub query: String,
    /// Query with the IME preedit spliced in at the caret.
    pub display: crate::FieldDisplay,
    /// Caret position in chars of `query`.
    pub caret: usize,
    pub focused: bool,
    /// `""` (empty query), `"No results"`, or `"<active>/<count>"`.
    pub summary: String,
    pub match_count: usize,
    pub active_index: Option<usize>,
    /// The match cap cut the scan short, so the count is incomplete.
    pub incomplete: bool,
}

pub(crate) struct ChatFind {
    pub(crate) open: bool,
    pub(super) focused: bool,
    pub(super) field: TextField,
    pub(super) matches: Vec<ChatFindMatch>,
    pub(super) current: Option<usize>,
    /// The last scan stopped at the match cap before reaching the end of the session.
    pub(super) incomplete: bool,
    /// Session the matches were computed for.
    pub(super) session_id: String,
    /// Cached plain texts of the active session: (message text hash, plain text).
    pub(super) plain: Vec<(u64, String)>,
}

impl Default for ChatFind {
    fn default() -> Self {
        Self {
            open: false,
            focused: false,
            field: TextField::new(Lines::Single).with_limit(MAX_QUERY_CHARS),
            matches: Vec::new(),
            current: None,
            incomplete: false,
            session_id: String::new(),
            plain: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChatReveal {
    pub(super) session_id: String,
    pub(super) msg: usize,
    /// Char offset of the match in the message's plain text.
    pub(super) offset: usize,
}

/// Per-state chat extras (see module docs).
pub(crate) struct ChatExtras {
    pub(crate) find: ChatFind,
    /// Last copy button that showed feedback and when.
    pub(super) copied: Option<(String, Instant)>,
    /// A message the view should bring into view (find match or keyboard navigation).
    pub(super) reveal: RefCell<Option<ChatReveal>>,
    /// Active session and its message count when the transcript was last at the bottom.
    pub(super) seen: RefCell<(String, usize)>,
    /// Message index keyboard navigation last jumped to.
    pub(super) nav_index: Option<usize>,
    /// The standing objective (`/goal`) that rides on every request's system prompt.
    pub(crate) goal: Option<String>,
    /// Progress of that goal: status, working time, checks.
    pub(crate) goal_progress: crate::goal_check::GoalProgress,
    /// The provider the model popover is narrowed to (its agent rail).
    pub(crate) provider_filter: Option<String>,
    /// Opens an `http(s)` URL; swapped in tests so no browser starts.
    pub(crate) link_opener: fn(&str) -> bool,
    /// Clock a scene pinned (Unix seconds, UTC) so message times render the same every run.
    pub(crate) clock_pin: Option<i64>,
    /// The command sandbox a scene shows, whatever this machine has.
    pub(crate) sandbox_pin: Option<(
        lumen_common::sandbox::Options,
        lumen_common::sandbox::Support,
    )>,
    /// Line diffs of rollup files, built once (`turn id`, `path`).
    pub(crate) rollup_diffs: RefCell<RollupDiffs>,
}

pub(crate) type RollupDiffs =
    std::collections::HashMap<(u64, String), Option<std::sync::Arc<lumen_provider::PreviewFile>>>;

impl Default for ChatExtras {
    fn default() -> Self {
        Self {
            find: ChatFind::default(),
            copied: None,
            reveal: RefCell::new(None),
            seen: RefCell::new((String::new(), 0)),
            nav_index: None,
            goal: None,
            goal_progress: crate::goal_check::GoalProgress::default(),
            provider_filter: None,
            link_opener: crate::os::open_in_browser,
            clock_pin: None,
            sandbox_pin: None,
            rollup_diffs: RefCell::new(RollupDiffs::new()),
        }
    }
}

/// Non-overlapping case-insensitive matches of `query` in `text`, as `(char start, char len)`.
pub(super) fn find_in_text(text: &str, query: &[char]) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    // Flattened lowercase view: (original char index, lowercase char).
    let mut flat: Vec<(usize, char)> = Vec::new();
    let mut lowered = Vec::new();
    for (index, ch) in text.chars().enumerate() {
        lowered.clear();
        fold_into(ch, &mut lowered);
        for &lower in &lowered {
            flat.push((index, lower));
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + query.len() <= flat.len() {
        if flat[i..i + query.len()]
            .iter()
            .zip(query)
            .all(|((_, lower), q)| lower == q)
        {
            let start = flat[i].0;
            let end = flat[i + query.len() - 1].0 + 1;
            out.push((start, end - start));
            i += query.len();
        } else {
            i += 1;
        }
    }
    out
}

impl State {
    /// True while the find bar has the keyboard.
    #[must_use]
    pub fn chat_find_is_open(&self) -> bool {
        self.transcript.chat_extras.find.open
    }

    pub(super) fn chat_find_session_id(&self) -> String {
        self.active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default()
    }

    /// Cmd+F on the chat tab: show the bar and focus the query (selecting what is in it).
    pub fn open_chat_find(&mut self) {
        if self.center_tab() != CenterTab::Chat {
            return;
        }
        let find = &mut self.transcript.chat_extras.find;
        find.open = true;
        find.focused = true;
        find.field.set_preedit("");
        find.field.select_all();
        self.refresh_chat_find(true);
    }

    /// Close the find bar and forget its hits (the query stays for the next open).
    pub fn close_chat_find(&mut self) {
        let was_open = self.transcript.chat_extras.find.open;
        let find = &mut self.transcript.chat_extras.find;
        find.open = false;
        find.focused = false;
        find.field.set_preedit("");
        find.matches.clear();
        find.current = None;
        *self.transcript.chat_extras.reveal.borrow_mut() = None;
        if was_open {
            self.status = StatusMessage::info(lumen_i18n::tr("shell.panes.chat"));
        }
    }

    /// Close the find bar without a status line (focus moved to the composer).
    pub fn dismiss_chat_find(&mut self) {
        let find = &mut self.transcript.chat_extras.find;
        if find.open {
            find.open = false;
            find.focused = false;
            find.field.set_preedit("");
            find.matches.clear();
            find.current = None;
            *self.transcript.chat_extras.reveal.borrow_mut() = None;
        }
    }

    /// Click on the find field: put the keyboard back in the bar.
    pub fn chat_find_focus(&mut self) {
        if self.transcript.chat_extras.find.open {
            self.transcript.chat_extras.find.focused = true;
        }
    }

    /// Query while the bar is open.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn chat_find_query(&self) -> Option<&str> {
        self.transcript
            .chat_extras
            .find
            .open
            .then(|| self.transcript.chat_extras.find.field.text())
    }

    /// What the chat find bar paints.
    #[must_use]
    pub fn chat_find_bar(&self) -> Option<ChatFindBarView> {
        let find = &self.transcript.chat_extras.find;
        if !find.open {
            return None;
        }
        let query = find.field.text();
        let summary = if query.is_empty() {
            String::new()
        } else if find.matches.is_empty() {
            lumen_i18n::tr("korean.msg.no_results")
        } else {
            let active = find.current.map_or(0, |index| index + 1);
            let suffix = if find.incomplete { "+" } else { "" };
            format!("{active}/{}{suffix}", find.matches.len())
        };
        Some(ChatFindBarView {
            query: query.to_owned(),
            display: crate::field_display(&find.field, true),
            caret: query[..find.field.caret().min(query.len())].chars().count(),
            focused: find.focused,
            summary,
            match_count: find.matches.len(),
            active_index: find.current,
            incomplete: find.incomplete,
        })
    }

    /// Matches of the active query in message `msg`, with `true` for the active match.
    pub fn chat_find_spans(&self, msg: usize) -> Vec<(usize, usize, bool)> {
        let find = &self.transcript.chat_extras.find;
        if !find.open || find.matches.is_empty() {
            return Vec::new();
        }
        let start = find.matches.partition_point(|hit| hit.msg < msg);
        let end = find.matches.partition_point(|hit| hit.msg <= msg);
        find.matches
            .get(start..end)
            .map(|slice| {
                slice
                    .iter()
                    .enumerate()
                    .map(|(offset, hit)| (hit.start, hit.len, find.current == Some(start + offset)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `(message index, char offset)` of the active find match while the bar is open.
    #[must_use]
    pub fn chat_find_active(&self) -> Option<(usize, usize)> {
        let find = &self.transcript.chat_extras.find;
        if !find.open || find.session_id != self.chat_find_session_id() {
            return None;
        }
        find.matches
            .get(find.current?)
            .map(|hit| (hit.msg, hit.start))
    }

    /// Rows from `from` on of the chat on screen are gone (rewind, retry, clear): a selection
    /// into them and their find hits go with them, and the view returns to the newest.
    pub(crate) fn transcript_cut(&mut self, from: usize) {
        if self.selection_reaches(from) {
            self.clear_chat_selection();
        }
        self.refresh_chat_find(false);
        self.jump_latest();
    }

    /// Recompute the hits for the active session. `jump` selects and reveals the first hit.
    pub(crate) fn refresh_chat_find(&mut self, jump: bool) {
        if !self.transcript.chat_extras.find.open {
            return;
        }
        let query: Vec<char> = self
            .transcript
            .chat_extras
            .find
            .field
            .text()
            .chars()
            .collect();
        let mut lowered: Vec<char> = Vec::with_capacity(query.len());
        for ch in &query {
            fold_into(*ch, &mut lowered);
        }
        let session_id = self.chat_find_session_id();
        let mut matches = Vec::new();
        let mut incomplete = false;
        let previous = if self.transcript.chat_extras.find.session_id == session_id {
            std::mem::take(&mut self.transcript.chat_extras.find.plain)
        } else {
            Vec::new()
        };
        let mut plain: Vec<(u64, String)> = Vec::new();
        if !lowered.is_empty() {
            let count = self
                .active_session()
                .map_or(0, |session| session.messages.len());
            for index in 0..count {
                let Some(msg) = self
                    .active_session()
                    .and_then(|session| session.messages.get(index))
                else {
                    continue;
                };
                let hash = text_hash(&msg.text);
                let cached = previous
                    .get(index)
                    .filter(|(seen, _)| *seen == hash)
                    .map(|(_, text)| text.clone());
                let text = cached.unwrap_or_else(|| match msg.role {
                    RoleKind::Assistant => {
                        lumen_core::markdown::plain_message(&self.markdown_blocks(&msg.text)).0
                    }
                    RoleKind::User => lumen_core::session::prompt_plain(&msg.text),
                    RoleKind::System => msg.text.clone(),
                });
                plain.push((hash, text.clone()));
                for (start, len) in find_in_text(&text, &lowered) {
                    matches.push(ChatFindMatch {
                        msg: index,
                        start,
                        len,
                    });
                    if matches.len() >= MAX_FIND_MATCHES {
                        incomplete = true;
                        break;
                    }
                }
                if matches.len() >= MAX_FIND_MATCHES {
                    incomplete = true;
                    break;
                }
            }
        }
        let find = &mut self.transcript.chat_extras.find;
        find.session_id = session_id;
        find.plain = plain;
        find.matches = matches;
        find.incomplete = incomplete;
        find.current = if jump {
            None
        } else {
            find.current.filter(|&index| index < find.matches.len())
        };
        if jump && !find.matches.is_empty() {
            find.current = Some(0);
            let hit = find.matches[0];
            self.request_chat_reveal(hit.msg, hit.start);
        }
    }

    /// Step to the next (`forward`) or previous hit, wrapping, and reveal it.
    pub fn chat_find_step(&mut self, forward: bool) {
        if !self.transcript.chat_extras.find.open {
            return;
        }
        if self.transcript.chat_extras.find.session_id != self.chat_find_session_id() {
            self.refresh_chat_find(true);
            return;
        }
        let count = self.transcript.chat_extras.find.matches.len();
        if count == 0 {
            return;
        }
        let next = match (self.transcript.chat_extras.find.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.select_chat_find_match(next);
    }

    /// Make hit `index` the active one and bring it into view.
    pub fn select_chat_find_match(&mut self, index: usize) {
        let Some(hit) = self.transcript.chat_extras.find.matches.get(index).copied() else {
            return;
        };
        self.transcript.chat_extras.find.current = Some(index);
        self.request_chat_reveal(hit.msg, hit.start);
    }

    /// Keys while the find bar is open; `true` when consumed.
    pub(crate) fn chat_find_key(&mut self, key: &KeyInput) -> bool {
        if !self.transcript.chat_extras.find.open {
            return false;
        }
        let focused = self.transcript.chat_extras.find.focused;
        let composing = !self.transcript.chat_extras.find.field.preedit().is_empty();
        match key {
            KeyInput::Escape => {
                if focused && composing {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    return true;
                }
                self.close_chat_find();
                return true;
            }
            KeyInput::Preedit(text) if focused => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                self.transcript
                    .chat_extras
                    .find
                    .field
                    .set_preedit(&single_line);
                return true;
            }
            KeyInput::Enter | KeyInput::Down if focused && composing => return true,
            KeyInput::Newline | KeyInput::Up if focused && composing => return true,
            KeyInput::Enter | KeyInput::Down => {
                self.chat_find_step(true);
                return true;
            }
            KeyInput::Newline | KeyInput::Up => {
                self.chat_find_step(false);
                return true;
            }
            KeyInput::Left => {
                if focused {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    self.transcript.chat_extras.find.field.move_left(false);
                }
                return true;
            }
            KeyInput::Right => {
                if focused {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    self.transcript.chat_extras.find.field.move_right(false);
                }
                return true;
            }
            KeyInput::Home => {
                if focused {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    self.transcript
                        .chat_extras
                        .find
                        .field
                        .move_line_start(false);
                }
                return true;
            }
            KeyInput::End => {
                if focused {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    self.transcript.chat_extras.find.field.move_line_end(false);
                }
                return true;
            }
            KeyInput::SelectAll => {
                if focused {
                    self.transcript.chat_extras.find.field.set_preedit("");
                    self.transcript.chat_extras.find.field.select_all();
                }
                return true;
            }
            KeyInput::Backspace if focused => {
                if composing {
                    self.transcript.chat_extras.find.field.set_preedit("");
                } else {
                    self.transcript.chat_extras.find.field.backspace();
                }
            }
            KeyInput::Delete if focused => {
                if composing {
                    self.transcript.chat_extras.find.field.set_preedit("");
                } else {
                    self.transcript.chat_extras.find.field.delete_forward();
                }
            }
            KeyInput::Text(text) if focused => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                self.transcript.chat_extras.find.field.insert(&single_line);
            }
            // Other keys (chords, shortcuts) keep their own meaning.
            _ => return true,
        }
        self.refresh_chat_find(true);
        true
    }

    /// Refresh the hits after a session switch.
    pub(crate) fn chat_find_session_changed(&mut self) {
        *self.transcript.chat_extras.reveal.borrow_mut() = None;
        self.transcript.chat_extras.nav_index = None;
        if self.transcript.chat_extras.find.open {
            self.refresh_chat_find(true);
        }
    }

    pub(crate) fn request_chat_reveal(&mut self, msg: usize, offset: usize) {
        let session_id = self.chat_find_session_id();
        *self.transcript.chat_extras.reveal.borrow_mut() = Some(ChatReveal {
            session_id,
            msg,
            offset,
        });
    }

    /// The view consumes a pending reveal for `session_id`: `(message index, char offset)`.
    pub fn take_chat_reveal(&self, session_id: &str) -> Option<(usize, usize)> {
        let mut slot = self.transcript.chat_extras.reveal.borrow_mut();
        match slot.as_ref() {
            Some(reveal) if reveal.session_id == session_id => {
                let out = (reveal.msg, reveal.offset);
                *slot = None;
                Some(out)
            }
            _ => None,
        }
    }
}
