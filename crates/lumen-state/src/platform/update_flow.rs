//! The update flow in State: stages, download job, install and rollback, scheduling.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lumen_core::jobs::{Job, JobPoll};
use lumen_platform::updater::install::{self, Block, Plan, Running};
use lumen_platform::updater::{Channel, Mode, Prepared, Progress, Release, Target};

use crate::State;
use crate::updates::UpdateStatus;

/// Where an offered update is in its life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStage {
    /// Nothing downloaded.
    None,
    Downloading,
    /// Downloaded, verified and unpacked: install needs one click.
    Ready,
    /// The helper was started and the window is closing.
    Installing,
    /// Lumen cannot install this one itself; the text says why.
    Blocked(String),
    Failed(String),
}

/// The one thing the update dialog can do next: the furthest step that is verified to work for
/// this install. `None` when Lumen cannot do any, and the release notes are the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    Download,
    Retry,
    Cancel,
    Install,
}

/// The sidebar-footer pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePill {
    pub stage: UpdateStage,
    pub version: String,
    pub percent: Option<u8>,
}

type PrepareJob = Job<Result<Prepared, lumen_platform::PlatformError>>;

pub(crate) struct UpdateFlow {
    pub(crate) release: Option<Release>,
    pub(crate) stage: UpdateStage,
    /// Why Lumen cannot install the offered release here, found when it was offered.
    pub(crate) blocker: Option<String>,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    job: Option<PrepareJob>,
    pub(crate) auto_job: Option<Job<Result<lumen_platform::updater::CheckOutcome, String>>>,
    prepared: Option<(Prepared, Plan)>,
    /// An install waiting for the answer to the quit dialog.
    pub(crate) after_quit: Option<PendingInstall>,
    pub(crate) failures: u32,
}

/// A verified install (or rollback) that may start once quitting is approved.
pub(crate) struct PendingInstall {
    plan: Plan,
    version: String,
    rollback: bool,
}

impl Default for UpdateFlow {
    fn default() -> Self {
        Self {
            release: None,
            stage: UpdateStage::None,
            blocker: None,
            progress: Arc::default(),
            cancel: Arc::default(),
            job: None,
            auto_job: None,
            prepared: None,
            after_quit: None,
            failures: 0,
        }
    }
}

impl UpdateFlow {
    /// The progress cell the download job writes into (scenes set it directly).
    pub(crate) fn progress_slot(&self) -> &Mutex<Progress> {
        &self.progress
    }

    /// A newer release was found: remember it and drop any older download.
    pub(crate) fn offer(&mut self, release: Release) {
        if self
            .release
            .as_ref()
            .is_some_and(|old| old.version != release.version)
        {
            self.prepared = None;
            self.stage = UpdateStage::None;
        }
        self.blocker = None;
        self.release = Some(release);
    }
}

fn running(version: &str) -> Running {
    Running {
        exe: std::env::current_exe().unwrap_or_default(),
        appimage: lumen_common::proc::login_env::var_os("APPIMAGE").map(std::path::PathBuf::from),
        version: version.to_owned(),
        pid: std::process::id(),
    }
}

fn block_text(block: &Block) -> String {
    match block {
        Block::NotInstalled => lumen_i18n::tr("platform.update.not_installed"),
        Block::ExternallyManaged(_) => lumen_i18n::tr("platform.update.managed"),
        Block::NoPayload => lumen_i18n::tr("platform.update.no_download"),
        Block::OsTooOld { required } => lumen_i18n::tr_args(
            "platform.update.os_too_old",
            &[("required", lumen_i18n::Arg::Str(required))],
        ),
    }
}

impl State {
    /// Updater preferences.
    #[must_use]
    pub fn update_settings(&self) -> &crate::updates::UpdateSettings {
        &self.app.updates.settings
    }

    /// Stage of the offered update.
    #[must_use]
    pub fn update_stage(&self) -> &UpdateStage {
        &self.app.platform.flow.stage
    }

