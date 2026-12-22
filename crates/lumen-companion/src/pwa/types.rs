//! Public value types of the companion server.

use std::path::PathBuf;

/// A phone/browser that completed pairing. Only the token hash is stored.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub created_unix: u64,
    pub last_seen_unix: u64,
}

#[derive(Clone, Debug)]
pub struct CompanionConfig {
    pub bind: String,
    pub data_dir: PathBuf,
    pub workspace: PathBuf,
    /// The user explicitly accepted plain HTTP on a network-reachable address.
    pub insecure_http: bool,
    /// TLS ends at a reverse proxy in front of this listener (`--tls-proxy`): the device cookie is
    /// marked `Secure`, so a browser sends it over HTTPS only. A request that carries
    /// `X-Forwarded-Proto: https` gets `Secure` even without the flag.
    pub tls_proxy: bool,
}

/// One action a paired device performed, kept in a bounded recent-actions log.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompanionAction {
    Reply { session: String, text: String },
    Approval { id: u64, decision: String },
    OpenSession { id: String },
    Stop { session: String },
}
