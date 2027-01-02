//! Per-frame polling of background jobs, queues and turn events.
//!
//! `State::tick` runs the ordered slots in [`jobs`]; `has_pending_io` and `settle_background_jobs`
//! read the same registry. Each concern's landing code lives in its own module: [`io`] (scan, open
//! and diagnostics results), [`queue`] (CLI queue) and [`turn`] (provider events).

mod io;
mod jobs;
#[cfg(test)]
mod launcher_tests;
mod login_env;
mod queue;
#[cfg(test)]
mod schedule_tests;
mod turn;

use std::time::{Duration, Instant};

use crate::State;
use crate::persist::{DRAFT_AUTOSAVE_DELAY, EXTERNAL_SESSION_POLL};
use crate::status::{StatusKind, StatusMessage};
use lumen_core::proc::LauncherCause;

use self::jobs::JOBS;

/// A tick step slower than this drops a frame.
const SLOW_TICK_STEP: Duration = Duration::from_millis(16);
/// Set `LUMEN_LOG_SLOW_TICKS` to name the steps behind a hitch on stderr.
static LOG_SLOW_TICKS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    lumen_common::proc::login_env::var_os("LUMEN_LOG_SLOW_TICKS").is_some()
});

impl State {
    /// Block until every settled background job finishes or `max` elapses. For scenes,
    /// scripts and tests; the UI polls the jobs from `tick` instead. Long-lived streams and
    /// timers are not waited on, and a job not in flight is never started by settling.
    pub(crate) fn settle_background_jobs(&mut self, max: Duration) {
        let deadline = Instant::now() + max;
        loop {
            let mut pending = false;
            for slot in JOBS.iter() {
                if slot.settle() && slot.is_pending(self) {
                    pending = true;
                    slot.poll(self);
                }
            }
            if !pending || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Headless snapshots (`AppSpec::settle`): wait up to `max` for every background job that
    /// finishes by itself, polling each as it lands. True when any was in flight, so the caller
    /// ticks again: a landed job may start the next one.
    pub fn settle_for_snapshot(&mut self, max: Duration) -> bool {
        let in_flight = JOBS
            .iter()
            .any(|slot| slot.settle() && slot.is_pending(self));
        if in_flight {
            self.settle_background_jobs(max);
        }
        // A snapshot shows one instant: waiting for slow jobs must not age the status line out
        // (it would read "Ready" instead of the scene's message on a loaded machine).
        self.status.keep_fresh();
        self.hold_toasts_for_snapshot();
        // Scroll glides are wall-clock animations: a snapshot jumps to where they end.
        self.host.scene_snap_scrolls = true;
        if let Some(glide) = self.frame.settings_glide.take() {
            self.layout.settings_scroll = glide.to.clamp(0.0, self.max_settings_scroll().max(0.0));
        }
        if let Some(glide) = self.frame.viewer_glide.take() {
            self.preview.viewer_scroll = glide.to.clamp(0.0, self.max_viewer_scroll().max(0.0));
        }
        // Same for the hover tooltip: it appears after a rest of wall-clock time, so a slow
        // render must not decide whether a scene shows one. A tooltip that appeared only because
        // the tick was delayed is dropped again.
        self.frame.restart_hover_clock();
        in_flight
    }

    /// True while any registered job or pending write is in flight.
    pub fn has_pending_io(&self) -> bool {
        JOBS.iter().any(|slot| slot.is_pending(self))
    }

    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        for slot in JOBS.iter() {
            let start = Instant::now();
            changed |= slot.poll(self);
            if *LOG_SLOW_TICKS && start.elapsed() > SLOW_TICK_STEP {
                eprintln!("lumen: slow tick step {}: {:?}", slot.name, start.elapsed());
            }
        }
        changed |= self.sync_todos();
        changed |= self.sync_os_accessibility();
        changed |= self.frame.sync_seam_hover();
        changed |= self.sync_centre_tabs();
        self.note_tab_active();
        changed |= self.autosave_tick();
        changed |= self.image_animation_tick();
        changed |= self.usage_limit_tick();
        changed |= self.cli_accounts_tick();
        changed |= self.bots_tick();
        changed |= self.plugin_host_tick();
        changed |= self.remote_poll();
        changed |= self.question_tick();
        changed |= self.goal_tick();
        changed |= self.step_scroll_glides();
        changed |= self.shutdown_signal_tick();
        changed |= self.login_env_tick();
        self.purge_tick();
        changed |= self.unreadable_store_tick();
        changed |= self.launcher_problem_tick();
        changed
    }

    /// Say once which stores could not be read and what became of them.
    fn unreadable_store_tick(&mut self) -> bool {
        let found = lumen_core::fsutil::take_unreadable_in(&self.host.data_dir);
        let Some(path) = found.last() else {
            return false;
        };
        let copy = lumen_core::fsutil::corrupt_copy_path(path);
        let key = if copy.is_file() {
            "state.store.copied"
        } else {
            "state.store.kept"
        };
        self.status = StatusMessage::error(lumen_i18n::tr_with(
            key,
            &[("path", &path.display()), ("copy", &copy.display())],
        ));
        true
    }

    /// Say that an agent had no verified launcher: in the status line and in the inbox.
    fn launcher_problem_tick(&mut self) -> bool {
        let Some(problem) = lumen_core::proc::take_launcher_problem() else {
            return false;
        };
        let id = match (problem.refused, problem.cause) {
            (false, _) => "agents.launcher.terminal",
            (true, LauncherCause::Changed) => "agents.launcher.refused.changed",
            (true, LauncherCause::Locked) => "agents.launcher.refused.locked",
            (true, LauncherCause::Folder) => "agents.launcher.refused.folder",
        };
        let path = problem.path.display();
        let body = lumen_i18n::tr_with(id, &[("reason", &problem.why), ("path", &path)]);
        self.push_inbox(&lumen_i18n::tr("agents.launcher.title"), &body, "error", "");
        self.status = StatusMessage::error(body);
        true
    }

    /// A termination signal asks the window to close, once, through the usual close path.
    fn shutdown_signal_tick(&mut self) -> bool {
        if !lumen_core::shutdown::take_request() {
            return false;
        }
        self.approve_close();
        self.request_window_command(lumen_input::WindowCommand::Close);
        true
    }

    /// Advance the smooth scroll glides (settings target, viewer symbol jump).
    fn step_scroll_glides(&mut self) -> bool {
        let now = self.store.clock.now();
        let mut changed = false;
        if let Some(glide) = self.frame.viewer_glide {
            let (value, done) = glide.step(now);
            let max = self.max_viewer_scroll();
            self.preview.viewer_scroll = value.clamp(0.0, max.max(0.0));
            if done {
                self.frame.viewer_glide = None;
            }
            changed = true;
        }
        changed
    }

    /// Queue files, companion approvals and external sessions: work other processes handed us.
    fn poll_external_queues(&mut self) -> bool {
        let mut changed = false;
        // Queue files are stat-polled at the session-sync cadence, not every frame.
        let queues_due = self
            .host
            .external
            .last_queue_poll
            .is_none_or(|at| self.store.clock.since(at) >= EXTERNAL_SESSION_POLL);
        if queues_due {
            self.host.external.last_queue_poll = Some(self.store.clock.now());
            changed |= self.poll_cli_queue();
            changed |= self.windows_tick();
            changed |= self.poll_shared_settings();
            changed |= self.poll_left_gate_notices();
        }
        if !self.chat.context.compacting
            && !self.chat.turn.queue.is_empty()
            && self.drain_pending_prompt()
        {
            changed = true;
        }
        if queues_due && self.poll_companion_approvals() {
            changed = true;
        }
        changed |= self.poll_answer_guard();
        if self.poll_external_sessions() {
            changed = true;
        }
        changed
    }

    /// Resize the terminal to its pane, pull its output and snapshot it about once a second.
    fn poll_terminal(&mut self) -> bool {
        self.poll_terminal_session()
    }

    fn poll_hook_failures(&mut self) -> bool {
        let mut changed = false;
        while let Ok(failure) = self.chat.approval.hook_rx.try_recv() {
            self.status = StatusMessage::from(failure);
            changed = true;
        }
        changed |= self.poll_gate_notices();
        changed
    }

    fn autosave_draft(&mut self) {
        self.poll_draft_write();
        if self.composer.draft_dirty
            && self.composer.last_autosave.elapsed() >= DRAFT_AUTOSAVE_DELAY
            && self.save_draft_in_background()
        {
            self.composer.draft_dirty = false;
            self.composer.last_autosave = Instant::now();
        }
    }
}

impl State {
    /// True when a transient status text was reset to Ready.
    fn age_status(&mut self) -> bool {
        if self.busy() || self.active_agents() > 0 || !self.status.expired() {
            return false;
        }
        self.status = StatusMessage::ready();
        true
    }

