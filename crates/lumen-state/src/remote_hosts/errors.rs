//! Why a remote request failed.

use super::*;

/// The link of a Tailscale SSH check-mode banner. The banner is text from the other machine, so
/// only a Tailscale sign-in address is taken from it.
pub(crate) fn tailscale_check_url(stderr: &str) -> Option<String> {
    stderr
        .contains("Tailscale SSH requires an additional check")
        .then(|| lumen_companion::tailnet::login_url(stderr))
        .flatten()
}

/// Turn ssh's stderr into an actionable message; the host key is never weakened.
#[must_use]
pub(crate) fn classify_ssh_error(stderr: &str, host: &str) -> String {
    let text = stderr.trim();
    let target = host;
    let login = host_login(host);
    let host = host_address(host);
    // A changed key also prints "Host key verification failed", so it is checked first.
    if text.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        lumen_i18n::tr_with(
            "korean.msg.the_host_key_for_changed_verify_the_new",
            &[("host", &host)],
        )
    } else if text.contains("Host key verification failed") {
        lumen_i18n::tr_with(
            "korean.msg.host_key_verification_failed_for_confirm",
            &[("host", &host), ("target", &target)],
        )
    } else if let Some(url) = tailscale_check_url(text) {
        lumen_i18n::tr_with(
            "platform_cli.tailscale.ssh.check",
            &[("host", &host), ("url", &url)],
        )
    } else if text.contains(TAILSCALE_SSH_DENIED) {
        lumen_i18n::tr_with("platform_cli.tailscale.ssh.policy", &[("host", &host)])
    } else if text.contains("Permission denied") {
        match login {
            Some(login) => lumen_i18n::tr_with(
                "korean.msg.ssh_authentication_failed_for_allow_your",
                &[("host", &host), ("login", &login)],
            ),
            None => lumen_i18n::tr_with("terminal_browser.ssh.err_auth", &[("host", &host)]),
        }
    } else if text.contains("Connection refused") {
        lumen_i18n::tr_with(
            "korean.msg.ssh_connection_refused_by_check_the_host",
            &[("host", &host)],
        )
    } else if text.contains("Could not resolve hostname") {
        lumen_i18n::tr_with(
            "korean.msg.could_not_resolve_host_name_add_it_to_ss",
            &[("host", &host)],
        )
    } else if text.contains("Connection timed out") || text.contains("Operation timed out") {
        lumen_i18n::tr_with(
            "korean.msg.ssh_connection_to_timed_out_check_the_ne",
            &[("host", &host)],
        )
    } else if text.contains("lumen: command not found")
        || text.contains("lumen: not found")
        || text.contains("No such file or directory")
    {
        lumen_i18n::tr_with(
            "korean.msg.the_remote_host_did_not_run_lumen_remote",
            &[("host", &host)],
        )
    } else if text.is_empty() {
        lumen_i18n::tr_with(
            "korean.msg.the_ssh_session_to_closed_before_answeri",
            &[("host", &host)],
        )
    } else {
        let first = text.lines().next().unwrap_or(text);
        first.chars().take(240).collect()
    }
}

/// Why a request got no reply: the wording to show, and whether the session itself is gone.
#[derive(Debug)]
pub(crate) struct RequestError {
    pub(crate) message: String,
    pub(crate) session_closed: bool,
}

impl RequestError {
    /// A failure that leaves the session usable.
    pub(crate) fn failed(message: String) -> Self {
        Self {
            message,
            session_closed: false,
        }
    }
}
