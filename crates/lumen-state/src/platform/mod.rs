//! Glue between `lumen-platform` and [`State`]: the update flow (download, ready, install,
//! rollback), telemetry consent and the local log, the crash dialog's actions, and the IPC
//! endpoint the CLI and MCP server talk to. The services themselves are in `lumen-platform`;
//! this module owns the live instances and drives them from `State::tick`.

mod crash_dialog;
mod ipc_calls;
mod orchestration_calls;
mod telemetry_glue;
mod update_flow;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use self::crash_dialog::CrashDialog;
pub use self::telemetry_glue::TelemetryPane;
pub(crate) use self::update_flow::UpdateFlow;
pub use self::update_flow::{UpdatePill, UpdateStage};

use lumen_platform::crash;
use lumen_platform::ipc::Server;
use lumen_platform::telemetry::Telemetry;

use crate::State;
use crate::status::StatusMessage;

/// Height of the sidebar row that holds the update pill (36 px: 28 px pill and 8 px below).
pub const PILL_ROW_H: f32 = 36.0;

/// True when the process was started for a snapshot, tree dump, script, a11y dump or `--help`.
pub(crate) fn launched_headless() -> bool {
    std::env::args().any(|arg| {
        matches!(
            arg.as_str(),
            "--snap" | "--tree" | "--script" | "--a11y" | "--scene" | "--help" | "-h"
        )
    })
}

/// How often the platform services are looked at from the tick.
const TICK_EVERY: Duration = Duration::from_millis(100);

pub(crate) struct PlatformState {
    pub(crate) ipc: Option<Server>,
    /// Forwarded calls their workers have not finished.
    pub(crate) ipc_workers: Vec<lumen_core::jobs::Job<ipc_calls::Served>>,
    pub(crate) telemetry: Telemetry,
    pub(crate) flow: UpdateFlow,
    pub(crate) crash_store: crash::Store,
    pub(crate) crash_dialog: Option<CrashDialog>,
    pub(crate) consent_open: bool,
    pub(crate) telemetry_viewer_open: bool,
    last_tick: Option<Instant>,
    last_telemetry_flush: Option<Instant>,
    telemetry_flush_running: Arc<AtomicBool>,
    pub(crate) features_seen: std::collections::HashSet<&'static str>,
    /// Marks a live desktop session; dropped on a clean shutdown so the crash store knows the
    /// next start is not recovering from a fatal signal.
    pub(crate) session_guard: Option<crash::signal::SessionGuard>,
}

impl std::fmt::Debug for PlatformState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlatformState").finish_non_exhaustive()
    }
}

impl PlatformState {
    /// Let the next tick run immediately (tests poll faster than the 100 ms throttle).
    #[cfg(test)]
    pub(crate) fn last_tick_reset(&mut self) {
        self.last_tick = None;
    }

    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            ipc: None,
            ipc_workers: Vec::new(),
            telemetry: Telemetry::open(data_dir),
            flow: UpdateFlow::default(),
            crash_store: crash::Store::new(data_dir),
            crash_dialog: None,
            consent_open: false,
            telemetry_viewer_open: false,
            last_tick: None,
            last_telemetry_flush: None,
            telemetry_flush_running: Arc::new(AtomicBool::new(false)),
            features_seen: std::collections::HashSet::new(),
            session_guard: None,
        }
    }
}

impl State {
    /// Start the services only the desktop app runs: the IPC endpoint, the crash report check,
    /// the previous install's outcome and, on a first run, the telemetry consent dialog.
    pub(crate) fn start_platform_services(&mut self, with_ipc: bool) {
        lumen_platform::logging::init(&self.host.data_dir);
        lumen_platform::logging::startup_mark("platform_services");
        if with_ipc && self.app.platform.session_guard.is_none() {
            self.app.platform.session_guard =
                Some(crash::signal::begin_session(&self.host.data_dir));
        }
        lumen_platform::logging::event(
            "info",
            "platform_start",
            &[("ipc", if with_ipc { "on" } else { "off" })],
        );
        self.report_install_outcome();
        self.orchestration_find_unresumed();
        self.load_crash_dialog();
        if with_ipc && lumen_common::proc::login_env::var_os("LUMEN_NO_IPC").is_none() {
            self.app.platform.ipc =
                Server::start(&self.host.data_dir, env!("CARGO_PKG_VERSION")).ok();
            lumen_platform::logging::startup_mark("ipc_started");
        }
        let env_blocked = !self.app.platform.telemetry.effective().enabled()
            && self.app.platform.telemetry.asked();
        self.app.platform.consent_open = !self.app.platform.telemetry.asked()
            && !env_blocked
            && self.app.platform.telemetry.view().effective
                == lumen_platform::telemetry::Effective::Disabled(
                    lumen_platform::telemetry::Disabled::NotAsked,
                );
        self.record_event(
            "app_opened",
            serde_json::json!({
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            }),
        );
        crash::crumb("app", "started");
    }