    /// Release notes of the offered update.
    #[must_use]
    pub fn update_notes(&self) -> Option<&str> {
        self.app
            .platform
            .flow
            .release
            .as_ref()
            .map(|release| release.notes.as_str())
    }

    /// How the offered release's files are vouched for.
    #[must_use]
    pub fn update_assurance(&self) -> Option<lumen_platform::updater::Assurance> {
        self.app
            .platform
            .flow
            .release
            .as_ref()
            .map(|release| release.assurance)
    }

    /// Download progress in whole percent.
    #[must_use]
    pub fn update_percent(&self) -> Option<u8> {
        self.app
            .platform
            .flow
            .progress
            .lock()
            .ok()
            .and_then(|progress| progress.percent())
    }

    /// The version a rollback would restore.
    #[must_use]
    pub fn update_rollback_version(&self) -> Option<String> {
        install::rollback_version(&self.host.data_dir)
    }

    /// What the sidebar footer should show: an available, downloading or ready update the user
    /// has not dismissed.
    #[must_use]
    pub fn update_pill(&self) -> Option<UpdatePill> {
        let release = self.app.platform.flow.release.as_ref()?;
        let version = release.version.to_string();
        let stage = self.app.platform.flow.stage.clone();
        let offered = matches!(self.app.updates.status, UpdateStatus::Available { .. });
        if stage == UpdateStage::None && (!offered || self.update_dismissed_version() == version) {
            return None;
        }
        Some(UpdatePill {
            percent: self.update_percent(),
            stage,
            version,
        })
    }

    fn persist_updates(&self) {
        self.app.updates.persist(&self.host.data_dir);
    }

    /// Switch between the stable and beta channels.
    pub fn set_update_channel(&mut self, channel: Channel) {
        if let Err(reason) =
            lumen_common::admin_policy::current().check_update_channel(channel.as_str())
        {
            self.status = crate::status::StatusMessage::error(reason);
            return;
        }
        self.app.updates.settings.channel = channel;
        self.app.platform.flow.release = None;
        self.app.platform.flow.stage = UpdateStage::None;
        self.app.updates.status = UpdateStatus::Idle;
        self.persist_updates();
        self.platform_info(
            "platform.update.channel_set",
            &[("channel", channel.as_str())],
        );
    }

    /// Choose what the app may do about updates on its own.
    pub fn set_update_mode(&mut self, mode: Mode) {
        self.app.updates.settings.mode = mode;
        self.persist_updates();
        self.platform_info("platform.update.mode_set", &[("mode", mode.as_str())]);
    }

    /// Set the adoption delay to one of the offered values.
    pub fn set_update_delay_days(&mut self, days: u32) {
        if lumen_platform::updater::schedule::DELAYS.contains(&days) {
            self.app.updates.settings.delay_days = days;
            self.persist_updates();
            let text = days.to_string();
            self.platform_info(
                "a11y_i18n.plural.platform.update.delay_set",
                &[("days", &text)],
            );
        }
    }

    /// Developer opt-in: install releases that no trusted signature covers.
    pub fn set_update_allow_unsigned(&mut self, allow: bool) {
        self.app.updates.settings.allow_unsigned = allow;
        self.persist_updates();
        self.refresh_update_blocker();
    }

    /// Why this release must not be downloaded here, before anything is fetched.
    fn download_block(&self, release: &Release) -> Option<String> {
        let target = Target::current();
        if let Some(artifact) = release.artifact_for(target)
            && !artifact.kind.installable()
        {
            return Some(lumen_i18n::tr("platform.update.no_download"));
        }
        let allow_unsigned = self.app.updates.settings.allow_unsigned;
        if lumen_platform::updater::require_trusted(release, allow_unsigned).is_err() {
            return Some(lumen_i18n::tr("platform_cli.update.unsigned_blocked"));
        }
        if self.app.updates.settings.is_replayed(release) {
            return Some(lumen_i18n::tr("platform_cli.update.older_than_seen"));
        }
        let os_version = install::current_os_version(target);
        install::check_os(release, target, os_version.as_deref())
            .err()
            .map(|block| block_text(&block))
    }

