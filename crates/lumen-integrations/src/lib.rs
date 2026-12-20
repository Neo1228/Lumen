//! Third-party integrations for Lumen: forge APIs, the CDP browser, updates and sleep inhibition (`keepawake`).
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

pub mod browser;
mod codec;
mod error;
pub use error::IntegrationsError;
pub mod forge;
mod http;
pub mod keepawake;
pub mod update;

pub use http::{PinnedResponse, fetch_once_pinned, fetch_readable_text, fetch_with_limits};
pub use keepawake::{KeepAwakeGuard, KeepAwakeMode};
