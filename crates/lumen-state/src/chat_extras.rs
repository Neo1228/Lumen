//! Chat-side extras: transcript find (Cmd+F), copy feedback, message reveal/navigation, unread
//! count while scrolled up, chat link opening, queued-prompt helpers and composer mention spans.
//!
//! The find bar mirrors the terminal's (`terminal/search.rs`): a shared single-line `TextField`,
//! matches recomputed on every edit, Enter/Shift+Enter stepping, Escape closing. Matches are
//! character ranges in each message's plain text (`State::message_plain_text`), which is the same
//! coordinate space transcript selection and the view's highlight spans use.

use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;

use crate::State;
use crate::model::RoleKind;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea};

/// Longest find query the field accepts.
const MAX_QUERY_CHARS: usize = 200;
/// How long a copy button keeps its "Copied" check.
pub const COPY_FEEDBACK_TTL: Duration = Duration::from_millis(1500);
/// Most matches one query collects; the count says `N+` past this.
const MAX_FIND_MATCHES: usize = 2000;
/// Longest first line of a queued prompt shown in the composer chip.
const QUEUED_PREVIEW_CHARS: usize = 60;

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
    focused: bool,
    field: TextField,
    matches: Vec<ChatFindMatch>,
    current: Option<usize>,
    /// The last scan stopped at the match cap before reaching the end of the session.
    incomplete: bool,
    /// Session the matches were computed for.
    session_id: String,
    /// Cached plain texts of the active session: (message text hash, plain text).
    plain: Vec<(u64, String)>,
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
struct ChatReveal {
    session_id: String,
    msg: usize,
    /// Char offset of the match in the message's plain text.
    offset: usize,
}

/// Per-state chat extras (see module docs).
pub(crate) struct ChatExtras {
    pub(crate) find: ChatFind,
    /// Last copy button that showed feedback and when.
    copied: Option<(String, Instant)>,
    /// A message the view should bring into view (find match or keyboard navigation).
    reveal: RefCell<Option<ChatReveal>>,
    /// Active session and its message count when the transcript was last at the bottom.
    seen: RefCell<(String, usize)>,
    /// Message index keyboard navigation last jumped to.
    nav_index: Option<usize>,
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
            rollup_diffs: RefCell::new(RollupDiffs::new()),
        }
    }
}

/// Mention tokens in composer text: byte ranges of `@path` (an `@` at start or after whitespace,
/// followed by at least one path character up to whitespace or wrapping punctuation).
#[must_use]
pub fn mention_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut token: Option<usize> = None;
    for (at, ch) in text.char_indices() {
        if let Some(start) = token
            && (ch.is_whitespace() || matches!(ch, '`' | ')' | ']' | '}' | ',' | ';' | '"' | '\''))
        {
            spans.push((start, at));
            token = None;
        }
        if token.is_none() && ch == '@' {
            let preceded_ok = at == 0
                || text[..at].chars().next_back().is_some_and(|prev| {
                    prev.is_whitespace() || matches!(prev, '`' | '(' | '[' | '{')
                });
            if preceded_ok {
                token = Some(at);
            }
        }
    }
    if let Some(start) = token {
        spans.push((start, text.len()));
    }
    // A bare `@` (or `@` before wrapping punctuation) is text, not a chip, unless it has a body.
    spans.retain(|&(start, end)| {
        let body = &text[start + 1..end];
        !body.is_empty()
            && body
                .chars()
                .next()
                .is_some_and(|ch| !matches!(ch, ')' | ']' | '}' | ',' | ';' | ':' | '"' | '\''))
    });
    spans
}

fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn fold_into(ch: char, out: &mut Vec<char>) {
    if matches!(ch, 'ß' | 'ẞ') {
        out.push('s');
        out.push('s');
    } else {
        out.extend(ch.to_lowercase());
    }
}

