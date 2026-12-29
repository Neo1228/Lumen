//! Third-party integrations for Lumen: forge APIs, the CDP browser and sleep inhibition (`keepawake`).
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_i18n as _;
use lumen_input as _;

pub mod accounts;
pub mod browser;
mod codec;
pub mod connect;
mod error;
pub use error::IntegrationsError;
pub mod forge;
mod http;
pub mod keepawake;
pub mod oauth;
pub mod rest;
#[cfg(test)]
use lumen_common::testutil::http as testserver;

pub use http::{PinnedResponse, fetch_once_pinned, fetch_with_limits};
pub use keepawake::{KeepAwakeGuard, KeepAwakeMode};
