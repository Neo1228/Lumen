//! Performance notices from General settings: a toast when the disk is almost full, chat history
//! grows large, or many hidden browser tabs stay loaded. Each notice honours its own switch and
//! appears at most once per run.

use std::path::Path;
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use crate::i18n::{Arg, tr, tr_args};
use crate::notify::ToastKind;

/// First check this long after start, so launch work is not slowed.
const FIRST_CHECK: Duration = Duration::from_secs(45);
/// Gap between later checks.
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
/// Below this much free space (or 5% of the disk) the disk notice shows.
const LOW_DISK_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// `sessions.json` larger than this counts as a large history.
const LARGE_HISTORY_BYTES: u64 = 200 * 1024 * 1024;
/// Hidden browser tabs at which Memory Saver is suggested.
const HIDDEN_TABS: usize = 8;

/// Per-run bookkeeping of the performance notices.
#[derive(Debug, Default)]
pub(crate) struct PerfNotices {
    next_check: Option<Instant>,
    /// `df` of the data volume, running off the UI thread (a hung network mount blocks it).
    disk_job: Option<Job<Option<(u64, u64)>>>,
    disk_shown: bool,
    history_shown: bool,
    tabs_shown: bool,
}

/// Free and total bytes of the volume holding `path`, from `df -Pk`.
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    let output = lumen_common::proc::command("df")
        .arg("-Pk")
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().nth(1)?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    let total: u64 = fields.get(1)?.parse().ok()?;
    let free: u64 = fields.get(3)?.parse().ok()?;
    Some((free.saturating_mul(1024), total.saturating_mul(1024)))
}

impl State {
    /// Collect the finished `df` and raise the disk notice when space is low.
    fn poll_disk_notice(&mut self) -> bool {
        let Some(job) = self.attention.notify.perf.disk_job.take() else {
            return false;
        };
        let space = match job.poll() {
            JobPoll::Pending => {
                self.attention.notify.perf.disk_job = Some(job);
                return false;
            }
            JobPoll::Done(space) => space,
            JobPoll::Lost => None,
        };
        let Some((free, total)) = space else {
            return false;
        };
        if self.attention.notify.perf.disk_shown
            || !(free < LOW_DISK_BYTES || free.saturating_mul(20) < total)
        {
            return false;
        }
        self.attention.notify.perf.disk_shown = true;
        let gigabytes = (free / (1024 * 1024 * 1024)).to_string();
        let body = tr_args(
            "settings_a.perf.disk_body",
            &[("free", Arg::Str(&gigabytes))],
        );
        self.push_toast(
            ToastKind::Job,
            &tr("settings_a.notify.perf_disk"),
            &body,
            "perf-disk",
            None,
        );
        true
    }

    /// Raise the due performance notices. Cheap: it returns at once between checks.
    pub(crate) fn check_perf_notices(&mut self) -> bool {
        // Scenes never read the host: free disk space is not theirs to show.
        if self.host.headless || self.host.scene_fixed {
            return false;
        }
        let mut raised = self.poll_disk_notice();
        let now = self.store.clock.now();
        let due = *self
            .attention
            .notify
            .perf
            .next_check
            .get_or_insert(now + FIRST_CHECK);
        if now < due {
            return raised;
        }
        self.attention.notify.perf.next_check = Some(now + CHECK_EVERY);
        let prefs = self.app.settings_ui.prefs();
        let (want_disk, want_history, want_tabs) = (
            prefs.perf_disk_notice,
            prefs.perf_history_notice,
            prefs.perf_tabs_notice,
        );
        if want_disk
            && !self.attention.notify.perf.disk_shown
            && self.attention.notify.perf.disk_job.is_none()
        {
            let dir = self.host.data_dir.clone();
            self.attention.notify.perf.disk_job = Some(Job::spawn(move || disk_space(&dir)));
        }
        if want_history && !self.attention.notify.perf.history_shown {
            let size = std::fs::metadata(self.host.data_dir.join("sessions.json"))
                .map(|meta| meta.len())
                .unwrap_or(0);
            if size > LARGE_HISTORY_BYTES {
                self.attention.notify.perf.history_shown = true;
                let megabytes = (size / (1024 * 1024)).to_string();
                let body = tr_args(
                    "settings_a.perf.history_body",
                    &[("size", Arg::Str(&megabytes))],
                );
                self.push_toast(
                    ToastKind::Job,
                    &tr("settings_a.notify.perf_history"),
                    &body,
                    "perf-history",
                    None,
                );
                raised = true;
            }
        }
        if want_tabs
            && !self.attention.notify.perf.tabs_shown
            && !self.pane_prefs().browser_memory_saver
        {
            let hidden = self.browser().tabs.len().saturating_sub(1);
            if hidden >= HIDDEN_TABS {
                self.attention.notify.perf.tabs_shown = true;
                let count = hidden.to_string();
                let body = tr_args("settings_a.perf.tabs_body", &[("count", Arg::Str(&count))]);
                self.push_toast(
                    ToastKind::Job,
                    &tr("settings_a.notify.perf_tabs"),
                    &body,
                    "perf-tabs",
                    None,
                );
                raised = true;
            }
        }
        raised
    }
}
