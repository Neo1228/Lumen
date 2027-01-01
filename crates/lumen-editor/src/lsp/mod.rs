//! Language-server support: position encodings, capability negotiation, an asynchronous client
//! session, per-language server configs, restart pacing and the result shapes the editor shows.
//!
//! [`Session`] never blocks the caller: it talks to the server through a writer and a reader
//! thread, and everything that comes back is drained by [`Session::poll`] from the UI tick.

pub mod actions;
pub mod apply;
pub mod backoff;
pub mod caps;
pub mod change;
pub mod inlay;
pub mod markdown;
pub mod position;
pub mod results;
pub mod semantic;
pub mod servers;
mod session;
pub mod signature;
pub mod symbols;

pub use backoff::Backoff;
pub use caps::{CompletionCaps, ServerCaps, SignatureCaps, SyncKind};
pub use change::{Change, incremental_change};
pub use position::{
    LineSpan, PositionEncoding, line_spans, offset_to_position, position_to_offset,
};
pub use results::apply_edits;
pub use servers::{Detection, ServerSpec, detect, language_id, spec_for, specs_for};
pub use session::{Event, Kind, MAX_REFUSED, Session, SessionState, is_transient_error};

#[cfg(all(test, unix))]
mod real_server_tests;
#[cfg(test)]
mod tests;
