//! Glue between `lumen-platform` and [`State`]: the update flow (download, ready, install,
//! rollback), telemetry consent and the local log, the crash dialog's actions, and the IPC
//! endpoint the CLI and MCP server talk to. The services themselves are in `lumen-platform`;
//! this module owns the live instances and drives them from `State::tick`.

mod crash_dialog;
mod ipc_calls;
mod telemetry_glue;
mod update_flow;

use std::path::Path;

pub use self::crash_dialog::CrashDialog;
pub use self::telemetry_glue::TelemetryPane;
pub use self::update_flow::{UpdatePill, UpdateStage};
pub(crate) use self::update_flow::UpdateFlow;

use lumen_platform::crash;
use lumen_platform::ipc::Server;
use lumen_platform::telemetry::Telemetry;

use crate::State;
use crate::status::StatusMessage;

/// How often the platform services are looked at from the tick.
const TICK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

pub(crate) struct PlatformState {
    pub(crate) ipc: Option<Server>,
    pub(crate) telemetry: Telemetry,
    pub(crate) flow: UpdateFlow,
    pub(crate) crash_store: crash::Store,
    pub(crate) crash_dialog: Option<CrashDialog>,
    pub(crate) consent_open: bool,
    pub(crate) telemetry_viewer_open: bool,
    last_tick: Option<std::time::Instant>,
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
            telemetry: Telemetry::open(data_dir),
            flow: UpdateFlow::default(),
            crash_store: crash::Store::new(data_dir),
            crash_dialog: None,
            consent_open: false,
            telemetry_viewer_open: false,
            last_tick: None,
        }
    }
}

impl State {
    /// Start the services only the desktop app runs: the IPC endpoint, the crash report check,
    /// the previous install's outcome and, on a first run, the telemetry consent dialog.
    pub(crate) fn start_platform_services(&mut self, with_ipc: bool) {
        self.report_install_outcome();
        self.load_crash_dialog();
        if with_ipc && std::env::var_os("LUMEN_NO_IPC").is_none() {
            self.platform.ipc =
                Server::start(&self.data_dir, env!("CARGO_PKG_VERSION")).ok();
        }
        let env_blocked = !self.platform.telemetry.effective().enabled()
            && self.platform.telemetry.asked();
        self.platform.consent_open = !self.platform.telemetry.asked()
            && !env_blocked
            && self.platform.telemetry.view().effective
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

    /// Per-tick work: forwarded IPC calls, the update download job, scheduled checks and the
    /// telemetry flush. Cheap when idle; looks at its inputs at most every 100 ms.
    pub(crate) fn platform_tick(&mut self) -> bool {
        let now = std::time::Instant::now();
        if self
            .platform
            .last_tick
            .is_some_and(|last| now.duration_since(last) < TICK_EVERY)
        {
            return false;
        }
        self.platform.last_tick = Some(now);
        let mut changed = self.poll_update_jobs();
        changed |= self.serve_ipc_calls();
        changed |= self.schedule_update_check();
        changed
    }

    /// Set the status line to an info message.
    pub(crate) fn platform_info(&mut self, id: &str, args: &[(&str, &str)]) {
        let args: Vec<(&str, crate::i18n::Arg<'_>)> = args
            .iter()
            .map(|(name, value)| (*name, crate::i18n::Arg::Str(value)))
            .collect();
        self.status = StatusMessage::info(if args.is_empty() {
            crate::i18n::tr(id)
        } else {
            crate::i18n::tr_args(id, &args)
        });
    }

    /// Set the status line to an error message.
    pub(crate) fn platform_error(&mut self, id: &str, args: &[(&str, &str)]) {
        let args: Vec<(&str, crate::i18n::Arg<'_>)> = args
            .iter()
            .map(|(name, value)| (*name, crate::i18n::Arg::Str(value)))
            .collect();
        self.status = StatusMessage::error(if args.is_empty() {
            crate::i18n::tr(id)
        } else {
            crate::i18n::tr_args(id, &args)
        });
    }

    /// Where the local control endpoint listens, for the settings pane; `None` when it is off.
    #[must_use]
    pub fn ipc_endpoint_label(&self) -> Option<String> {
        use lumen_platform::ipc::endpoint::Transport;
        let server = self.platform.ipc.as_ref()?;
        Some(match &server.endpoint().transport {
            #[cfg(unix)]
            Transport::Unix(path) => path.display().to_string(),
            Transport::Tcp(addr) => addr.to_string(),
        })
    }

    /// Replace the master IPC token (clients holding the old one are locked out).
    pub fn rotate_ipc_token(&mut self) {
        let ok = self.platform.ipc.as_ref().is_some_and(|server| server.tokens().rotate_master().is_ok());
        if ok {
            self.platform_info("platform.ipc.rotated", &[]);
        } else {
            self.platform_error("platform.ipc.unavailable", &[]);
        }
    }
}

#[cfg(test)]
mod tests;