    /// Test helper: age the current status line by `by` so the next tick can expire it.
    #[doc(hidden)]
    pub fn backdate_status_for_test(&mut self, by: Duration) {
        self.status.backdate(by);
    }

    /// Clear an informational/success line left over from scene setup.
    pub fn clear_transient_status(&mut self) {
        if matches!(self.status.kind(), StatusKind::Info | StatusKind::Success) {
            self.status = StatusMessage::ready();
        }
    }
}

/// Polling of work queued by other processes (CLI queue, companion approvals, schedules).
pub(crate) struct ExternalPollState {
    pub(crate) enabled: bool,
    pub(crate) last_queue_poll: Option<Instant>,
    pub(crate) last_automation_check: u64,
    pub(crate) automation_cursor_minute: u64,
    /// The workspace's plugins, automations and projects being read off the UI thread.
    pub(crate) extensions: Option<crate::plugins::ExtensionsLoad>,
    /// Bumped by every synchronous plugin refresh; an in-flight read started before it is stale.
    pub(crate) extensions_epoch: u64,
    /// Lock order of the newest landed plugin change; an older snapshot landing late is dropped.
    pub(crate) plugin_snapshot_seq: u64,
}

impl Default for ExternalPollState {
    fn default() -> Self {
        Self {
            enabled: true,
            last_queue_poll: None,
            last_automation_check: 0,
            automation_cursor_minute: 0,
            extensions: None,
            extensions_epoch: 0,
            plugin_snapshot_seq: 0,
        }
    }
}
