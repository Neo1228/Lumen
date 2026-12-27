//! Conversation model. Sessions and messages live in `lumen_core::session`; this
//! module re-exports them and keeps the state-private rewind bookkeeping.

pub use lumen_core::session::{
    COMPACT_MARKER, Msg, MsgImage, NEW_SESSION_TITLE, RoleKind, Session, ToolNote,
    is_compact_summary, reply_excerpt,
};

/// Messages cut off by a rewind, kept so the rewind can be undone.
#[derive(Clone, Debug)]
pub(super) struct RewindBackup {
    pub(super) session_id: String,
    pub(super) messages: Vec<Msg>,
    /// The whole transcript was cleared, so it goes back in front.
    pub(super) cleared: bool,
}

/// How many rewinds stay restorable.
pub(super) const REWIND_BACKUP_LIMIT: usize = 10;
