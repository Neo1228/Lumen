//! The ports panel: listening TCP ports owned by processes that run in the app's workspaces,
//! scanned on a worker, listed in a popover and summarised by a status-bar segment.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_input::KeyInput;
use lumen_workspace::ports::{self, WorkspacePort};

use super::dialog::NavOverlay;
use crate::State;

/// How often the scan repeats while the window is focused and the ports keep changing.
const PORT_INTERVAL: Duration = Duration::from_secs(6);
/// Scan interval once two scans in a row found the same ports.
const PORT_QUIET_INTERVAL: Duration = Duration::from_secs(30);
/// Identical scans in a row before the scan slows to [`PORT_QUIET_INTERVAL`].
const PORT_QUIET_AFTER: u8 = 2;

/// A listening port as the panel draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortView {
    pub port: u16,
    pub pid: u32,
    pub process: String,
    pub address: String,
    /// Directory name of the workspace the process runs in.
    pub workspace: String,
    /// The port belongs to the workspace the app is in.
    pub current: bool,
}

#[derive(Debug, Default)]
pub(crate) struct PortsState {
    found: Vec<WorkspacePort>,
    job: Option<Job<Vec<WorkspacePort>>>,
    last: Option<Instant>,
    /// Scans in a row that found what the one before found.
    unchanged: u8,
    refresh: bool,
    cursor: usize,
}

impl PortsState {
    /// Scenes: forget a scan in flight so it cannot replace seeded data.
    pub(super) fn abandon_scan(&mut self) {
        self.job = None;
        self.refresh = false;
    }
}

