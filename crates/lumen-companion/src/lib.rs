//! Local-first PWA companion server and the file-backed CLI queue.
//!
//! Depends only on `lumen-core`, `serde`, `serde_json` and `sha2`; never on app state. See the [crate layout](../../../docs/architecture/crates.md) and [companion TLS](../../../docs/architecture/companion-tls.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

pub mod cli_queue;
pub mod companion;
pub mod deep_link;
pub mod mdns;
pub mod pwa;
pub mod tailnet;
pub mod tailscale;
pub mod window_registry;

pub mod snapshot_share;
#[cfg(test)]
mod test_dir;
