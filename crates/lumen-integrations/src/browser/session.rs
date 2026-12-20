//! Connection lifecycle of a workspace browser: attach, detect a dropped
//! browser, relaunch it once and report the recovery honestly.

use crate::error::IntegrationsError;
use std::path::Path;

use super::cdp::CdpClient;
use super::launch::{endpoint_alive, launch as launch_browser};

/// What the bridge last knew about the browser connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserStatus {
    /// Connected to a live DevTools port.
    Connected { port: u16 },
    /// The previous browser had gone away; a new one answered on `port`.
    Recovered { port: u16, reason: String },
    /// The browser was lost and could not be reached.
    Disconnected { port: Option<u16>, reason: String },
    /// No browser has been launched or one could not be started.
    Unavailable { reason: String },
}

impl BrowserStatus {
    /// True only while a live port is attached.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. } | Self::Recovered { .. })
    }

    /// Port of the attached browser, when there is one.
    pub fn port(&self) -> Option<u16> {
        match self {
            Self::Connected { port } | Self::Recovered { port, .. } => Some(*port),
            Self::Disconnected { port, .. } => *port,
            Self::Unavailable { .. } => None,
        }
    }

    /// One line for the status bar and browser panel.
    pub fn describe(&self) -> String {
        match self {
            Self::Connected { port } => format!("Connected · DevTools port {port}"),
            Self::Recovered { port, reason } => {
                format!("Reconnected to a restarted browser on port {port} ({reason})")
            }
            Self::Disconnected { port, reason } => match port {
                Some(port) => format!("Browser disconnected (port {port}): {reason}"),
                None => format!("Browser disconnected: {reason}"),
            },
            Self::Unavailable { reason } => format!("Browser unavailable: {reason}"),
        }
    }
}

/// One attached connection plus what happened while attaching it.
#[derive(Debug)]
pub struct BrowserHandle {
    pub client: CdpClient,
    pub port: u16,
    pub status: BrowserStatus,
    /// The requested page target was gone and another page was attached instead.
    pub fell_back_to_other_page: bool,
}

fn attach_target(port: u16, target_id: &str) -> Result<CdpClient, IntegrationsError> {
    let mut client = CdpClient::connect_target(port, target_id)?;
    let _ = client.enable_observability();
    Ok(client)
}

fn attach_any(port: u16, url_hint: Option<&str>) -> Result<CdpClient, IntegrationsError> {
    let mut client = CdpClient::connect(port, url_hint)?;
    let _ = client.enable_observability();
    Ok(client)
}

fn attach(
    port: u16,
    target_id: Option<&str>,
    url_hint: Option<&str>,
) -> Result<(CdpClient, bool), IntegrationsError> {
    if let Some(target_id) = target_id {
        match attach_target(port, target_id) {
            Ok(client) => return Ok((client, false)),
            Err(target_err) => {
                if let Ok(client) = attach_any(port, url_hint) {
                    return Ok((client, true));
                }
                return Err(format!("page target {target_id} unavailable: {target_err}").into());
            }
        }
    }
    attach_any(port, url_hint).map(|client| (client, false))
}

/// Launch (or reuse) the workspace browser and attach to a page target.
///
/// A browser port that stopped answering is relaunched; if the browser cannot
/// be reached after that, the error names the failed recovery. `previous_port`
/// is the port the caller last had attached, if any.
fn connected_status(port: u16, previous_port: Option<u16>) -> BrowserStatus {
    match previous_port.filter(|previous| *previous != port) {
        Some(previous) => BrowserStatus::Recovered {
            port,
            reason: format!("port {previous} stopped answering"),
        },
        None => BrowserStatus::Connected { port },
    }
}

pub fn connect_session(
    workspace: &Path,
    data_dir: &Path,
    previous_port: Option<u16>,
    target_id: Option<&str>,
    url_hint: Option<&str>,
) -> Result<BrowserHandle, IntegrationsError> {
    let profile = launch_browser(workspace, data_dir, url_hint)?;
    let first = attach(profile.port, target_id, url_hint);
    if first.is_err() && endpoint_alive(profile.port) {
        return first
            .map_err(|err| format!("browser connection failed: {err}"))
            .map(|(client, fell_back)| BrowserHandle {
                client,
                port: profile.port,
                status: connected_status(profile.port, previous_port),
                fell_back_to_other_page: fell_back,
            })
            .map_err(IntegrationsError::from);
    }
    let (client, fell_back) = match first {
        Ok(attached) => attached,
        Err(_) => {
            // The browser vanished between launching and attaching: relaunch once.
            let relaunched = launch_browser(workspace, data_dir, url_hint)?;
            let (retry, fallback) = attach(relaunched.port, target_id, url_hint)
                .map_err(|err| format!("browser connection failed after restart: {err}"))?;
            return Ok(BrowserHandle {
                client: retry,
                port: relaunched.port,
                status: BrowserStatus::Recovered {
                    port: relaunched.port,
                    reason: "browser restarted after disconnect".to_owned(),
                },
                fell_back_to_other_page: fallback,
            });
        }
    };
    if !endpoint_alive(profile.port) {
        let relaunched = launch_browser(workspace, data_dir, url_hint)?;
        let (retry, fallback) = attach(relaunched.port, target_id, url_hint)
            .map_err(|err| format!("browser connection failed after restart: {err}"))?;
        return Ok(BrowserHandle {
            client: retry,
            port: relaunched.port,
            status: BrowserStatus::Recovered {
                port: relaunched.port,
                reason: "browser restarted after disconnect".to_owned(),
            },
            fell_back_to_other_page: fell_back || fallback,
        });
    }
    Ok(BrowserHandle {
        client,
        port: profile.port,
        status: connected_status(profile.port, previous_port),
        fell_back_to_other_page: fell_back,
    })
}