impl State {
    /// Workspaces whose processes count: the one the app is in and every listed worktree.
    fn port_workspaces(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.ws.cwd.clone()];
        paths.extend(
            self.ws
                .nav
                .list
                .repos
                .iter()
                .flat_map(|repo| repo.items.iter().map(|item| item.entry.path.clone())),
        );
        paths.sort();
        paths.dedup();
        paths
    }

    pub(super) fn poll_ports(&mut self) -> bool {
        let mut changed = self.sync_port_forwards();
        if let Some(job) = self.ws.nav.ports.job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.ports.job = Some(job),
                JobPoll::Done(found) => {
                    changed = found != self.ws.nav.ports.found;
                    self.ws.nav.ports.unchanged = if changed {
                        0
                    } else {
                        self.ws.nav.ports.unchanged.saturating_add(1)
                    };
                    self.ws.nav.ports.found = found;
                    let last = self.ws.nav.ports.found.len().saturating_sub(1);
                    self.ws.nav.ports.cursor = self.ws.nav.ports.cursor.min(last);
                }
                JobPoll::Lost => {}
            }
        }
        // An unfocused window is not scanned (`lsof` walks every socket on the machine); the
        // first scan after focus returns is due at once.
        let interval = if self.ws.nav.ports.unchanged >= PORT_QUIET_AFTER {
            PORT_QUIET_INTERVAL
        } else {
            PORT_INTERVAL
        };
        let due = self.ws.nav.ports.refresh
            || (self.window_focused()
                && self
                    .ws
                    .nav
                    .ports
                    .last
                    .is_none_or(|at| at.elapsed() >= interval));
        if self.ws.nav.live && self.ws.nav.ports.job.is_none() && due {
            let workspaces = self.port_workspaces();
            self.ws.nav.ports.refresh = false;
            self.ws.nav.ports.last = Some(Instant::now());
            self.ws.nav.ports.job = Some(Job::spawn(crate::i18n::inherit(move || {
                ports::scan(&workspaces)
            })));
        }
        changed
    }

    pub(super) fn ports_pending(&self) -> bool {
        self.ws.nav.ports.job.is_some()
    }

    /// Ports to list, workspace of the app first.
    pub fn ports_view(&self) -> Vec<PortView> {
        let current_ws = self.ws.cwd.as_path();
        let mut rows: Vec<PortView> = self
            .ws
            .nav
            .ports
            .found
            .iter()
            .map(|entry| PortView {
                port: entry.listener.port,
                pid: entry.listener.pid,
                process: entry.listener.process.clone(),
                address: entry.listener.address.clone(),
                workspace: dir_name(&entry.workspace),
                current: current_ws.starts_with(&entry.workspace),
            })
            .collect();
        rows.sort_by_key(|row| (!row.current, row.port));
        rows
    }

    /// Number of listening ports (the status-bar segment's number).
    pub fn port_count(&self) -> usize {
        self.ws.nav.ports.found.len()
    }

    /// The highlighted row of the panel.
    pub fn ports_cursor(&self) -> usize {
        self.ws.nav.ports.cursor
    }

    pub fn toggle_ports_panel(&mut self) {
        if self.ws.nav.overlay == NavOverlay::Ports {
            self.close_nav_overlay();
        } else {
            self.ws.nav.ports.refresh = true;
            self.ws.nav.ports.cursor = 0;
            self.ports_dialog_close();
            self.ws.nav.overlay = NavOverlay::Ports;
            self.remote_refresh_ports();
        }
    }

    /// Scan again now.
    pub fn refresh_ports(&mut self) {
        self.ws.nav.ports.refresh = true;
        self.remote_refresh_ports();
    }

    /// Terminate the process listening on `port` (its workspace scan row) and rescan.
    pub fn kill_port(&mut self, port: u16) {
        // Scenes and hermetic tests hold synthetic pids: never signal the live host from them.
        if !self.ws.nav.live {
            return;
        }
        let Some(pid) = self
            .ws
            .nav
            .ports
            .found
            .iter()
            .find(|entry| entry.listener.port == port)
            .map(|entry| entry.listener.pid)
        else {
            return;
        };
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let status = lumen_common::proc::command("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        self.ws.nav.ports.refresh = true;
        self.status = if status.is_ok_and(|out| out.success()) {
            crate::status::StatusMessage::info(crate::i18n::tr_args(
                "shell.popovers.port_killed",
                &[("port", crate::i18n::Arg::Str(&port.to_string()))],
            ))
        } else {
            crate::status::StatusMessage::error(crate::i18n::tr_args(
                "shell.popovers.port_kill_failed",
                &[("port", crate::i18n::Arg::Str(&port.to_string()))],
            ))
        };
    }

    /// Open `http://localhost:<port>` in the browser.
    pub fn open_port(&mut self, port: u16) {
        self.open_local_url(&format!("http://localhost:{port}"));
    }

    pub(super) fn ports_key(&mut self, key: &KeyInput) {
        let rows = self.ports_view();
        // A dialog over the list owns the keys: Escape closes it, the rest is typed into it.
        if self.ports_dialog().is_some() {
            match key {
                KeyInput::Escape => {
                    self.ports_dialog_close();
                }
                KeyInput::Enter => self.ports_forward_submit(),
                _ => {}
            }
            return;
        }
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Up => self.ws.nav.ports.cursor = self.ws.nav.ports.cursor.saturating_sub(1),
            KeyInput::Down => {
                self.ws.nav.ports.cursor =
                    (self.ws.nav.ports.cursor + 1).min(rows.len().saturating_sub(1));
            }
            KeyInput::Enter => {
                if let Some(row) = rows.get(self.ws.nav.ports.cursor) {
                    self.open_port(row.port);
                }
            }
            KeyInput::Text(text) if text == "r" => self.refresh_ports(),
            KeyInput::Text(text) if text == "k" => {
                if let Some(row) = rows.get(self.ws.nav.ports.cursor) {
                    self.kill_port(row.port);
                }
            }
            _ => {}
        }
    }

    /// Replace the scanned ports (scenes and tests; a live scan overwrites them).
    pub(crate) fn seed_ports(&mut self, found: Vec<(u16, u32, &str, &Path)>) {
        self.ws.nav.ports.found = found
            .into_iter()
            .map(|(port, pid, process, workspace)| WorkspacePort {
                listener: ports::Listener {
                    port,
                    pid,
                    process: process.to_owned(),
                    address: "127.0.0.1".to_owned(),
                },
                workspace: workspace.to_path_buf(),
            })
            .collect();
    }
}

fn dir_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
