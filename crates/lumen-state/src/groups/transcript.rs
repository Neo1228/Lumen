//! Presentation of the open transcript.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashSet;

use crate::chat::MarkdownCache;
use crate::chat_interaction;
use crate::selection;

/// Presentation of the open transcript.
pub(crate) struct Transcript {
    pub(crate) selection: selection::SelectionState,
    pub(crate) scroll_up: f32,
    pub(crate) chat_scroll_extra: Cell<f32>,
    pub(crate) chat_extras: chat_interaction::ChatExtras,
    /// Code blocks whose lines wrap, keyed by view-chosen block key; owned by `code_wrap_session`, never persisted.
    pub(crate) code_wrap_blocks: HashSet<String>,
    pub(crate) code_wrap_session: String,
    pub(crate) transcript_last_total: Cell<f32>,
    pub(crate) transcript_last_view: Cell<f32>,
    pub(crate) transcript_last_session: RefCell<String>,
    pub(crate) expanded_details: HashSet<String>,
    pub(crate) hide_turn_diffs: bool,
    pub(crate) markdown_cache: MarkdownCache,
}

impl Transcript {
    pub(crate) fn new() -> Self {
        Self {
            selection: selection::SelectionState::default(),
            scroll_up: 0.0,
            chat_scroll_extra: Cell::new(0.0),
            chat_extras: chat_interaction::ChatExtras::default(),
            code_wrap_blocks: HashSet::new(),
            code_wrap_session: String::new(),
            transcript_last_total: Cell::new(0.0),
            transcript_last_view: Cell::new(0.0),
            transcript_last_session: RefCell::new(String::new()),
            expanded_details: HashSet::new(),
            hide_turn_diffs: false,
            markdown_cache: RefCell::default(),
        }
    }

    /// Follow the newest message again; the row offset and its pixel remainder move together.
    pub(crate) fn jump_to_end(&mut self) {
        self.scroll_up = 0.0;
        self.chat_scroll_extra.set(0.0);
    }
}
