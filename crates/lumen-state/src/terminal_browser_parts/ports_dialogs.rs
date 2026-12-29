//! The Ports panel dialogs: port details and SSH port forwards (`ssh -N -L`).
//!
//! The dialog is part of the Ports overlay (`NavOverlay::Ports`): the view draws it instead of
//! the list and Escape closes it before the overlay. Forwards are child `ssh` processes that die
//! with their entry, so nothing outlives the app.

use std::io::Read;
use std::net::TcpListener;
use std::process::{Child, Stdio};

use crate::PortView;
use crate::State;
use crate::remote_hosts::{HostKey, SavedForward};
use crate::settings::RemoteHost;
use crate::status::StatusMessage;

/// Field of the forward form, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForwardField {
    RemotePort,
    LocalPort,
    RemoteHost,
    Label,
}

/// Why the form could not be submitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardError {
    RemotePortRange,
    LocalPortRange,
    PortInUse(u16),
    Privileged(u16),
    NoHost,
    /// The remote host has characters `ssh -L` would misread.
    BadHost,
    /// `ssh` could not start or exited at once; carries its message.
    Failed(String),
}

/// The add/edit form of the forward dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardForm {
    pub remote_port: String,
    pub local_port: String,
    pub remote_host: String,
    pub label: String,
    pub error: Option<ForwardError>,
    /// The forward being edited, when this is an edit.
    pub editing: Option<u32>,
    /// The SSH host chosen to carry it; `None` takes a connected one, else the first saved.
    pub host: Option<HostKey>,
}

impl ForwardForm {
    fn new(remote_port: Option<u16>) -> Self {
        Self {
            remote_port: remote_port.map(|port| port.to_string()).unwrap_or_default(),
            local_port: remote_port
                .map(|port| safe_local_port(port).to_string())
                .unwrap_or_default(),
            remote_host: "localhost".to_owned(),
            label: String::new(),
            error: None,
            editing: None,
            host: None,
        }
    }
}

/// What the Ports overlay shows instead of its list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortsDialog {
    Details(PortView),
    Forward(ForwardForm),
}

/// A running `ssh -N -L` forward.
#[derive(Debug)]
pub struct PortForward {
    pub id: u32,
    /// Label of the SSH host that carries it.
    pub host: String,
    pub host_key: HostKey,
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    pub label: String,
    child: Child,
    stderr: Option<std::thread::JoinHandle<String>>,
}

impl PortForward {
    /// `http://localhost:<local>` of the forwarded service.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.local_port)
    }
}

impl Drop for PortForward {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read all of `pipe` so `ssh` never blocks on a full buffer; keeps the last [`STDERR_TAIL`]
/// bytes for the message shown when the forward ends.
fn drain_stderr(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut chunk = [0_u8; 1024];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    tail.extend_from_slice(&chunk[..read]);
                    let excess = tail.len().saturating_sub(STDERR_TAIL);
                    tail.drain(..excess);
                }
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    })
}

const STDERR_TAIL: usize = 2048;

/// Fields this owner keeps for the Ports panel.
#[derive(Debug, Default)]
pub(crate) struct PortsExt {
    pub(crate) dialog: Option<PortsDialog>,
    pub(crate) forwards: Vec<PortForward>,
    next_id: u32,
}

/// Privileged remote ports map above 1024 so a local bind needs no root.
#[must_use]
pub fn safe_local_port(remote: u16) -> u16 {
    if remote < 1024 {
        remote.saturating_add(10_000)
    } else {
        remote
    }
}

fn digits_only(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).take(5).collect()
}

/// The validated `(remote port, local port, remote host)` of a form.
pub fn parse_forward(form: &ForwardForm) -> Result<(u16, u16, String), ForwardError> {
    let remote = form
        .remote_port
        .parse::<u16>()
        .ok()
        .filter(|port| *port >= 1)
        .ok_or(ForwardError::RemotePortRange)?;
    let local = if form.local_port.is_empty() {
        remote
    } else {
        form.local_port
            .parse::<u16>()
            .ok()
            .filter(|port| *port >= 1)
            .ok_or(ForwardError::LocalPortRange)?
    };
    let host = form.remote_host.trim();
    let host = if host.is_empty() { "localhost" } else { host };
    Ok((remote, local, host.to_owned()))
}

/// The `-L` spec; a remote host with spaces, colons or a leading dash is refused by the caller.
fn forward_spec(local: u16, remote_host: &str, remote: u16) -> String {
    format!("127.0.0.1:{local}:{remote_host}:{remote}")
}

