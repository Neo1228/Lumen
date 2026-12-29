//! Workspace search panel: query with regex/case/whole-word
//! toggles, include/exclude globs, replace with preview, streaming results grouped by file,
//! click-to-open, and an undo checkpoint for replacements.
//!
//! Scans run in `lumen_workspace::search` on a worker thread and stream `SearchEvent::Matches`
//! chunks into [`SearchPanel::results`] while `tick` drains the channel. A new query cancels the
//! previous scan; typing edits are debounced so a burst of keys starts one scan, not one thread
//! per key; replacements run through [`lumen_core::jobs::Job`] and land on `tick` too.

mod panel_model;
mod query;
mod state;
pub(crate) use self::panel_model::SearchJob;
pub use self::panel_model::{ActiveMatch, SearchPanel, SearchPhase, SearchRow};
use self::query::{file_word, match_word};

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use lumen_core::textfield::{Lines, TextField};
use lumen_workspace::search::{
    DEFAULT_MAX_RESULTS, LinePattern, SearchBackend, SearchDone, SearchEngineKind, SearchEvent,
    SearchFileResult, SearchMatch, SearchOptions, StructuralQuery,
};

use crate::State;
use crate::git::InspectorTab;
use crate::status::StatusMessage;
use crate::types::FocusArea;

mod input;
mod replace;
mod scene;
#[cfg(test)]
mod tests;

pub use self::input::SearchField;
pub use replace::{ReplaceCheckpoint, ReplacedFile};

/// Longest query accepted by the panel field.
pub(crate) const QUERY_LIMIT: usize = 240;
/// Longest include/exclude glob list accepted.
pub(crate) const GLOB_LIMIT: usize = 400;
/// Longest replacement accepted.
pub(crate) const REPLACE_LIMIT: usize = 500;
/// Quiet period after a query edit before the scan starts, so typing bursts run one scan.
pub(crate) const SEARCH_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(150);

impl SearchRow<'_> {
    #[must_use]
    pub fn height(&self) -> f32 {
        match self {
            Self::File { .. } => 26.0,
            Self::Match { .. } => 22.0,
        }
    }
}
