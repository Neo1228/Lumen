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

mod find;
mod mentions;
mod queue_preview;
#[cfg(test)]
mod retry;
pub(crate) use find::ChatExtras;
#[cfg(test)]
use find::*;
pub use find::{ChatFindBarView, ChatFindMatch};
pub use mentions::mention_spans;
use mentions::*;

/// Longest find query the field accepts.
const MAX_QUERY_CHARS: usize = 200;
/// How long a copy button keeps its "Copied" check.
pub const COPY_FEEDBACK_TTL: Duration = Duration::from_millis(1500);
/// Most matches one query collects; the count says `N+` past this.
const MAX_FIND_MATCHES: usize = 2000;
/// Longest first line of a queued prompt shown in the composer chip.
const QUEUED_PREVIEW_CHARS: usize = 60;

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

    // ---- find in chat ----------------------------------------------------------------

    // ---- reveal & keyboard navigation -------------------------------------------------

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
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.message_arg0_of_arg1",
            &[
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(next_pos + 1))),
                ),
                (
                    "arg1",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(eligible.len()))),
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

    // ---- links ------------------------------------------------------------------------

    // ---- queued prompts & draft -------------------------------------------------------

    // ---- unread while scrolled up -----------------------------------------------------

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

/// The label of a message stamped `then`, seen at `now` (Unix seconds). Each instant is read
/// with the offset in force then.
fn local_message_time(
    language: lumen_i18n::Language,
    then: i64,
    now: i64,
    offset_minutes_at: impl Fn(i64) -> i32,
) -> String {
    let local = |unix: i64| unix.saturating_add(i64::from(offset_minutes_at(unix)) * 60);
    lumen_i18n::message_time(language, local(then), local(now))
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
    use lumen_i18n::Language;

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
                lumen_i18n::message_time(
                    Language::default(),
                    then + then_offset * 60,
                    now + now_offset * 60,
                ),
            );
        }
    }
}
