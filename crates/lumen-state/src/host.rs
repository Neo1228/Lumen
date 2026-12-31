//! Policy the windowing host asks of `State` between frames.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::State;
use crate::persist::{EXTERNAL_SESSION_POLL, SaveStatus};

/// Idle poll period while a terminal is visibly streaming output.
const TERMINAL_POLL: Duration = Duration::from_millis(40);
/// Backed-off terminal poll after half a second without output.
const TERMINAL_IDLE_POLL: Duration = Duration::from_millis(200);
/// How long after the last terminal output the fast poll stays on.
const TERMINAL_BURST: Duration = Duration::from_millis(500);

/// Idle poll period while something can hand the UI a result without a timer announcing it
/// (a live terminal, language server, debug adapter, background read or write).
const IDLE_POLL: Duration = Duration::from_millis(180);

/// Idle poll period of a running turn or agent. Its events wake the window, so this only moves
/// what is counted in time: elapsed seconds, the stop grace and the stall notice.
const ACTIVE_TURN_POLL: Duration = Duration::from_millis(250);

/// First look for the result of a background read that just started.
const READ_POLL_MIN: Duration = Duration::from_millis(4);

thread_local! {
    /// When the reads in flight on this (UI) thread's state began, keyed by the job count then.
    static READS_SINCE: Cell<Option<(u64, Instant)>> = const { Cell::new(None) };
}

/// The wait before looking again for a read that has run for `age`: a fraction of that age, so
/// a quick read lands at once and a slow one is not polled at frame rate. The host is also woken
/// when a job finishes where the app wired `jobs::set_completion_waker`.
fn read_poll(age: Duration) -> Duration {
    (age / 4).clamp(READ_POLL_MIN, IDLE_POLL)
}

/// Longest sleep when nothing is in flight: every remaining poller works on a period of at
/// least this long (the external session/queue poll is the fastest), so waking sooner only
/// re-checks timestamps.
const QUIET_POLL: Duration = EXTERNAL_SESSION_POLL;

/// Same, with the editor open: it re-reads the file's stamp every second.
const QUIET_POLL_EDITING: Duration = Duration::from_millis(500);

/// Quiet sleep while the window is not focused: hook events and external commands still arrive
/// within this long, and an idle background window wakes a third as often.
const QUIET_POLL_UNFOCUSED: Duration = Duration::from_secs(2);

/// Never ask for a shorter sleep than this (an overdue timer must not spin the loop).
const MIN_WAKE: Duration = Duration::from_millis(10);

impl State {
    /// True while the host must keep ticking and redrawing even without input. A background read
    /// is not such a reason: it is awaited by [`Self::idle_poll_interval`], without frames.
    /// A snapshot run is the exception: its host pumps ticks only while this holds.
    ///
    /// A running turn or agent is not one either: its events wake the window, and
    /// [`Self::idle_poll_interval`] keeps its elapsed time moving. A snapshot run still waits
    /// for it.
    pub fn wants_frames(&self) -> bool {
        if self.waiting_on_approval_only() {
            return self.tooltip_pending()
                || self.terminal_visible_live()
                || self.image_animation_playing();
        }
        self.tooltip_pending()
            || self.image_animation_playing()
            || self.frame.settings_glide.is_some()
            || self.frame.viewer_glide.is_some()
            || (self.host.scene_snap_scrolls && (self.is_active() || self.has_pending_io()))
    }

