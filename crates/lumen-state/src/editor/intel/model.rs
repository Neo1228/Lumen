//! Language-server editor view-model: completion, hover, format wait and indexing state.

use std::ops::Range;
use std::time::{Duration, Instant};

use serde_json::Value;

use lumen_editor::lsp::markdown::Block;

/// How long a save waits for the server's formatting before using the external formatter.
pub(super) const FORMAT_WAIT: Duration = Duration::from_secs(3);
/// Rows the completion popup shows at once.
pub const COMPLETION_ROWS: usize = 8;
/// Token of the hover requests the editor makes by itself while the server is loading; their
/// answers only decide whether the server is ready (never a popup or a status line).
pub(super) const PROBE_TOKEN: u64 = u64::MAX;
/// What the status line says while the server is loading.
pub(super) const INDEXING_STATUS: &str = "Language server: indexing…";
/// How often an indexing server is asked again.
pub(super) const PROBE_EVERY: Duration = Duration::from_secs(2);
/// After this long without an answer the editor stops claiming the server is indexing.
pub(super) const INDEXING_GIVE_UP: Duration = Duration::from_secs(120);

/// Whether the language server is still loading its workspace, as far as its answers tell.
///
/// rust-analyzer answers `null` or `ContentModified` (-32801) to requests while it indexes. A
/// `null` alone proves nothing (hover over a blank), so it counts only for a caret on an
/// identifier and only until the server has given one real answer since it started.
#[derive(Debug)]
pub(crate) struct LspLoad {
    /// Since when requests got no real answer; `None`: no reason to think it is loading.
    pub(super) indexing_since: Option<Instant>,
    /// The server gave at least one real answer since it started.
    pub(super) answered: bool,
    /// The last time the editor asked by itself.
    pub(super) probed: Option<Instant>,
    pub(super) probe_every: Duration,
}

impl Default for LspLoad {
    fn default() -> Self {
        Self {
            indexing_since: None,
            answered: false,
            probed: None,
            probe_every: PROBE_EVERY,
        }
    }
}

impl LspLoad {
    /// A new or stopped server: nothing is known about it yet.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            probe_every: self.probe_every,
            ..Self::default()
        };
    }

    #[cfg(test)]
    pub(crate) fn probe_every(&mut self, every: Duration) {
        self.probe_every = every;
    }
}

/// What one server answer says about its readiness.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Readiness {
    /// A real answer: the server is up and indexed enough to answer.
    Answered,
    /// `null` on an identifier, or a transient error: it is still loading.
    Loading,
    /// Nothing can be told (an error, a `null` that may be a legitimate empty answer).
    Unknown,
}

/// Hover text near the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverPopup {
    /// Plain text of the hover.
    pub text: String,
    /// The same, as Markdown blocks for drawing.
    pub blocks: Vec<Block>,
    pub line: usize,
    pub col: usize,
}

/// One completion candidate with positions already resolved to byte offsets.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub(super) label: String,
    pub(super) detail: String,
    pub(super) kind: u8,
    pub(super) filter: String,
    pub(super) sort: String,
    /// Text replacing `start..caret`.
    pub(super) text: String,
    /// Caret offset inside `text`.
    pub(super) caret: Option<usize>,
    /// End of the first snippet placeholder's default text (selected after inserting).
    pub(super) caret_end: Option<usize>,
    /// Where the replacement starts (the server's own range start when it gave one).
    pub(super) start: Option<usize>,
    /// Extra edits (auto-imports) as byte ranges of the text when the list arrived.
    pub(super) extra: Vec<(Range<usize>, String)>,
    pub(super) documentation: Option<String>,
    pub(super) raw: Value,
    pub(super) resolved: bool,
}

/// The open completion list.
#[derive(Clone, Debug)]
pub(crate) struct CompletionState {
    pub(super) items: Vec<Candidate>,
    /// Indices into `items` that match what is typed, best first.
    pub(super) visible: Vec<usize>,
    pub(super) selected: usize,
    /// Start of the word being completed.
    pub(super) word_start: usize,
    /// Token of the pending resolve request.
    pub(super) line: usize,
    pub(super) col: usize,
}

/// What the view paints for the popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionView {
    pub rows: Vec<CompletionRow>,
    pub line: usize,
    pub col: usize,
    pub documentation: Option<String>,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionRow {
    pub label: String,
    pub detail: String,
    /// One letter for the item kind (`f` function, `v` variable, ...).
    pub kind: char,
    pub selected: bool,
}

/// A save (or `/lsp format`) waiting for the server's formatting.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FormatWait {
    pub(super) token: u64,
    pub(super) save_after: Option<bool>,
    pub(super) deadline: Instant,
}

/// A row of the problems list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemRow {
    /// The file the problem is in, relative to the workspace (empty for the open file).
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub severity: u8,
    pub message: String,
    pub source: String,
}

pub(super) fn kind_letter(kind: u8) -> char {
    match kind {
        2..=4 => 'f',
        5 | 10 => 'p',
        6 | 21 => 'v',
        7 | 8 | 22 => 't',
        9 => 'm',
        14 => 'k',
        15 => 's',
        _ => 'a',
    }
}

pub(super) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
