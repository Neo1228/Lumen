//! Load a discovered session as Lumen [`Msg`] values, ready for a chat transcript view or import.

use lumen_core::session::{Msg, RoleKind};

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::{claude, codex, copilot, cursor, gemini, opencode};

/// A transcript read from an external agent store.
#[derive(Clone, Debug)]
pub struct ImportedSession {
    pub meta: SessionMeta,
    pub messages: Vec<Msg>,
}

/// Read the transcript of `meta` into Lumen messages. Returns `None` when the store disappeared
/// or the bound is too small for any record.
pub fn load_transcript(meta: &SessionMeta, limits: &ScanLimits) -> Option<ImportedSession> {
    if meta.store == StoreKind::Sqlite && !meta.path.is_file() {
        return None;
    }
    if meta.store == StoreKind::File && !meta.path.is_file() {
        return None;
    }
    let messages = match meta.source {
        Source::Claude => claude::load(meta, limits),
        Source::Codex => codex::load(meta, limits),
        Source::OpenCode => opencode::load(meta, limits),
        Source::Gemini => gemini::load(meta, limits),
        Source::Copilot => copilot::load(meta, limits),
        Source::Cursor => cursor::load(meta, limits),
    }?;
    Some(ImportedSession {
        meta: meta.clone(),
        messages,
    })
}

/// Plain-text rendering of a transcript for search or export.
pub fn transcript_text(messages: &[Msg]) -> String {
    let mut out = String::new();
    for msg in messages {
        let label = match msg.role {
            RoleKind::User => "User",
            RoleKind::Assistant => "Assistant",
            RoleKind::System => "System",
        };
        out.push_str(label);
        out.push_str(": ");
        out.push_str(&msg.text);
        out.push('\n');
        for tool in &msg.tools {
            out.push_str("  tool ");
            out.push_str(&tool.name);
            out.push(' ');
            out.push_str(&tool.detail);
            out.push('\n');
        }
    }
    out
}
