//! The local control endpoint of the running desktop app and its client.
//!
//! Transport: a Unix domain socket in a private `runtime/` directory (mode 0700, socket 0600) on
//! Unix, loopback TCP on `127.0.0.1` with an ephemeral port elsewhere (and on Unix when the
//! socket path would be too long). Either way every request carries a capability token: a master
//! token in `runtime/token` (0600) for the user's own CLI, or scoped tokens (hashed on disk) with
//! a subset of capabilities and an optional expiry. The wire format is newline-delimited JSON.

pub mod client;
pub mod endpoint;
pub mod protocol;
pub mod server;
pub mod token;

pub use client::Client;
pub use endpoint::Endpoint;
pub use protocol::{Cap, RpcError};
pub use server::{Call, Server};
pub use token::{Principal, TokenStore};
