//! Ports listening on connected hosts, for one-click forwarding from the Ports panel.

use serde_json::{Value, json};

use super::store::HostKey;
use super::{RemoteLink, RemoteStatus};
use crate::State;

/// One TCP port listening on a connected host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePort {
    pub port: u16,
    pub process: String,
    /// The process runs inside the open remote workspace.
    pub workspace: bool,
}

/// The listening ports of one connected host.
#[derive(Clone, Debug)]
pub struct RemoteHostPorts {
    /// Saved-host index.
    pub host: usize,
    pub label: String,
    /// Ports not forwarded yet.
    pub ports: Vec<RemotePort>,
}

fn parse_ports(reply: &Value) -> Vec<RemotePort> {
    reply
        .get("ports")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(RemotePort {
                port: u16::try_from(item.get("port")?.as_u64()?).ok()?,
                process: item
                    .get("process")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                workspace: item.get("workspace").and_then(Value::as_bool) == Some(true),
            })
        })
        .collect()
}

impl RemoteLink {
    /// The host's listening TCP ports.
    pub fn listening_ports(&mut self) -> Result<Vec<RemotePort>, String> {
        Ok(parse_ports(&self.call("ports", json!({}))?))
    }
}

impl State {
    /// Ask every connected host which ports listen.
    pub(crate) fn remote_refresh_ports(&mut self) {
        let connected: Vec<usize> = (0..self.remote_hosts().len())
            .filter(|index| {
                self.remote_session(*index).is_some_and(|session| {
                    session.status == RemoteStatus::Connected && session.shell
                })
            })
            .collect();
        for index in connected {
            let Some(host) = self.remote_hosts().get(index).map(HostKey::of) else {
                continue;
            };
            let workspace = self
                .remote_session(index)
                .and_then(|session| session.workspace.clone());
            let Some(connect) = self.remote_connect_for(index) else {
                continue;
            };
            if !self.can_spawn_task() {
                return;
            }
            self.spawn_task(
                "ssh",
                move || connect.open(workspace.as_deref())?.listening_ports(),
                // A host without the op (an older `lumen`) just lists nothing.
                move |state, result| {
                    if let Ok(ports) = result {
                        state.set_remote_ports(&host, ports);
                    }
                },
            );
        }
    }

    pub(crate) fn set_remote_ports(&mut self, host: &HostKey, ports: Vec<RemotePort>) {
        let Some(index) = self.remote_host_index(host) else {
            return;
        };
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            session.ports = ports;
        }
    }

    /// Detected ports of connected hosts that no forward carries yet, workspace ports first.
    #[must_use]
    pub fn remote_ports_view(&self) -> Vec<RemoteHostPorts> {
        self.remote_hosts()
            .iter()
            .enumerate()
            .filter_map(|(index, host)| {
                let session = self.remote_session(index)?;
                if session.status != RemoteStatus::Connected {
                    return None;
                }
                let key = HostKey::of(host);
                let mut ports: Vec<RemotePort> = session
                    .ports
                    .iter()
                    .filter(|port| {
                        !self.port_forwards().iter().any(|forward| {
                            forward.host_key == key && forward.remote_port == port.port
                        })
                    })
                    .cloned()
                    .collect();
                ports.sort_by_key(|port| (!port.workspace, port.port));
                (!ports.is_empty()).then(|| RemoteHostPorts {
                    host: index,
                    label: host.label.clone(),
                    ports,
                })
            })
            .collect()
    }

    /// Scene and test hook: the ports a connected host reported.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_remote_ports(&mut self, index: usize, ports: Vec<RemotePort>) {
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            session.ports = ports;
        }
    }
}