/// Hosts accepted in the form: names, IPv4 and nothing that ssh could read as an option or a spec.
fn host_is_plain(host: &str) -> bool {
    !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn bind_error(port: u16) -> Option<ForwardError> {
    match TcpListener::bind(("127.0.0.1", port)) {
        Ok(_) => None,
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            Some(ForwardError::Privileged(port))
        }
        Err(_) => Some(ForwardError::PortInUse(port)),
    }
}

impl State {
    /// The dialog the Ports overlay shows, if any.
    #[must_use]
    pub fn ports_dialog(&self) -> Option<&PortsDialog> {
        self.parts.terminal_browser.ports.dialog.as_ref()
    }

    /// Forwards in start order.
    #[must_use]
    pub fn port_forwards(&self) -> &[PortForward] {
        &self.parts.terminal_browser.ports.forwards
    }

    /// Label of the SSH host the open forward form goes through.
    #[must_use]
    pub fn ports_forward_host(&self) -> Option<String> {
        let chosen = match self.ports_dialog() {
            Some(PortsDialog::Forward(form)) => form.host.clone(),
            _ => None,
        };
        self.forward_target(chosen.as_ref()).map(|host| host.label)
    }

    /// Saved hosts that can carry a forward; the built-in server cannot.
    fn forward_hosts(&self) -> Vec<(usize, RemoteHost)> {
        let ui = &self.app.settings_ui.remote;
        self.remote_hosts()
            .iter()
            .enumerate()
            .filter(|(index, _)| ui.session(*index).is_none_or(|session| session.shell))
            .map(|(index, host)| (index, host.clone()))
            .collect()
    }

    /// Whether the form has another host to choose.
    #[must_use]
    pub fn ports_forward_has_choice(&self) -> bool {
        self.forward_hosts().len() > 1
    }

    /// Move the open form to the next host that can forward.
    pub fn ports_forward_next_host(&mut self) {
        let hosts = self.forward_hosts();
        let Some(PortsDialog::Forward(form)) = self.parts.terminal_browser.ports.dialog.clone()
        else {
            return;
        };
        let current = self
            .forward_target(form.host.as_ref())
            .map(|host| HostKey::of(&host));
        let at = hosts
            .iter()
            .position(|(_, host)| Some(HostKey::of(host)) == current)
            .map_or(0, |at| (at + 1) % hosts.len().max(1));
        let next = hosts.get(at).map(|(_, host)| HostKey::of(host));
        if let Some(PortsDialog::Forward(open)) = self.parts.terminal_browser.ports.dialog.as_mut()
        {
            open.host = next;
            open.error = None;
        }
    }

    /// The saved host a new forward goes through: `chosen`, else a connected one, else the
    /// first saved.
    fn forward_target(&self, chosen: Option<&HostKey>) -> Option<RemoteHost> {
        let hosts = self.forward_hosts();
        let ui = &self.app.settings_ui.remote;
        if let Some(chosen) = chosen {
            return hosts
                .into_iter()
                .map(|(_, host)| host)
                .find(|host| HostKey::of(host) == *chosen);
        }
        hosts
            .iter()
            .find(|(index, _)| {
                ui.session(*index)
                    .is_some_and(|session| session.status == crate::RemoteStatus::Connected)
            })
            .or_else(|| hosts.first())
            .map(|(_, host)| host.clone())
    }

    /// Open the details dialog of the listening `port`.
    pub fn ports_show_details(&mut self, port: u16) {
        if let Some(view) = self.ports_view().into_iter().find(|row| row.port == port) {
            self.parts.terminal_browser.ports.dialog = Some(PortsDialog::Details(view));
        }
    }

    /// Open the forward dialog, pre-filled with `remote_port` when known.
    pub fn ports_open_forward(&mut self, remote_port: Option<u16>) {
        self.parts.terminal_browser.ports.dialog =
            Some(PortsDialog::Forward(ForwardForm::new(remote_port)));
        self.layout.pending_focus_key = Some("ports.fwd.remote".to_owned());
    }

    /// Open the forward dialog for the forward `id`.
    pub fn ports_edit_forward(&mut self, id: u32) {
        let Some(entry) = self.port_forwards().iter().find(|entry| entry.id == id) else {
            return;
        };
        let form = ForwardForm {
            remote_port: entry.remote_port.to_string(),
            local_port: entry.local_port.to_string(),
            remote_host: entry.remote_host.clone(),
            label: entry.label.clone(),
            error: None,
            editing: Some(id),
            host: Some(entry.host_key.clone()),
        };
        self.parts.terminal_browser.ports.dialog = Some(PortsDialog::Forward(form));
        self.layout.pending_focus_key = Some("ports.fwd.remote".to_owned());
    }

