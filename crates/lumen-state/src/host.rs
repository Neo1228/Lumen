//! Policy the windowing host asks of `State` between frames.

use std::time::Duration;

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
    /// True while the host must keep ticking and redrawing even without input.
    pub fn wants_frames(&self) -> bool {
        if self.waiting_on_approval_only() {
            return self.tooltip_pending()
                || self.terminal_visible_live()
                || self.image_animation_playing();
        }
        self.is_active()
            || self.has_pending_io()
            || self.tooltip_pending()
            || self.image_animation_playing()
            || self.settings_glide.is_some()
            || self.viewer_glide.is_some()
    }

    /// How long the host may sleep before the next idle tick.
    ///
    /// Event-driven where it can be: input, resize and the host's own timers redraw (and tick)
    /// on their own. What is left are work sources that only a poll finds (`Self::has_open_source`)
    /// and timers. With no open source the sleep runs to the next timer (`QUIET_POLL`, instead of a
    /// fixed 180 ms); the caret blink is the runtime's own timer, not the state's.
    pub fn idle_poll_interval(&self) -> Option<Duration> {
        Some(if self.terminal_visible_live() {
            if self
                .term
                .session
                .as_ref()
                .is_some_and(|terminal| terminal.quiet_for() < TERMINAL_BURST)
            {
                TERMINAL_POLL
            } else {
                TERMINAL_IDLE_POLL
            }
        } else if self.has_open_source() {
            IDLE_POLL
        } else {
            self.quiet_poll_interval()
        })
    }

    /// Next due timer while no source is open.
    fn quiet_poll_interval(&self) -> Duration {
        let next = if self.edit_mode && self.editor.is_some() {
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

    /// A worker, peer process or pending write that can deliver something with no timer of its
    /// own, so the loop has to look every [`IDLE_POLL`]. Jobs counted by [`Self::has_pending_io`]
    /// are included; the rest are the long-lived ones it leaves out.
    pub(crate) fn has_open_source(&self) -> bool {
        self.has_pending_io()
            || self.is_active()
            || self.store.save_requested.is_some()
            || self.store.save_status != SaveStatus::Idle
            || self
                .term
                .session
                .as_ref()
                .is_some_and(|t| !t.exited && t.quiet_for() < TERMINAL_BURST)
            || self.tools.lsp.is_some()
            || self.tools.debug.live()
            || self.dap.rx.is_some()
            || self.info_reads_pending()
            || self.agents.iter().any(|run| run.rx.is_some())
            || self.tooltip_pending()
            || self.store.spill_job.is_some()
            || crate::view_jobs::pending()
    }
}
