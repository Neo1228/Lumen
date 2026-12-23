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
mod events;
mod http;
mod inner;
mod push;
mod routes;
mod server;
mod share;
mod store;
mod tls;
mod types;
mod webhook;

#[cfg(test)]
mod tests;

pub use push::push_notify;
pub use server::{CompanionServer, start};
pub use store::take_approvals;
pub use tls::TlsMode;
pub use types::{CompanionAction, CompanionConfig, PairedDevice};

/// Devices paired under `data_dir`, read from the store without starting a server.
pub fn list_paired_devices(data_dir: &std::path::Path) -> Vec<PairedDevice> {
    store::Devices::load(data_dir).snapshot()
}

/// Remove device `id` from the store under `data_dir`; `Ok(false)` when it is not paired. A
/// server that is already running keeps its own list until it restarts.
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