    /// Start the local control endpoint for a headless daemon (`lumen serve`) so the companion
    /// terminal mirror and CLI can drive the same state. Desktop-only services (crash guard,
    /// install record, consent dialog) are not started here.
    pub fn start_headless_control_endpoint(&mut self) {
        if self.app.platform.ipc.is_none()
            && lumen_common::proc::login_env::var_os("LUMEN_NO_IPC").is_none()
        {
            self.app.platform.ipc =
                Server::start(&self.host.data_dir, env!("CARGO_PKG_VERSION")).ok();
        }
    }

    /// Per-tick work: forwarded IPC calls, the update download job, scheduled checks and the
    /// telemetry flush. Cheap when idle; looks at its inputs at most every 100 ms.
    pub(crate) fn platform_tick(&mut self) -> bool {
        let now = Instant::now();
        if self
            .app
            .platform
            .last_tick
            .is_some_and(|last| now.duration_since(last) < TICK_EVERY)
        {
            return false;
        }
        self.app.platform.last_tick = Some(now);
        let mut changed = self.poll_update_jobs();
        changed |= self.serve_ipc_calls();
        changed |= self.schedule_update_check();
        self.flush_telemetry_in_background();
        if changed && let Some(server) = &self.app.platform.ipc {
            server.publish("status", self.status_json());
        }
        changed
    }

    /// Upload queued telemetry on a worker thread at most once a minute, so a slow endpoint
    /// never blocks a frame. No-op without consent, endpoint or queued events.
    fn flush_telemetry_in_background(&mut self) {
        const FLUSH_EVERY: Duration = Duration::from_secs(60);
        let due = self
            .app
            .platform
            .last_telemetry_flush
            .is_none_or(|last| last.elapsed() >= FLUSH_EVERY);
        if !due
            || self
                .app
                .platform
                .telemetry_flush_running
                .load(Ordering::Relaxed)
        {
            return;
        }
        let view = self.app.platform.telemetry.view();
        if !view.effective.enabled() || view.endpoint.is_empty() || view.queued == 0 {
            // Nothing to send: avoid waking the worker every tick for an empty outbox.
            self.app.platform.last_telemetry_flush = Some(Instant::now());
            return;
        }
        self.app.platform.last_telemetry_flush = Some(Instant::now());
        let running = Arc::clone(&self.app.platform.telemetry_flush_running);
        if running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let data_dir = self.host.data_dir.clone();
        std::thread::spawn(lumen_i18n::inherit(move || {
            let _ = lumen_platform::telemetry::flush_dir(&data_dir);
            running.store(false, Ordering::SeqCst);
        }));
    }