/// Non-overlapping case-insensitive matches of `query` in `text`, as `(char start, char len)`.
fn find_in_text(text: &str, query: &[char]) -> Vec<(usize, usize)> {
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
    /// Enter / Send from the composer: slash and `!` commands run as usual; while a turn runs, a
    /// plain prompt queues behind it (the queued chip shows it above the composer).
    pub fn submit_from_composer(&mut self) {
        let raw = self.composer.draft.trim();
        if raw.is_empty() {
            return;
        }
        let is_command = raw.starts_with('!') || lumen_core::text::is_slash_command(raw);
        if self.enter_would_queue() && !is_command {
            self.queue_composer_draft();
            return;
        }
        self.submit();
    }

    /// True while the find bar has the keyboard.
    #[must_use]
    pub fn chat_find_is_open(&self) -> bool {
        self.transcript.chat_extras.find.open
    }

    // ---- find in chat ----------------------------------------------------------------

    fn chat_find_session_id(&self) -> String {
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
            self.status = StatusMessage::info(crate::i18n::tr("shell.panes.chat"));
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
            crate::i18n::tr("korean.msg.no_results")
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
    pub(super) fn refresh_chat_find(&mut self, jump: bool) {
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
    pub(super) fn chat_find_session_changed(&mut self) {
        *self.transcript.chat_extras.reveal.borrow_mut() = None;
        self.transcript.chat_extras.nav_index = None;
        if self.transcript.chat_extras.find.open {
            self.refresh_chat_find(true);
        }
    }

    // ---- reveal & keyboard navigation -------------------------------------------------

    pub(super) fn request_chat_reveal(&mut self, msg: usize, offset: usize) {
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

    /// Record the scroll position the view resolved for a reveal (find hit or message
    /// navigation): `scroll_up` is the distance from the bottom the frame drew. The view only
    /// borrows the state, so the position is stored as the anchored scroll compensation the
    /// wheel and the next frame's layout both read.
    pub fn set_chat_scroll_resolved(
        &self,
        session_id: &str,
        total: f32,
        view_h: f32,
        scroll_up: f32,
    ) {
        let max_scroll = (total - view_h).max(0.0);
        let scroll = scroll_up.clamp(0.0, max_scroll);
        self.transcript
            .chat_scroll_extra
            .set(scroll - self.transcript.scroll_up);
        self.transcript.transcript_last_total.set(total);
        self.transcript.transcript_last_view.set(view_h);
        session_id.clone_into(&mut self.transcript.transcript_last_session.borrow_mut());
        if scroll <= 0.5 {
            if let Some(session) = self.active_session() {
                *self.transcript.chat_extras.seen.borrow_mut() =
                    (session.id.clone(), session.messages.len());
            }
        } else {
            self.mark_chat_scrolled_away();
        }
    }

    /// Message keyboard navigation last moved to (highlighted in the transcript).
    pub fn chat_focused_message(&self) -> Option<usize> {
        self.transcript.chat_extras.nav_index
    }

    /// Keyboard navigation between messages: move to the previous (`-1`) or next (`1`) message
    /// that has text and scroll it to the top of the transcript.
    pub fn step_chat_message(&mut self, delta: i32) {
        let Some(session) = self.active_session() else {
            return;
        };
        let eligible: Vec<usize> = session
            .messages
            .iter()
            .enumerate()
            .filter(|(_, msg)| !msg.text.trim().is_empty())
            .map(|(index, _)| index)
            .collect();
        if eligible.is_empty() {
            return;
        }
        let position = self.transcript.chat_extras.nav_index.and_then(|current| {
            let at = eligible.iter().position(|&index| index == current)?;
            Some(at as i32)
        });
        let next_pos = match position {
            Some(pos) if delta < 0 => (pos - 1).rem_euclid(eligible.len() as i32),
            Some(pos) => (pos + 1) % eligible.len() as i32,
            None if delta < 0 => eligible.len() as i32 - 1,
            None => 0,
        } as usize;
        let msg = eligible[next_pos];
        self.transcript.chat_extras.nav_index = Some(msg);
        self.request_chat_reveal(msg, 0);
        if self.center_tab() == CenterTab::Chat {
            self.set_focus(FocusArea::Chat);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.message_arg0_of_arg1",
            &[
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(next_pos + 1))),
                ),
                (
                    "arg1",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(eligible.len()))),
                ),
            ],
        ));
    }

    /// Bring message `index` to the top of the transcript (the row action "Scroll this message
    /// to top"). False when there is no such message.
    pub fn scroll_message_to_top(&mut self, index: usize) -> bool {
        let exists = self
            .active_session()
            .is_some_and(|session| index < session.messages.len());
        if exists {
            self.request_chat_reveal(index, 0);
        }
        exists
    }

    /// Now in Unix seconds: the wall clock unless a scene pinned it.
    #[must_use]
    pub fn chat_now_secs(&self) -> i64 {
        self.transcript
            .chat_extras
            .clock_pin
            .unwrap_or_else(|| i64::try_from(lumen_core::timeutil::now_secs()).unwrap_or(i64::MAX))
    }

    /// Pin the state's clock to `now` (Unix seconds) so every time label a scene draws is fixed.
    pub(crate) fn pin_scene_clock(&mut self, now: u64) {
        self.transcript.chat_extras.clock_pin = Some(i64::try_from(now).unwrap_or(i64::MAX));
    }

    /// The pinned scene clock, or the wall clock when no scene pinned it.
    #[must_use]
    pub fn display_now_secs(&self) -> u64 {
        u64::try_from(self.chat_now_secs()).unwrap_or(0)
    }

    /// The label under message `index`: its time in the viewer's zone (`None` for a message
    /// saved without a time).
    #[must_use]
    pub fn message_time_label(&self, index: usize) -> Option<String> {
        let stamp = self.active_session()?.messages.get(index)?.timestamp;
        if stamp == 0 {
            return None;
        }
        // A pinned clock reads in UTC so a scene is the same on every machine.
        let pinned = self.transcript.chat_extras.clock_pin.is_some();
        Some(local_message_time(
            self.lang(),
            i64::try_from(stamp).unwrap_or(i64::MAX),
            self.chat_now_secs(),
            |unix| {
                if pinned {
                    0
                } else {
                    crate::notify::local_utc_offset_minutes_at(unix)
                }
            },
        ))
    }

    // ---- copy feedback ----------------------------------------------------------------

    /// Copy with the inline button feedback: the button keyed `key` shows a check for
    /// [`COPY_FEEDBACK_TTL`].
    pub fn copy_with_feedback(&mut self, text: &str, what: &str, key: &str) {
        self.copy_text(text, what);
        if self.status.kind() != crate::StatusKind::Error {
            self.transcript.chat_extras.copied = Some((key.to_owned(), Instant::now()));
        }
    }

    /// True while the button keyed `key` should show its copied check.
    #[must_use]
    pub fn copy_feedback(&self, key: &str) -> bool {
        self.transcript
            .chat_extras
            .copied
            .as_ref()
            .is_some_and(|(at_key, at)| at_key == key && at.elapsed() < COPY_FEEDBACK_TTL)
    }

    // ---- message actions --------------------------------------------------------------

    /// Resend the prompt that produced assistant message `index`: drops that response and
    /// everything after it, then sends the user prompt again. False when `index` is not an
    /// assistant message with a user prompt before it or a turn is running.
    pub fn retry_message(&mut self, index: usize) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        let Some(msg) = session.messages.get(index) else {
            return false;
        };
        if msg.role != RoleKind::Assistant {
            return false;
        }
        let Some(prompt_at) = session
            .messages
            .iter()
            .take(index)
            .rposition(|m| m.role == RoleKind::User)
        else {
            return false;
        };
        self.retry_from_user_prompt(prompt_at)
    }

    fn retry_from_user_prompt(&mut self, prompt_at: usize) -> bool {
        if self.turn_is_here() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
            return false;
        }
        let index = self.active_index();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        let Some(prompt) = session.messages.get(prompt_at) else {
            return false;
        };
        let raw = prompt.text.clone();
        // The prompt's own images go again; what is staged in the composer stays there.
        let images = crate::attachments::load_message_images(&self.host.data_dir, prompt);
        let removed = session.messages.split_off(prompt_at);
        self.transcript_cut(prompt_at);
        if !self.start_chat_with_images(index, raw, images) {
            if let Some(session) = self.chats.sessions.get_mut(index) {
                session.messages.truncate(prompt_at);
                session.messages.extend(removed);
            }
            self.refresh_chat_find(false);
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.retry_could_not_start_a_turn"));
            return false;
        }
        true
    }

    /// Edit-and-resend: move user message `index` (and everything after it) out of the
    /// transcript back into the composer, focused and ready to send.
    pub fn edit_and_resend(&mut self, index: usize) -> bool {
        let is_user = self
            .active_session()
            .and_then(|session| session.messages.get(index))
            .is_some_and(|message| message.role == RoleKind::User);
        if !is_user || !self.rewind_to_message(index) {
            return false;
        }
        self.focus_composer();
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.edit_the_message_and_press_enter_to_resend",
        ));
        true
    }

    /// Whether assistant message `index` can be retried (has a user prompt before it).
    pub fn can_retry_message(&self, index: usize) -> bool {
        if self.turn_is_here() {
            return false;
        }
        let Some(session) = self.active_session() else {
            return false;
        };
        session
            .messages
            .get(index)
            .is_some_and(|msg| msg.role == RoleKind::Assistant)
            && session.messages[..index]
                .iter()
                .any(|m| m.role == RoleKind::User)
    }

    // ---- links ------------------------------------------------------------------------

    /// Open a link from chat markdown: web URLs go to the browser; `file://`, plain paths and
    /// `path:line` / `path#Lline` open in the viewer at that line. Other schemes are refused.
    pub fn open_chat_link(&mut self, raw: &str) {
        let target = raw.trim();
        if target.is_empty() {
            return;
        }
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            // In a remote chat `localhost` is the host the agent runs on.
            let origin = self.active_remote_chat().map(|chat| chat.host.clone());
            self.set_remote_link_origin(origin);
            let opened = self.open_web_link(target, self.transcript.chat_extras.link_opener, false);
            if self.preview.browser_ui.link_ask.is_some() {
                // The "Ask each time" dialog is open; its answer reports the result.
                return;
            }
            self.status = StatusMessage::from(if opened {
                crate::i18n::tr_args(
                    "state.msg.opened_target",
                    &[(
                        "target",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&target)),
                    )],
                )
            } else {
                crate::i18n::tr_args(
                    "state.msg.could_not_open_target",
                    &[(
                        "target",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&target)),
                    )],
                )
            });
            return;
        }
        if let Some(path) = target.strip_prefix("file://") {
            let path = path.strip_prefix("localhost").unwrap_or(path);
            if path.starts_with('/') {
                self.open_file(crate::util::local_url_path(&percent_decode(path)));
            } else {
                self.status = StatusMessage::error(crate::i18n::tr(
                    "state.msg.not_opening_a_file_link_to_another_host",
                ));
            }
            return;
        }
        if self.looks_like_link_path(target) {
            self.open_file(target);
            return;
        }
        let scheme = target.split(':').next().unwrap_or("");
        self.status = StatusMessage::error(crate::i18n::tr_args(
            "state.msg.not_opening_scheme_links_from_chat_open_web_pages_and_wo_94a38b0",
            &[(
                "scheme",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&scheme)),
            )],
        ));
    }

    fn looks_like_link_path(&self, target: &str) -> bool {
        if target.contains("://") {
            return false;
        }
        if Path::new(target).is_absolute() {
            return true;
        }
        // `src/lib.rs:12`, `src/lib.rs#L12`, `src/lib.rs:12:4` or any existing relative path.
        let base = target
            .split_once('#')
            .map_or(target, |(path, _)| path)
            .split(':')
            .next()
            .unwrap_or(target);
        if base.is_empty() {
            return false;
        }
        let candidate = self.ws.cwd.join(base);
        candidate.exists()
            || base.contains('/')
            || base.rsplit_once('.').is_some_and(|(_, ext)| {
                !ext.is_empty() && ext.chars().all(|ch| ch.is_ascii_alphanumeric())
            })
    }

    // ---- queued prompts & draft -------------------------------------------------------

    /// Prompts waiting behind the running turn (from this composer or the CLI queue).
    pub fn chat_queued_count(&self) -> usize {
        self.chat.turn.queue.len()
    }

    /// First queued prompt's text, shortened for the indicator chip.
    pub fn chat_queued_preview(&self) -> Option<String> {
        let first = self.chat.turn.queue.front()?;
        let line = first.text.lines().next().unwrap_or("").trim();
        if line.is_empty() {
            return Some(crate::i18n::tr("korean.msg.queued_message"));
        }
        let mut out: String = line.chars().take(QUEUED_PREVIEW_CHARS).collect();
        if line.chars().count() > QUEUED_PREVIEW_CHARS {
            out.push('…');
        }
        Some(out)
    }

    /// A typed draft that is waiting while a turn runs (Enter will queue it).
    pub fn chat_draft_pending(&self) -> bool {
        self.enter_would_queue() && !self.composer.draft.trim().is_empty()
    }

    /// Whether the chat on screen cannot start a turn now, so a plain send waits in line.
    #[must_use]
    pub fn enter_would_queue(&self) -> bool {
        self.turn_admission(&self.active_session_id(), None)
            .is_err()
    }

    /// Queue the composer's draft behind the running turn. The composer clears and the status
    /// says where it went. Returns false when nothing was queued.
    pub(super) fn queue_composer_draft(&mut self) -> bool {
        let raw = self.composer.draft.trim().to_owned();
        if raw.is_empty() {
            return false;
        }
        if self.chats.sessions.is_empty() {
            return false;
        }
        let session = self.active_session().map(|s| s.id.clone());
        if !self.queue_prompt(raw, session, Vec::new()) {
            return false;
        }
        self.composer.draft.clear();
        self.composer.cursor = 0;
        self.composer.preedit.clear();
        self.clear_draft_history();
        self.composer.draft_dirty = true;
        let count = self.chat.turn.queue.len();
        self.status = StatusMessage::info(if count == 1 {
            crate::i18n::tr("state.msg.message_queued_sends_when_this_turn_ends")
        } else {
            crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.count_messages_queued",
                &[(
                    "count",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                )],
            )
        });
        true
    }

    // ---- unread while scrolled up -----------------------------------------------------

    /// New messages arrived while the transcript is scrolled up (0 at the bottom). View-driven:
    /// seeing the bottom marks the transcript read.
    pub fn chat_unread_count(&self) -> usize {
        let Some(session) = self.active_session() else {
            return 0;
        };
        let len = session.messages.len();
        if self.transcript.scroll_up + self.transcript.chat_scroll_extra.get() <= 0.5 {
            let mut seen = self.transcript.chat_extras.seen.borrow_mut();
            *seen = (session.id.clone(), len);
            return 0;
        }
        let mut seen = self.transcript.chat_extras.seen.borrow_mut();
        if seen.0 != session.id {
            *seen = (session.id.clone(), len);
            return 0;
        }
        len.saturating_sub(seen.1)
    }

    /// Record that the transcript is at the bottom (scroll actions call this).
    pub(super) fn mark_chat_at_bottom(&self) {
        if self.transcript.scroll_up + self.transcript.chat_scroll_extra.get() <= 0.5
            && let Some(session) = self.active_session()
        {
            *self.transcript.chat_extras.seen.borrow_mut() =
                (session.id.clone(), session.messages.len());
        }
    }

    /// Called when scrolling leaves the bottom so new messages count as unread for this session.
    pub(super) fn mark_chat_scrolled_away(&self) {
        let Some(session) = self.active_session() else {
            return;
        };
        let mut seen = self.transcript.chat_extras.seen.borrow_mut();
        if seen.0 != session.id {
            *seen = (session.id.clone(), session.messages.len());
        }
    }
}

fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(value)) => {
                out.push(value);
                index += 3;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The label of a message stamped `then`, seen at `now` (Unix seconds). Each instant is read
/// with the offset in force then.
fn local_message_time(
    language: crate::i18n::Language,
    then: i64,
    now: i64,
    offset_minutes_at: impl Fn(i64) -> i32,
) -> String {
    let local = |unix: i64| unix.saturating_add(i64::from(offset_minutes_at(unix)) * 60);
    crate::i18n::message_time(language, local(then), local(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mention_spans_find_path_tokens_only() {
        assert_eq!(
            mention_spans("check @src/lib.rs and see `@nope`"),
            vec![(6, 17), (27, 32)]
        );
        assert_eq!(mention_spans("@a.txt\n@b.rs"), vec![(0, 6), (7, 12)]);
        assert!(mention_spans("mail me at a@b.com").is_empty());
        assert!(mention_spans("just @").is_empty());
    }

    #[test]
    fn find_in_text_is_case_folded_and_non_overlapping() {
        assert_eq!(
            find_in_text("Foo foo FOO", &['f', 'o', 'o']),
            vec![(0, 3), (4, 3), (8, 3)]
        );
        assert_eq!(find_in_text("aaaa", &['a', 'a']), vec![(0, 2), (2, 2)]);
        assert!(find_in_text("abc", &[]).is_empty());
        assert_eq!(
            find_in_text("Straße", &['s', 't', 'r', 'a', 's', 's', 'e']),
            vec![(0, 6)]
        );
    }
}

#[cfg(test)]
mod time_label_tests {
    use super::local_message_time;
    use crate::i18n::Language;

    /// New York in 2026: daylight saving from 8 March 07:00 to 1 November 06:00 UTC.
    fn new_york(unix: i64) -> i32 {
        if (1_772_953_200..1_793_512_800).contains(&unix) {
            -240
        } else {
            -300
        }
    }

    #[test]
    fn a_past_message_keeps_the_clock_of_its_own_day_across_a_dst_change() {
        // 7 March 09:00 EST read on 10 March in EDT; 31 October 09:00 EDT read in EST.
        for (then, then_offset, now, now_offset) in [
            (1_772_892_000, -300, 1_773_151_200, -240),
            (1_793_451_600, -240, 1_793_710_800, -300),
        ] {
            assert_eq!(
                local_message_time(Language::default(), then, now, new_york),
                crate::i18n::message_time(
                    Language::default(),
                    then + then_offset * 60,
                    now + now_offset * 60,
                ),
            );
        }
    }
}