    /// Find out once, when a release is offered or the trust setting changes, whether Lumen can
    /// install it here at all: a download that could never be installed is not offered.
    pub(crate) fn refresh_update_blocker(&mut self) {
        let blocker = self.app.platform.flow.release.as_ref().and_then(|release| {
            let target = Target::current();
            let Some(artifact) = release.artifact_for(target) else {
                return Some(lumen_i18n::tr("platform.update.no_download"));
            };
            self.download_block(release).or_else(|| {
                // The same decision the install takes after the download; it only reads paths.
                install::plan(
                    &self.host.data_dir,
                    artifact.kind,
                    std::path::Path::new(""),
                    &release.version,
                    &running(env!("CARGO_PKG_VERSION")),
                    target,
                )
                .err()
                .map(|block| block_text(&block))
            })
        });
        self.app.platform.flow.blocker = blocker;
    }

    /// Why Lumen cannot install the offered release here, if it cannot.
    #[must_use]
    pub fn update_blocker(&self) -> Option<&str> {
        self.app.platform.flow.blocker.as_deref()
    }

    /// The main action of the update dialog.
    #[must_use]
    pub fn update_main_action(&self) -> Option<UpdateAction> {
        let can_download = || {
            matches!(self.app.updates.status, UpdateStatus::Available { .. })
                && self
                    .update_assurance()
                    .is_some_and(|how| how != lumen_platform::updater::Assurance::None)
                && self.update_blocker().is_none()
        };
        match self.update_stage() {
            UpdateStage::Ready => Some(UpdateAction::Install),
            UpdateStage::Downloading => Some(UpdateAction::Cancel),
            UpdateStage::Installing | UpdateStage::Blocked(_) => None,
            UpdateStage::None => can_download().then_some(UpdateAction::Download),
            UpdateStage::Failed(_) => can_download().then_some(UpdateAction::Retry),
        }
    }