    /// Set the status line to an info message.
    pub(crate) fn platform_info(&mut self, id: &str, args: &[(&str, &str)]) {
        let args: Vec<(&str, lumen_i18n::Arg<'_>)> = args
            .iter()
            .map(|(name, value)| (*name, lumen_i18n::Arg::Str(value)))
            .collect();
        self.status = StatusMessage::info(if args.is_empty() {
            lumen_i18n::tr(id)
        } else {
            lumen_i18n::tr_args(id, &args)
        });
    }

    /// Set the status line to an error message.
    pub(crate) fn platform_error(&mut self, id: &str, args: &[(&str, &str)]) {
        let args: Vec<(&str, lumen_i18n::Arg<'_>)> = args
            .iter()
            .map(|(name, value)| (*name, lumen_i18n::Arg::Str(value)))
            .collect();
        self.status = StatusMessage::error(if args.is_empty() {
            lumen_i18n::tr(id)
        } else {
            lumen_i18n::tr_args(id, &args)
        });
    }

    /// Tell the user a store could not be written, so a full disk never loses changes silently.
    pub(crate) fn report_save<T, E: std::fmt::Display>(&mut self, result: Result<T, E>) {
        if let Err(err) = result {
            self.platform_error(
                "platform_cli.state.save_failed",
                &[("reason", &err.to_string())],
            );
        }
    }

    /// Where the local control endpoint listens, for the settings pane; `None` when it is off.
    #[must_use]
    pub fn ipc_endpoint_label(&self) -> Option<String> {
        use lumen_platform::ipc::endpoint::Transport;
        let server = self.app.platform.ipc.as_ref()?;
        Some(match &server.endpoint().transport {
            #[cfg(unix)]
            Transport::Unix(path) => path.display().to_string(),
            Transport::Tcp(addr) => addr.to_string(),
        })
    }

    /// Replace the master IPC token (clients holding the old one are locked out).
    pub fn rotate_ipc_token(&mut self) {
        let ok = self
            .app
            .platform
            .ipc
            .as_ref()
            .is_some_and(|server| server.tokens().rotate_master().is_ok());
        if ok {
            self.platform_info("platform.ipc.rotated", &[]);
        } else {
            self.platform_error("platform.ipc.unavailable", &[]);
        }
    }
}

#[cfg(test)]
mod tests;

impl State {
    /// True while a platform dialog (the telemetry consent card or the event viewer) is up.
    pub(crate) fn platform_modal_open(&self) -> bool {
        self.consent_dialog_open() || self.app.platform.telemetry_viewer_open
    }

    /// Keys while a platform dialog is open. Enter and Escape on the consent card mean "No
    /// thanks": consent is never given by a stray key press.
    pub(crate) fn platform_modal_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        if self.consent_dialog_open() {
            if matches!(key, KeyInput::Escape | KeyInput::Enter) {
                self.set_telemetry_choice(false);
            }
            return true;
        }
        if self.app.platform.telemetry_viewer_open
            && matches!(key, KeyInput::Escape | KeyInput::Enter)
        {
            self.set_telemetry_viewer(false);
        }
        true
    }

    // ---- scenes ----

    pub(crate) fn scene_telemetry_consent(&mut self) {
        self.close_other_modals();
        self.app.platform.consent_open = true;
        self.onboarding_skip();
    }

    pub(crate) fn scene_telemetry_log(&mut self) {
        self.close_other_modals();
        let dir = self.host.data_dir.join("telemetry-scene");
        let mut telemetry =
            Telemetry::open_with_env(&dir, lumen_platform::telemetry::Env::default());
        let _ = telemetry.set_choice(lumen_platform::telemetry::Choice::OptedIn, 1_800_000_000);
        for (name, props) in [
            (
                "app_opened",
                serde_json::json!({"version": "0.1.0", "os": "macos", "arch": "aarch64"}),
            ),
            ("feature_used", serde_json::json!({"feature": "terminal"})),
            (
                "agent_run_finished",
                serde_json::json!({"backend": "native", "outcome": "completed"}),
            ),
            (
                "update_check",
                serde_json::json!({"outcome": "up_to_date", "channel": "stable"}),
            ),
        ] {
            let _ = telemetry.record(
                name,
                props.as_object().cloned().unwrap_or_default(),
                1_800_000_000,
            );
        }
        self.app.platform.telemetry = telemetry;
        self.app.platform.telemetry_viewer_open = true;
    }

    pub(crate) fn scene_update_ready(&mut self) {
        self.scene_update_release("0.2.0", UpdateStage::Ready);
    }

    pub(crate) fn scene_update_downloading(&mut self) {
        self.scene_update_release("0.2.0", UpdateStage::Downloading);
        if let Ok(mut progress) = self.app.platform.flow.progress_slot().lock() {
            *progress = lumen_platform::updater::Progress {
                received: 42,
                total: Some(100),
            };
        }
    }

    pub(crate) fn scene_update_pill(&mut self) {
        self.scene_update_release("0.2.0", UpdateStage::None);
    }

    fn scene_update_release(&mut self, version: &str, stage: UpdateStage) {
        use lumen_platform::updater::{Assurance, Release};
        self.app.updates.status = crate::UpdateStatus::Available {
            current: env!("CARGO_PKG_VERSION").to_owned(),
            latest: version.to_owned(),
            url: "https://github.com/Neo1228/Lumen/releases/tag/v0.2.0".to_owned(),
        };
        self.app.platform.flow.release = Some(Release {
            version: lumen_platform::version::Version::parse(version).unwrap_or_else(|_| lumen_platform::version::Version { major: 0, minor: 2, patch: 0, pre: Vec::new() }),
            prerelease: false,
            notes: "- Faster workspace switching\n- Signed in-app updates with rollback\n- Fixes a crash when closing the last window".to_owned(),
            page_url: "https://github.com/Neo1228/Lumen/releases/tag/v0.2.0".to_owned(),
            published: None,
            min_os: Vec::new(),
            artifacts: Vec::new(),
            assurance: Assurance::Signed,
        });
        self.app.platform.flow.stage = stage;
        self.open_update_dialog();
    }

    pub(crate) fn scene_crash_dialog(&mut self) {
        self.close_other_modals();
        let report = crash::Report::new(
            "index out of bounds: the len is 3 but the index is 7",
            "crates/lumen-editor/src/buffer.rs:214:9",
            "main",
            "0: lumen_editor::buffer::Buffer::line\n1: lumen_state::editor::render\n2: lumen::main",
            vec![crash::Crumb {
                time: 1_800_000_000,
                category: "app".to_owned(),
                message: "opened settings".to_owned(),
            }],
            1_800_000_000,
        );
        self.app.crash_report = Some(crate::crash::CrashReport {
            message: report.message.clone(),
            location: report.location.clone(),
            thread: report.thread.clone(),
            version: report.version.clone(),
            time: report.time,
        });
        self.app.platform.crash_dialog = Some(CrashDialog {
            report,
            note: String::new(),
            last_error: None,
        });
    }
}
