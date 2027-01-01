//! Editor tooling helpers for Lumen: the `Content-Length` framing shared by LSP and DAP, the
//! `file://` URI helpers, publishDiagnostics parsing and bounded external formatter runners.
//!
//! The language-server client itself is [`crate::lsp`] and the Vim engine is [`crate::vim`].

mod format;
mod framing;
mod lsp_diagnostics;
mod uri;

pub use format::{format_text, format_with_command, formatter_program, split_command_line};
pub(crate) use framing::{decode_lsp_buffer, encode_lsp_message};
pub use lsp_diagnostics::LspDiagnostic;
pub(crate) use lsp_diagnostics::diagnostics_from_message;
pub(crate) use uri::{diagnostic_path, path_to_uri, uri_to_path};