    /// How long the host may sleep before the next idle tick.
    ///
    /// Event-driven where it can be: input, resize and the host's own timers redraw (and tick)
    /// on their own, and output (terminal, chat, language server, debug adapter, IPC, hooks,
    /// remote link) wakes the window. What is left are work sources that only a poll finds
    /// (`Self::has_polled_source`) and timers. With neither the sleep runs to the next timer (`QUIET_POLL`, instead of a
    /// fixed 180 ms); the caret blink is the runtime's own timer, not the state's.
    pub fn idle_poll_interval(&self) -> Option<Duration> {
        let read = self.background_read_wait();
        let wait = if self.terminal_visible_live() {
            if self
                .terms
                .term
                .session
                .as_ref()
                .is_some_and(|terminal| terminal.quiet_for() < TERMINAL_BURST)
            {
                TERMINAL_POLL
            } else {
                TERMINAL_IDLE_POLL
            }
        } else if self.has_polled_source() {
            IDLE_POLL
        } else if self.is_active() {
            ACTIVE_TURN_POLL
        } else {
            self.quiet_poll_interval()
        };
        let wait = read.map_or(wait, |read| read.min(wait));
        // A read resting after the last one has a time of its own.
        Some(self.files.tree.explorer.git_due.map_or(wait, |due| {
            due.saturating_duration_since(Instant::now())
                .max(MIN_WAKE)
                .min(wait)
        }))
    }

    /// The poll a read in flight asks for, or `None` without one.
    fn background_read_wait(&self) -> Option<Duration> {
        if !self.has_pending_io() {
            READS_SINCE.set(None);
            return None;
        }
        let started = lumen_core::jobs::started_count();
        let now = Instant::now();
        let since = match READS_SINCE.get() {
            Some((count, since)) if count == started => since,
            _ => now,
        };
        READS_SINCE.set(Some((started, since)));
        Some(read_poll(now.saturating_duration_since(since)))
    }

    /// Next due timer while no source is open.
    fn quiet_poll_interval(&self) -> Duration {
        let next = if self.code.edit_mode && self.code.editor.is_some() {
            QUIET_POLL_EDITING
        } else {
            QUIET_POLL
        };
        if self.window_focused() {
            next.max(MIN_WAKE)
        } else {
            next.max(QUIET_POLL_UNFOCUSED)
        }
    }

    /// Work that finishes without waking the window or waits for a short timer, so the loop has
    /// to look every [`IDLE_POLL`]. Jobs counted by [`Self::has_pending_io`] are included.
    fn has_polled_source(&self) -> bool {
        self.has_pending_io()
            || self.store.save_requested.is_some()
            || self.store.save_status != SaveStatus::Idle
            || self
                .terms
                .term
                .session
                .as_ref()
                .is_some_and(|t| !t.exited && t.quiet_for() < TERMINAL_BURST)
            || self.info_reads_pending()
            || self.tooltip_pending()
            || self.store.spill_job.is_some()
            || crate::view_jobs::pending()
    }

    /// Anything at all that can still deliver: what a test waits out before it looks at the
    /// quiet intervals.
    #[cfg(test)]
    pub(crate) fn has_open_source(&self) -> bool {
        self.has_polled_source()
            || self.is_active()
            || self.code.tools.lsp.is_some()
            || self.code.tools.debug.live()
            || self.code.dap.rx.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_poll_backs_off_with_the_age_of_the_read() {
        assert_eq!(read_poll(Duration::ZERO), READ_POLL_MIN);
        assert_eq!(
            read_poll(Duration::from_millis(100)),
            Duration::from_millis(25)
        );
        assert_eq!(read_poll(Duration::from_secs(5)), IDLE_POLL);
    }

    #[test]
    fn a_background_read_asks_for_no_frames_and_is_polled() {
        let dir = lumen_common::testutil::TestDir::new("host-read");
        let mut state = State::new_with_data_dir(dir.join("data"));
        lumen_common::testutil::wait_for("the startup reads", || {
            state.tick();
            !state.has_pending_io()
        });
        let (release, hold) = std::sync::mpsc::channel::<()>();
        state.files.tree.explorer.git_job = Some((
            state.ws.cwd.clone(),
            lumen_core::jobs::Job::spawn(move || {
                let _ = hold.recv();
                Default::default()
            }),
        ));
        assert!(state.has_pending_io());
        assert!(!state.wants_frames(), "a read draws nothing");
        let wait = state.idle_poll_interval().expect("an interval");
        assert!(wait <= Duration::from_millis(10), "{wait:?}");
        // A snapshot still waits for it.
        state.host.scene_snap_scrolls = true;
        assert!(state.wants_frames());
        let _ = release.send(());
    }
}