    /// Start downloading and verifying the offered release. Never installs.
    pub fn download_update(&mut self) {
        let Some(release) = self.app.platform.flow.release.clone() else {
            return;
        };
        if matches!(
            self.app.platform.flow.stage,
            UpdateStage::Downloading | UpdateStage::Ready
        ) {
            return;
        }
        let target = Target::current();
        let allow_unsigned = self.app.updates.settings.allow_unsigned;
        if let Some(reason) = self.download_block(&release) {
            self.app.platform.flow.stage = UpdateStage::Blocked(reason);
            return;
        }
        self.app.platform.flow.cancel = Arc::new(AtomicBool::new(false));
        self.app.platform.flow.progress = Arc::default();
        self.app.platform.flow.stage = UpdateStage::Downloading;
        let (progress, cancel) = (
            Arc::clone(&self.app.platform.flow.progress),
            Arc::clone(&self.app.platform.flow.cancel),
        );
        let data_dir = self.host.data_dir.clone();
        lumen_platform::crash::crumb("update", "download started");
        let version = release.version.to_string();
        lumen_platform::logging::event("info", "update_download_started", &[("version", &version)]);
        self.app.platform.flow.job = Some(Job::spawn(move || {
            lumen_platform::updater::prepare(
                &data_dir,
                &release,
                target,
                allow_unsigned,
                &cancel,
                &mut |p| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = p;
                    }
                },
            )
        }));
        let version = self
            .app
            .platform
            .flow
            .release
            .as_ref()
            .map(|r| r.version.to_string())
            .unwrap_or_default();
        self.platform_info("platform.update.downloading", &[("version", &version)]);
    }

    /// Cancel a running download; the partial file is kept so a later attempt resumes.
    pub fn cancel_update_download(&mut self) {
        self.app.platform.flow.cancel.store(true, Ordering::Relaxed);
    }

    /// True while a check or download job is in flight.
    pub(crate) fn platform_has_pending_jobs(&self) -> bool {
        self.app.platform.flow.job.is_some() || self.app.platform.flow.auto_job.is_some()
    }

    pub(crate) fn poll_update_jobs(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = &self.app.platform.flow.auto_job {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(result) => {
                    self.app.platform.flow.auto_job = None;
                    self.apply_check(result, true);
                    changed = true;
                }
                JobPoll::Lost => {
                    self.app.platform.flow.auto_job = None;
                    self.app.updates.status = UpdateStatus::Idle;
                    changed = true;
                }
            }
        }
        if let Some(job) = &self.app.platform.flow.job {
            match job.poll() {
                JobPoll::Pending => {
                    changed |= self.app.platform.flow.stage == UpdateStage::Downloading;
                }
                JobPoll::Done(result) => {
                    self.app.platform.flow.job = None;
                    self.finish_prepare(result);
                    changed = true;
                }
                JobPoll::Lost => {
                    self.app.platform.flow.job = None;
                    self.app.platform.flow.stage =
                        UpdateStage::Failed(lumen_i18n::tr("platform.update.download_lost"));
                    changed = true;
                }
            }
        }
        changed
    }

    fn finish_prepare(&mut self, result: Result<Prepared, lumen_platform::PlatformError>) {
        match result {
            Ok(prepared) => {
                let target = Target::current();
                let plan = install::plan(
                    &self.host.data_dir,
                    prepared.kind,
                    &prepared.staged,
                    &prepared.version,
                    &running(env!("CARGO_PKG_VERSION")),
                    target,
                );
                match plan {
                    Ok(plan) => {
                        let version = prepared.version.to_string();
                        self.app.platform.flow.prepared = Some((prepared, plan));
                        self.app.platform.flow.stage = UpdateStage::Ready;
                        self.platform_info("platform.update.ready", &[("version", &version)]);
                    }
                    Err(block) => {
                        self.app.platform.flow.stage = UpdateStage::Blocked(block_text(&block));
                    }
                }
            }
            Err(lumen_platform::PlatformError::Cancelled) => {
                self.app.platform.flow.stage = UpdateStage::None;
                self.platform_info("platform.update.cancelled", &[]);
            }
            Err(err) => {
                let text = err.to_string();
                self.platform_error("platform.update.failed", &[("reason", &text)]);
                self.app.platform.flow.stage = UpdateStage::Failed(text);
            }
        }
    }

    /// Run the install helper and close this window. Only on an explicit click, only for a
    /// verified, unpacked update, and not while agents are running.
    pub fn install_update(&mut self) {
        if self.app.platform.flow.stage != UpdateStage::Ready {
            return;
        }
        if self.active_agents() > 0 || self.busy() {
            lumen_platform::logging::event(
                "warn",
                "update_install_blocked",
                &[("reason", "busy_agents")],
            );
            self.platform_error("platform.update.busy_agents", &[]);
            return;
        }
        // Other windows share the same install folder; replacing it under them would break them.
        if crate::window_registry::live_windows(&self.host.data_dir)
            .iter()
            .filter(|window| window.pid != std::process::id())
            .count()
            > 0
        {
            self.platform_error("platform.update.other_windows", &[]);
            return;
        }
        let Some((prepared, plan)) = self.app.platform.flow.prepared.clone() else {
            return;
        };
        self.request_install(PendingInstall {
            plan,
            version: prepared.version.to_string(),
            rollback: false,
        });
    }

    /// Ask about unsaved work first: the helper must not start while quitting can be refused.
    fn request_install(&mut self, install: PendingInstall) {
        if self.allow_close() {
            self.run_install(install);
        } else {
            self.app.platform.flow.after_quit = Some(install);
        }
    }

    /// Start the helper and close the window. True when the helper started.
    pub(crate) fn run_install(&mut self, install: PendingInstall) -> bool {
        let PendingInstall {
            plan,
            version,
            rollback,
        } = install;
        let version = version.as_str();
        let target = Target::current();
        let started = install::write_helper(&plan, target).and_then(|()| {
            // Tests write the helper but never run it.
            if cfg!(test) {
                Ok(())
            } else {
                install::launch(&plan, target, std::process::id())
            }
        });
        match started {
            Ok(()) => {
                lumen_platform::crash::crumb("update", &format!("installing {version}"));
                lumen_platform::logging::event(
                    "info",
                    "update_install_launched",
                    &[
                        ("version", version),
                        ("rollback", if rollback { "true" } else { "false" }),
                    ],
                );
                self.app.platform.flow.stage = UpdateStage::Installing;
                self.save();
                // Quitting is settled, so neither the close nor the watchdog may be refused.
                self.approve_close();
                self.request_window_command(lumen_input::WindowCommand::Close);
                // Exit watchdog: if closing hangs, the helper cannot swap the bundle in. Force
                // the exit after 20 s (the helper itself waits up to 60 s).
                #[cfg(not(test))]
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    lumen_core::scratch::exit(0);
                });
                true
            }
            Err(err) => {
                let text = err.to_string();
                lumen_platform::logging::event(
                    "error",
                    "update_install_failed",
                    &[("version", version), ("reason", &text)],
                );
                self.platform_error("platform.update.failed", &[("reason", &text)]);
                self.app.platform.flow.stage = UpdateStage::Failed(text);
                false
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn queue_test_install(&mut self, plan: Plan) {
        let version = plan.to_version.clone();
        self.request_install(PendingInstall {
            plan,
            version,
            rollback: false,
        });
    }

    /// Swap the retained previous version back in and relaunch.
    pub fn rollback_update(&mut self) {
        let Some(version) = self.update_rollback_version() else {
            self.platform_error("platform.update.rollback_none", &[]);
            return;
        };
        if self.active_agents() > 0 || self.busy() {
            self.platform_error("platform.update.busy_agents", &[]);
            return;
        }
        match install::rollback_plan(
            &self.host.data_dir,
            &running(env!("CARGO_PKG_VERSION")),
            Target::current(),
            &version,
        ) {
            Ok(plan) => self.request_install(PendingInstall {
                plan,
                version,
                rollback: true,
            }),
            Err(block) => {
                let text = block_text(&block);
                self.app.platform.flow.stage = UpdateStage::Blocked(text);
            }
        }
    }

    /// Report what the previous install attempt did (called once at startup).
    pub(crate) fn report_install_outcome(&mut self) {
        let Some(outcome) = install::finish_pending(&self.host.data_dir, env!("CARGO_PKG_VERSION"))
        else {
            return;
        };
        let channel = self.app.updates.settings.channel.as_str();
        match outcome {
            install::Outcome::Applied { version } => {
                self.record_event(
                    "update_applied",
                    serde_json::json!({ "result": "applied", "channel": channel }),
                );
                self.platform_info("platform.update.applied", &[("version", &version)]);
            }
            install::Outcome::Failed { message } => {
                self.record_event(
                    "update_applied",
                    serde_json::json!({ "result": "failed", "channel": channel }),
                );
                self.platform_error("platform.update.apply_failed", &[("reason", &message)]);
            }
        }
    }

    /// Background check when the mode allows and the schedule says it is due.
    pub(crate) fn schedule_update_check(&mut self) -> bool {
        if self.host.headless || self.app.platform.flow.auto_job.is_some() {
            return false;
        }
        let mode = self.app.updates.settings.mode;
        let failures = self.app.platform.flow.failures;
        let now = lumen_core::timeutil::now_secs();
        if let Some(until) = self.app.updates.delayed_until {
            if now < until {
                return false;
            }
            // The delayed release is ready now: wake the check without waiting a full interval.
            self.app.updates.delayed_until = None;
            self.app.updates.settings.last_check = 0;
        }
        if !lumen_platform::updater::schedule::check_due(
            mode,
            now,
            self.app.updates.settings.last_check,
            failures,
        ) {
            return false;
        }
        // Count the attempt now so a failing feed backs off instead of retrying every tick.
        self.app.updates.settings.last_check = now;
        self.check_updates(true);
        true
    }
}