    /// Close the dialog; true when one was open.
    pub fn ports_dialog_close(&mut self) -> bool {
        self.parts.terminal_browser.ports.dialog.take().is_some()
    }

    /// Type into a form field. Port fields keep digits only; an untouched local port follows the
    /// remote one.
    pub fn ports_forward_set(&mut self, field: ForwardField, text: &str) {
        let Some(PortsDialog::Forward(form)) = self.parts.terminal_browser.ports.dialog.as_mut()
        else {
            return;
        };
        form.error = None;
        match field {
            ForwardField::RemotePort => {
                let previous = form.remote_port.parse::<u16>().ok();
                let follows = form.local_port.is_empty()
                    || previous.is_some_and(|prev| {
                        let local = form.local_port.parse::<u16>().ok();
                        local == Some(prev) || local == Some(safe_local_port(prev))
                    });
                form.remote_port = digits_only(text);
                if follows {
                    form.local_port = form
                        .remote_port
                        .parse::<u16>()
                        .map(|port| safe_local_port(port).to_string())
                        .unwrap_or_default();
                }
            }
            ForwardField::LocalPort => form.local_port = digits_only(text),
            ForwardField::RemoteHost => form.remote_host = text.chars().take(255).collect(),
            ForwardField::Label => form.label = text.chars().take(64).collect(),
        }
    }

    /// Validate the form and start (or restart) the forward.
    pub fn ports_forward_submit(&mut self) {
        let Some(PortsDialog::Forward(form)) = self.parts.terminal_browser.ports.dialog.clone()
        else {
            return;
        };
        match self.start_port_forward(&form) {
            Ok(()) => self.parts.terminal_browser.ports.dialog = None,
            Err(err) => {
                if let Some(PortsDialog::Forward(open)) =
                    self.parts.terminal_browser.ports.dialog.as_mut()
                {
                    open.error = Some(err);
                }
            }
        }
    }

