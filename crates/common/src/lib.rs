//! Neutral shared leaf: tool-call status, bounded child-process helpers, trust and URL policy,
//! canonical paths.
//!
//! Depends on no other first-party crate. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use
)]

pub mod admin_policy;
pub mod base64;
pub mod civil;
pub mod cli_tool;
pub mod evidence_switch;
pub mod fs_atomic;
pub mod fslock;
pub mod guarded;
pub mod hash;
pub mod host;
pub mod isolate;
pub mod kill_switch;
pub mod mcp_server;
pub mod net_proxy;
pub mod net_tls;
pub mod net_trust;
pub mod open_files;
pub mod paths;
pub mod percent;
pub mod proc;
pub mod random;
pub mod safe_mode;
pub mod sandbox;
pub mod scratch;
pub mod secret_paths;
pub mod secrets;
pub mod store_file;
#[cfg(any(test, feature = "test-support"))]
pub mod testutil;
pub mod text;
pub mod text_encoding;
mod tool_print;
mod tool_status;
pub mod trust;
pub mod url_policy;
pub mod visible;
pub mod web_policy;
pub mod web_search;

pub use tool_status::ToolStatus;
