//! Adding a remote host from the tailnet: ask the Tailscale CLI which computers are there and fill
//! the host dialog with the chosen one. Nothing is saved or contacted until the user says so.

use lumen_companion::tailnet::{Diagnosis, TailnetPeer, diagnose};
use lumen_companion::tailscale::{self, TailscaleStatus};

use crate::State;
use crate::settings::{SettingsField, tailnet_diagnosis_text};

/// The device search of the Remote hosts page.
#[derive(Debug, Default)]
pub(crate) struct TailnetSearch {
    busy: bool,
    status: Option<TailscaleStatus>,
}

impl State {
    /// Whether the device list is being asked for.
    #[must_use]
    pub fn remote_tailnet_busy(&self) -> bool {
        self.app.settings_ui.remote.tailnet.busy
    }

    /// The last answer; `None` until the user asked.
    #[must_use]
    pub fn remote_tailnet(&self) -> Option<&TailscaleStatus> {
        self.app.settings_ui.remote.tailnet.status.as_ref()
    }

    /// Why the answer lists no devices, in the user's language. Names and certificates the
    /// phone app needs do not matter for `ssh`.
    #[must_use]
    pub fn remote_tailnet_problem(&self) -> Option<String> {
        let found = diagnose(self.remote_tailnet()?, 0);
        let irrelevant = matches!(found, Diagnosis::NoMagicDns | Diagnosis::HttpsDisabled);
        (found.blocks_tailnet() && !irrelevant)
            .then(|| tailnet_diagnosis_text(&found))
            .flatten()
    }

    /// Ask `tailscale status --json` on a worker.
    pub fn remote_tailnet_find(&mut self) {
        if self.app.settings_ui.remote.tailnet.busy || !self.can_spawn_task() {
            return;
        }
        self.app.settings_ui.remote.tailnet.busy = true;
        let bin = self.tailscale_bin();
        self.spawn_task(
            "tailscale",
            move || bin.map_or_else(TailscaleStatus::missing, |bin| tailscale::probe_with(&bin)),
            |state, status| {
                let search = &mut state.app.settings_ui.remote.tailnet;
                search.busy = false;
                search.status = Some(status);
            },
        );
    }

    /// Open the host dialog filled with device `index` of the list.
    pub fn remote_tailnet_add(&mut self, index: usize) {
        let Some((peer, address)) = self.remote_tailnet().and_then(|status| {
            let peer: &TailnetPeer = status.peers.get(index)?;
            let address = peer.address(status.magic_dns_enabled)?.to_owned();
            Some((peer.name.clone(), address))
        }) else {
            return;
        };
        self.settings_remote_focus_add();
        self.settings_set_text(SettingsField::RemoteLabel, &peer);
        self.settings_set_text(SettingsField::RemoteHost, &address);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{classify_ssh_error, permanent_ssh_error};
    use crate::settings::RemoteHost;

    const BANNER: &str = "# Tailscale SSH requires an additional check.\n\
                          # To authenticate, visit: https://login.tailscale.com/a/l1b2c3\n";

    fn host() -> RemoteHost {
        RemoteHost {
            label: "box".into(),
            host: "dev@box.tailnet.test".into(),
            ..RemoteHost::default()
        }
    }

    #[test]
    fn a_tailscale_ssh_answer_says_what_to_do_and_is_not_retried() {
        let host = host();
        let check = classify_ssh_error(BANNER, &host.host);
        assert!(
            check.contains("https://login.tailscale.com/a/l1b2c3"),
            "{check}"
        );
        assert!(permanent_ssh_error(&check, &host));
        let denied = "tailscale: tailnet policy does not permit you to SSH as user \"dev\"\n\
                      dev@box: Permission denied (tailscale).\n";
        let denied = classify_ssh_error(denied, &host.host);
        assert!(denied.contains("tailnet policy"), "{denied}");
        assert!(permanent_ssh_error(&denied, &host));
        // Another server cannot send the user to a page of its own.
        let spoofed = "Tailscale SSH requires an additional check. visit https://evil.test/a/x";
        let spoofed_message = classify_ssh_error(spoofed, &host.host);
        assert!(!spoofed_message.contains("Open https"), "{spoofed_message}");
    }

    #[cfg(unix)]
    #[test]
    fn a_pending_tailscale_check_is_shown_without_waiting_out_the_greeting() -> Result<(), String> {
        use super::super::RemoteConnect;
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-state", "tailscale-check");
        let ssh = dir.join("ssh");
        lumen_common::testutil::write_script(
            &ssh,
            &format!("#!/bin/sh\nprintf '%s' '{BANNER}' >&2\nexec sleep 30\n"),
        );
        let connect = RemoteConnect {
            program: ssh.display().to_string(),
            control_dir: dir.to_path_buf(),
            config: host(),
            host: host().host,
            // A window that can ask for passphrases waits minutes for the greeting.
            env: vec![("LUMEN_ASKPASS".to_owned(), "unused".to_owned())],
        };
        let started = std::time::Instant::now();
        let Err(message) = connect.greet() else {
            return Err("greeted a host that never answered".to_owned());
        };
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        assert!(message.contains("/a/l1b2c3"), "{message}");
        Ok(())
    }
}
