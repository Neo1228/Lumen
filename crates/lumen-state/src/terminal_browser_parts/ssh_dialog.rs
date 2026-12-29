//! The "Add SSH host" dialog of the SSH status popover. It validates here and saves through the
//! same call as Settings › Remote, so both paths store identical hosts.

use crate::State;
use crate::settings::{SettingsField, valid_host};
use crate::workspaces::NavOverlay;

/// Field of the form, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshField {
    Host,
    Port,
    Label,
}

/// Why the form was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshFormError {
    HostRequired,
    PortRange,
    Duplicate,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshForm {
    pub host: String,
    pub port: String,
    pub label: String,
    pub error: Option<SshFormError>,
}

/// Parse the port text: empty leaves the port to `ssh`.
pub fn parse_ssh_port(text: &str) -> Result<Option<u16>, SshFormError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .map(Some)
        .ok_or(SshFormError::PortRange)
}

impl State {
    /// The open add-host form, while the SSH popover shows it.
    #[must_use]
    pub fn ssh_add_form(&self) -> Option<&SshForm> {
        if self.ws.nav.overlay != NavOverlay::Ssh {
            return None;
        }
        self.parts.terminal_browser.ssh_form.as_ref()
    }

    pub fn ssh_add_open(&mut self) {
        self.parts.terminal_browser.ssh_form = Some(SshForm {
            host: String::new(),
            port: String::new(),
            label: String::new(),
            error: None,
        });
        self.layout.pending_focus_key = Some("ssh.add.host".to_owned());
    }

    pub fn ssh_add_close(&mut self) {
        self.parts.terminal_browser.ssh_form = None;
    }

    pub fn ssh_add_set(&mut self, field: SshField, text: &str) {
        let Some(form) = self.parts.terminal_browser.ssh_form.as_mut() else {
            return;
        };
        form.error = None;
        match field {
            SshField::Host => form.host = text.chars().take(255).collect(),
            SshField::Port => {
                form.port = text.chars().filter(char::is_ascii_digit).take(5).collect()
            }
            SshField::Label => form.label = text.chars().take(60).collect(),
        }
    }

    /// Validate and save the host; closes the form on success.
    pub fn ssh_add_submit(&mut self) {
        let Some(form) = self.parts.terminal_browser.ssh_form.clone() else {
            return;
        };
        let error = if !valid_host(form.host.trim()) {
            Some(SshFormError::HostRequired)
        } else {
            parse_ssh_port(&form.port).err()
        };
        if let Some(error) = error {
            self.set_ssh_error(error);
            return;
        }
        let before = self.remote_hosts().len();
        // Settings' host dialog shares these fields; this form always adds a new host.
        self.app.settings_ui.remote.set_editing(None);
        self.settings_set_text(SettingsField::RemoteIdentity, "");
        self.settings_set_text(SettingsField::RemoteJump, "");
        self.settings_set_text(SettingsField::RemoteHost, form.host.trim());
        self.settings_set_text(SettingsField::RemotePort, form.port.trim());
        self.settings_set_text(SettingsField::RemoteLabel, form.label.trim());
        self.settings_remote_add();
        if self.remote_hosts().len() > before {
            self.parts.terminal_browser.ssh_form = None;
        } else {
            let at_cap = before >= crate::settings::MAX_REMOTE_HOSTS;
            self.set_ssh_error(if at_cap {
                SshFormError::Full
            } else {
                SshFormError::Duplicate
            });
        }
    }

    fn set_ssh_error(&mut self, error: SshFormError) {
        if let Some(form) = self.parts.terminal_browser.ssh_form.as_mut() {
            form.error = Some(error);
        }
    }

    /// Forget a form the SSH popover no longer shows.
    pub(crate) fn sync_ssh_form(&mut self) {
        if self.ws.nav.overlay != NavOverlay::Ssh {
            self.parts.terminal_browser.ssh_form = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_parse_with_a_default() {
        for (text, want) in [
            ("", Ok(None)),
            (" 22 ", Ok(Some(22))),
            ("65535", Ok(Some(65535))),
            ("0", Err(SshFormError::PortRange)),
            ("65536", Err(SshFormError::PortRange)),
            ("x", Err(SshFormError::PortRange)),
        ] {
            assert_eq!(parse_ssh_port(text), want, "{text:?}");
        }
    }
}