    fn start_port_forward(&mut self, form: &ForwardForm) -> Result<(), ForwardError> {
        let (remote, local, remote_host) = parse_forward(form)?;
        if !host_is_plain(&remote_host) {
            return Err(ForwardError::BadHost);
        }
        // An edit frees its own local port first.
        if let Some(id) = form.editing {
            self.ports_remove_forward(id);
        }
        let ports = &self.parts.terminal_browser.ports;
        if ports.forwards.iter().any(|entry| entry.local_port == local) {
            return Err(ForwardError::PortInUse(local));
        }
        if let Some(err) = bind_error(local) {
            return Err(err);
        }
        let host = self
            .forward_target(form.host.as_ref())
            .ok_or(ForwardError::NoHost)?;
        let program = self.app.settings_ui.remote.program();
        let env = self.askpass_env();
        let mut args = crate::remote_hosts::forward_options();
        args.extend([
            "-N".to_owned(),
            "-o".to_owned(),
            "ExitOnForwardFailure=yes".to_owned(),
            "-L".to_owned(),
            forward_spec(local, &remote_host, remote),
        ]);
        args.extend(host.ssh_options());
        args.extend(["--".to_owned(), host.host.clone()]);
        crate::admin::check_ssh(&program, &args).map_err(ForwardError::Failed)?;
        let mut child = lumen_common::proc::command(&program)
            .args(&args)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| ForwardError::Failed(format!("{program}: {err}")))?;
        let stderr = child.stderr.take().map(drain_stderr);
        let ports = &mut self.parts.terminal_browser.ports;
        ports.next_id = ports.next_id.wrapping_add(1);
        let id = ports.next_id;
        let key = HostKey::of(&host);
        let saved = SavedForward {
            host: key.clone(),
            remote_host: remote_host.clone(),
            remote_port: remote,
            local_port: local,
            label: form.label.trim().to_owned(),
        };
        ports.forwards.push(PortForward {
            id,
            host: host.label,
            host_key: key,
            remote_host,
            remote_port: remote,
            local_port: local,
            label: form.label.trim().to_owned(),
            child,
            stderr,
        });
        self.edit_remote_store(|store| {
            store.forwards.retain(|old| {
                !(old.host == saved.host
                    && old.remote_host == saved.remote_host
                    && old.remote_port == saved.remote_port)
            });
            store.forwards.push(saved);
        });
        Ok(())
    }

    /// Stop and forget the forward `id`.
    pub fn ports_remove_forward(&mut self, id: u32) {
        let forwards = &mut self.parts.terminal_browser.ports.forwards;
        let Some(at) = forwards.iter().position(|entry| entry.id == id) else {
            return;
        };
        let gone = forwards.remove(at);
        self.edit_remote_store(|store| {
            store.forwards.retain(|old| {
                !(old.host == gone.host_key
                    && old.remote_host == gone.remote_host
                    && old.remote_port == gone.remote_port)
            });
        });
    }

    /// Forward `port` of saved host `index` to a free local port, in one step.
    pub fn remote_forward_port(&mut self, index: usize, port: u16) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            return;
        };
        let key = HostKey::of(&host);
        match self.ensure_port_forward(&key, port) {
            Ok(local) => {
                self.status = StatusMessage::success(crate::i18n::tr_with(
                    "terminal_browser.ports.forwarded_to",
                    &[("port", &port), ("local", &local), ("host", &host.label)],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "terminal_browser.link.forward_failed",
                    &[
                        ("port", crate::i18n::Arg::Str(&port.to_string())),
                        (
                            "err",
                            crate::i18n::Arg::Str(&crate::browser::forward_error_text(&err)),
                        ),
                    ],
                ));
            }
        }
    }

    /// Start the saved forwards of a host again, once it is connected.
    pub(crate) fn restore_port_forwards(&mut self, key: &HostKey) {
        let saved: Vec<SavedForward> = self
            .remote_store()
            .forwards
            .iter()
            .filter(|forward| forward.host == *key)
            .cloned()
            .collect();
        for forward in saved {
            let running = self.port_forwards().iter().any(|entry| {
                entry.host_key == *key
                    && entry.remote_port == forward.remote_port
                    && entry.remote_host == forward.remote_host
            });
            if running {
                continue;
            }
            let mut form = ForwardForm::new(Some(forward.remote_port));
            form.remote_host = forward.remote_host;
            form.label = forward.label;
            form.host = Some(key.clone());
            form.local_port = self.free_port_near(forward.local_port).to_string();
            if let Err(err) = self.start_port_forward(&form) {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "terminal_browser.link.forward_failed",
                    &[
                        (
                            "port",
                            crate::i18n::Arg::Str(&forward.remote_port.to_string()),
                        ),
                        (
                            "err",
                            crate::i18n::Arg::Str(&crate::browser::forward_error_text(&err)),
                        ),
                    ],
                ));
            }
        }
    }

    /// Stop the running forwards of a disconnected host; they stay saved.
    pub(crate) fn stop_port_forwards(&mut self, key: &HostKey) {
        self.parts
            .terminal_browser
            .ports
            .forwards
            .retain(|entry| entry.host_key != *key);
    }

    /// `preferred` when it can be bound here and no forward holds it, else any free port.
    fn free_port_near(&self, preferred: u16) -> u16 {
        let held = self
            .port_forwards()
            .iter()
            .any(|entry| entry.local_port == preferred);
        if !held && bind_error(preferred).is_none() {
            return preferred;
        }
        crate::remote_hosts::free_local_port().unwrap_or(preferred)
    }

    /// Open a forwarded service in the browser.
    pub fn ports_open_forward_url(&mut self, id: u32) {
        let url = self
            .port_forwards()
            .iter()
            .find(|entry| entry.id == id)
            .map(PortForward::url);
        if let Some(url) = url {
            self.open_local_url(&url);
        }
    }

    /// Local port that reaches `remote` on the SSH host `key`: a running forward when one
    /// carries it, else a new one on a free port.
    pub(crate) fn ensure_port_forward(
        &mut self,
        key: &HostKey,
        remote: u16,
    ) -> Result<u16, ForwardError> {
        if let Some(entry) = self.port_forwards().iter().find(|entry| {
            entry.host_key == *key
                && entry.remote_port == remote
                && entry.remote_host == "localhost"
        }) {
            return Ok(entry.local_port);
        }
        let local = self.free_port_near(safe_local_port(remote));
        let mut form = ForwardForm::new(Some(remote));
        form.local_port = local.to_string();
        form.host = Some(key.clone());
        self.start_port_forward(&form)?;
        Ok(local)
    }

    /// Copy `localhost:<port>` of the listening `port`.
    pub fn ports_copy_address(&mut self, port: u16) {
        self.clipboard_set(&format!("localhost:{port}"));
        self.status = StatusMessage::info(crate::i18n::tr("terminal_browser.ports.copied"));
    }

    /// Copy the multi-line details of the open details dialog.
    pub fn ports_copy_details(&mut self) {
        let Some(PortsDialog::Details(view)) = self.ports_dialog() else {
            return;
        };
        let text = format!(
            "port: {}\naddress: http://localhost:{}\nbind: {}:{}\nprotocol: tcp\nprocess: {}\npid: {}\nworkspace: {}",
            view.port, view.port, view.address, view.port, view.process, view.pid, view.workspace
        );
        self.clipboard_set(&text);
        self.status = StatusMessage::info(crate::i18n::tr("terminal_browser.ports.copied"));
    }

    /// Reap forwards whose `ssh` exited and say why. True when the list changed.
    pub(crate) fn sync_port_forwards(&mut self) -> bool {
        self.sync_ssh_form();
        self.sync_quick_menu();
        let mut gone: Vec<(usize, String)> = Vec::new();
        for (at, entry) in self
            .parts
            .terminal_browser
            .ports
            .forwards
            .iter_mut()
            .enumerate()
        {
            if let Ok(Some(_)) = entry.child.try_wait() {
                let text = entry
                    .stderr
                    .take()
                    .and_then(|drain| drain.join().ok())
                    .unwrap_or_default();
                gone.push((at, text));
            }
        }
        for (at, text) in gone.iter().rev() {
            let entry = self.parts.terminal_browser.ports.forwards.remove(*at);
            let reason = crate::remote_hosts::classify_ssh_error(text, &entry.host);
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "terminal_browser.ports.fwd_ended",
                &[
                    ("port", crate::i18n::Arg::Str(&entry.local_port.to_string())),
                    ("err", crate::i18n::Arg::Str(&reason)),
                ],
            ));
        }
        !gone.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(remote: &str, local: &str, host: &str) -> ForwardForm {
        ForwardForm {
            remote_port: remote.into(),
            local_port: local.into(),
            remote_host: host.into(),
            label: String::new(),
            error: None,
            editing: None,
            host: None,
        }
    }

    #[test]
    fn forms_validate_ports_and_default_the_host() {
        for (remote, local, host, want) in [
            ("3000", "3000", "localhost", Ok((3000, 3000, "localhost"))),
            ("3000", "", " ", Ok((3000, 3000, "localhost"))),
            ("80", "10080", "db.internal", Ok((80, 10080, "db.internal"))),
            ("", "3000", "x", Err(ForwardError::RemotePortRange)),
            ("0", "1", "x", Err(ForwardError::RemotePortRange)),
            ("70000", "1", "x", Err(ForwardError::RemotePortRange)),
            ("3000", "0", "x", Err(ForwardError::LocalPortRange)),
            ("3000", "65536", "x", Err(ForwardError::LocalPortRange)),
        ] {
            let got = parse_forward(&form(remote, local, host));
            assert_eq!(
                got,
                want.map(|(r, l, h)| (r, l, h.to_owned())),
                "{remote}/{local}/{host}"
            );
        }
    }

    #[test]
    fn privileged_ports_move_above_1024_and_hosts_stay_plain() {
        assert_eq!(safe_local_port(80), 10_080);
        assert_eq!(safe_local_port(1023), 11_023);
        assert_eq!(safe_local_port(1024), 1024);
        assert_eq!(safe_local_port(65_000), 65_000);
        for (host, ok) in [
            ("localhost", true),
            ("db-1.internal", true),
            ("-oProxyCommand=x", false),
            ("a:b", false),
            ("a b", false),
            ("a/b", false),
        ] {
            assert_eq!(host_is_plain(host), ok, "{host}");
        }
        assert_eq!(forward_spec(8080, "db", 80), "127.0.0.1:8080:db:80");
    }

    #[test]
    fn local_port_follows_the_remote_port_until_edited() {
        let mut state = State::new_with_data_dir(std::env::temp_dir().join("lumen-fwd-form"));
        state.ports_open_forward(None);
        state.ports_forward_set(ForwardField::RemotePort, "80a80");
        let Some(PortsDialog::Forward(form)) = state.ports_dialog().cloned() else {
            panic!("form closed");
        };
        assert_eq!(
            (form.remote_port.as_str(), form.local_port.as_str()),
            ("8080", "8080")
        );
        state.ports_forward_set(ForwardField::LocalPort, "9000");
        state.ports_forward_set(ForwardField::RemotePort, "8081");
        let Some(PortsDialog::Forward(form)) = state.ports_dialog().cloned() else {
            panic!("form closed");
        };
        assert_eq!(form.local_port, "9000");
        assert!(state.ports_dialog_close());
        assert!(!state.ports_dialog_close());
    }

    #[test]
    fn stderr_is_drained_past_a_pipe_buffer_and_keeps_the_end() {
        let mut text = vec![b'x'; 200_000];
        text.extend_from_slice(b"bind: Address already in use");
        let tail = drain_stderr(std::io::Cursor::new(text))
            .join()
            .unwrap_or_default();
        assert_eq!(tail.len(), STDERR_TAIL);
        assert!(tail.ends_with("already in use"));
    }
}
