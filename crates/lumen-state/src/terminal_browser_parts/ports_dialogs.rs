//! The Ports panel dialogs: port details and SSH port forwards (`ssh -N -L`).
//!
//! The dialog is part of the Ports overlay (`NavOverlay::Ports`): the view draws it instead of
//! the list and Escape closes it before the overlay. Forwards are child `ssh` processes that die
//! with their entry, so nothing outlives the app.

use std::io::Read;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};

use crate::PortView;
use crate::State;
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
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    pub label: String,
    child: Child,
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

    /// Label of the SSH host a new forward goes through: a connected one, else the first saved.
    #[must_use]
    pub fn ports_forward_host(&self) -> Option<String> {
        self.forward_target().map(|host| host.label)
    }

    /// The saved host a new forward goes through. A connected built-in server cannot forward.
    fn forward_target(&self) -> Option<crate::settings::RemoteHost> {
        let hosts = self.remote_hosts();
        let ui = &self.settings_ui.remote;
        let can = |index: &usize| ui.session(*index).is_none_or(|session| session.shell);
        (0..hosts.len())
            .filter(can)
            .find(|index| {
                ui.session(*index)
                    .is_some_and(|session| session.status == crate::RemoteStatus::Connected)
            })
            .or_else(|| (0..hosts.len()).find(can))
            .and_then(|index| hosts.get(index).cloned())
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
        self.pending_focus_key = Some("ports.fwd.remote".to_owned());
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
        };
        self.parts.terminal_browser.ports.dialog = Some(PortsDialog::Forward(form));
        self.pending_focus_key = Some("ports.fwd.remote".to_owned());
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
        let ports = &mut self.parts.terminal_browser.ports;
        // An edit frees its own local port first.
        if let Some(id) = form.editing {
            ports.forwards.retain(|entry| entry.id != id);
        }
        if ports.forwards.iter().any(|entry| entry.local_port == local) {
            return Err(ForwardError::PortInUse(local));
        }
        if let Some(err) = bind_error(local) {
            return Err(err);
        }
        let host = self.forward_target().ok_or(ForwardError::NoHost)?;
        let control_dir = self.ssh_control_dir();
        let program = self.settings_ui.remote.program();
        let mut args = crate::remote_hosts::control_options(&control_dir);
        args.extend([
            "-N".to_owned(),
            "-o".to_owned(),
            "ExitOnForwardFailure=yes".to_owned(),
            "-L".to_owned(),
            forward_spec(local, &remote_host, remote),
        ]);
        args.extend(host.ssh_options());
        args.extend(["--".to_owned(), host.host.clone()]);
        let child = Command::new(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| ForwardError::Failed(format!("{program}: {err}")))?;
        let ports = &mut self.parts.terminal_browser.ports;
        ports.next_id = ports.next_id.wrapping_add(1);
        let id = ports.next_id;
        ports.forwards.push(PortForward {
            id,
            host: host.label,
            remote_host,
            remote_port: remote,
            local_port: local,
            label: form.label.trim().to_owned(),
            child,
        });
        Ok(())
    }

    /// Stop and forget the forward `id`.
    pub fn ports_remove_forward(&mut self, id: u32) {
        self.parts
            .terminal_browser
            .ports
            .forwards
            .retain(|entry| entry.id != id);
    }

    /// Open a forwarded service in the browser.
    pub fn ports_open_forward_url(&mut self, id: u32) {
        let url = self
            .port_forwards()
            .iter()
            .find(|entry| entry.id == id)
            .map(PortForward::url);
        if let Some(url) = url {
            self.terminal_open_link(&url);
        }
    }

    /// Local port that reaches `remote` on the connected SSH host: a running forward when one
    /// carries it, else a new one. Used to open a remote `localhost` link on this computer.
    pub(crate) fn ensure_port_forward(&mut self, remote: u16) -> Result<u16, ForwardError> {
        if let Some(entry) = self
            .port_forwards()
            .iter()
            .find(|entry| entry.remote_port == remote && entry.remote_host == "localhost")
        {
            return Ok(entry.local_port);
        }
        let mut form = ForwardForm::new(Some(remote));
        form.remote_host = "localhost".to_owned();
        let (_, local, _) = parse_forward(&form)?;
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
                let mut text = String::new();
                if let Some(mut err) = entry.child.stderr.take() {
                    let _ = err.by_ref().take(2048).read_to_string(&mut text);
                }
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
}
