//! Local-first mobile web companion (PWA) server for Lumen.
//!
//! Serves a small responsive phone UI over a plain `std::net::TcpListener`
//! (no extra dependencies), pairs devices with a one-time numeric code, and
//! persists device tokens and recent actions under the configured data dir.
//!
//! Layout: `server` accepts and limits connections, `http` parses requests and writes
//! responses, `routes` maps targets to handlers in `api`, `auth` owns pairing, tokens and
//! CSRF, `store` owns every file under the data dir, and `assets` embeds the web app.

mod api;
mod assets;
mod auth;
mod changes;
mod events;
mod http;
mod inner;
mod push;
mod routes;
mod secret_inbox;
mod server;
mod share;
mod store;
mod tailscale_cert;
mod tls;
mod types;
mod webhook;

#[cfg(test)]
mod tests;

pub use push::push_notify;
pub use secret_inbox::{offer_secrets, take_secrets};
pub use server::{CompanionServer, start, start_for_tailnet, start_when_free};
pub use store::{
    Answer, AttentionCard, AttentionPublisher, approval_answer, claim_approval, publish_attention,
    release_approval, settle_approval, take_approvals, take_approvals_where, waiting_approvals,
};
pub use store::{
    MAX_CONTENT_BYTES, has_approval_content, publish_approval_content, retire_approval_content,
};
pub use tls::TlsMode;
pub use types::{CompanionAction, CompanionConfig, PairedDevice};

/// Devices paired under `data_dir`, read from the store without starting a server.
pub fn list_paired_devices(data_dir: &std::path::Path) -> Vec<PairedDevice> {
    store::Devices::load(data_dir).live(lumen_core::timeutil::now_secs())
}

/// Issue a fresh one-time pairing code to the server running under `data_dir` (any process), valid
/// for [`PAIRING_TTL_MINUTES`]. Returns the code and the server's pairing URL.
///
/// # Errors
/// No companion server is running for that data directory, or the code cannot be stored.
pub fn issue_pairing_code(data_dir: &std::path::Path) -> Result<(String, String), String> {
    let url = store::invite::running_url(data_dir).ok_or_else(|| {
        "no companion server is running: start `lumen serve` or `lumen companion`, or turn it on in Settings".to_owned()
    })?;
    let code = auth::token::pairing_code();
    store::invite::issue(data_dir, &code, lumen_core::timeutil::now_secs())?;
    Ok((code, url))
}

/// Remove device `id` from the store under `data_dir`; `Ok(false)` when it is not paired. A
/// server that is already running picks the change up on its next request.
pub fn revoke_paired_device(data_dir: &std::path::Path, id: &str) -> Result<bool, String> {
    store::Devices::load(data_dir).remove(id)
}

/// Minutes a pairing code stays valid (for the start-up banner).
pub const PAIRING_TTL_MINUTES: u64 = 10;

/// Default TCP port the companion listens on (same for `lumen companion`, `lumen serve` and the
/// desktop Settings page).
pub const DEFAULT_PORT: u16 = 7341;

/// Default loopback listen address of the companion server (`host:port`).
pub const DEFAULT_BIND: &str = "127.0.0.1:7341";

#[cfg(test)]
mod default_bind_tests {
    use super::*;

    #[test]
    fn default_bind_and_port_agree() {
        let addr: std::net::SocketAddr = DEFAULT_BIND.parse().expect("default bind parses");
        assert_eq!(addr.port(), DEFAULT_PORT);
        assert!(addr.ip().is_loopback());
        assert_eq!(
            DEFAULT_BIND,
            format!("{}:{}", addr.ip(), DEFAULT_PORT),
            "default bind must spell the shared port"
        );
    }
}
