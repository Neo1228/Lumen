//! Code-editing backend: text buffer, Vim modal state, LSP client, external formatter runner, DAP framing and compiler diagnostics.
//!
//! No UI or `State` coupling. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_i18n as _;
use lumen_input as _;

/// Buffer size for reading child stdout/stderr pipes.
pub(crate) const READ_CHUNK_BYTES: usize = 8 * 1024;

pub mod brackets;
pub mod code_scan;
pub mod dap;
pub mod debug;
pub mod diagnostics;
pub mod editor;
pub mod editor_tools;
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a failed expect is a failed test")]
mod env_probe;
pub mod fold;
pub mod image_compare;
pub mod image_decode;
pub mod image_info;
pub mod indent;
pub mod lsp;
pub mod media_info;
pub mod mermaid;
pub mod minimap;
pub mod notebook;
pub mod notebook_kernel;
pub mod pdf;
pub mod search;
pub mod structural;
pub mod symbols;
pub mod table;
pub mod table_edit;
pub mod transaction;
pub mod vim;
pub mod webp;
