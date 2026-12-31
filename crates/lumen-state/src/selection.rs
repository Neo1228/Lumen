//! Transcript text selection.
//!
//! A selection is a pair of positions `(message index, char offset)` in the active session. The
//! offset counts chars of the message's *plain text* ([`State::message_plain_text`]): the text as
//! drawn (assistant answers go through `lumen_core::markdown::plain_message`, every other message
//! is its raw text). The view reports the visible lines each frame
//! ([`State::report_selectable_lines`]); the pointer methods turn a pointer position into a
//! position through that geometry, so state owns the hit mapping and the copy text.
//!
//! The rendered Markdown preview of the open file selects the same way: its lines are reported
//! separately ([`State::report_preview_lines`]) and `msg` counts the document's blocks.

use std::cell::RefCell;

use lumen_core::markdown::plain_message;

use crate::State;
use crate::model::RoleKind;
use crate::status::StatusMessage;

/// A caret position in the transcript. Ordering is document order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPos {
    pub msg: usize,
    /// Chars into the message's plain text.
    pub offset: usize,
}

/// One drawn line of selectable text, in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectableLine {
    pub msg: usize,
    /// Char offset of the line's first char in the message's plain text.
    pub start: usize,
    /// Chars on the line.
    pub len: usize,
    pub top: f32,
    pub bottom: f32,
    /// X of every char boundary (`len + 1` values, ascending, `edges[0]` = line left).
    pub edges: Vec<f32>,
}

#[derive(Clone, Debug)]
pub(crate) struct ChatSelection {
    session_id: String,
    /// The file whose preview is selected; `None` selects the transcript.
    doc: Option<String>,
    anchor: TextPos,
    head: TextPos,
    dragging: bool,
}

/// Selection state: the selection itself plus the geometry the view reported for this frame.
#[derive(Default)]
pub(crate) struct SelectionState {
    pub(crate) current: Option<ChatSelection>,
    lines: RefCell<Vec<SelectableLine>>,
    /// Lines of the Markdown preview drawn this frame, and its file.
    preview: RefCell<(String, Vec<SelectableLine>)>,
}

fn position_in(lines: &[SelectableLine], x: f32, y: f32) -> Option<TextPos> {
    // Nearest line vertically: dragging past the first/last line clamps to it.
    let line = lines
        .iter()
        .find(|line| y >= line.top && y < line.bottom)
        .or_else(|| {
            lines.iter().min_by(|a, b| {
                let da = (y - a.top).abs().min((y - a.bottom).abs());
                let db = (y - b.top).abs().min((y - b.bottom).abs());
                da.total_cmp(&db)
            })
        })?;
    let col = line
        .edges
        .windows(2)
        .take_while(|pair| x >= (pair[0] + pair[1]) / 2.0)
        .count()
        .min(line.len);
    Some(TextPos {
        msg: line.msg,
        offset: line.start + col,
    })
}

fn on_text(lines: &[SelectableLine], x: f32, y: f32) -> bool {
    lines.iter().any(|line| {
        y >= line.top
            && y < line.bottom
            && line
                .edges
                .first()
                .zip(line.edges.last())
                .is_some_and(|(left, right)| x >= *left && x <= *right)
    })
}

impl State {
    /// Plain text of message `index` of the active session (what selection offsets count in).
    pub fn message_plain_text(&self, index: usize) -> Option<String> {
        let msg = self.active_session()?.messages.get(index)?;
        Some(match msg.role {
            RoleKind::Assistant => plain_message(&self.markdown_blocks(&msg.text)).0,
            RoleKind::User => lumen_core::session::prompt_plain(&msg.text),
            RoleKind::System => msg.text.clone(),
        })
    }

    /// The view calls this once per frame with every selectable line it drew (replacing the
    /// previous frame's lines).
    pub fn report_selectable_lines(&self, lines: Vec<SelectableLine>) {
        *self.transcript.selection.lines.borrow_mut() = lines;
    }

    /// The view calls this once per frame with the lines of the Markdown preview of `path`.
    pub fn report_preview_lines(&self, path: &str, lines: Vec<SelectableLine>) {
        let mut preview = self.transcript.selection.preview.borrow_mut();
        preview.0.clear();
        preview.0.push_str(path);
        preview.1 = lines;
    }

    fn position_at(&self, x: f32, y: f32, preview: bool) -> Option<TextPos> {
        if preview {
            position_in(&self.transcript.selection.preview.borrow().1, x, y)
        } else {
            position_in(&self.transcript.selection.lines.borrow(), x, y)
        }
    }

    /// True when `(x, y)` is on drawn selectable text.
    pub fn selectable_text_at(&self, x: f32, y: f32) -> bool {
        on_text(&self.transcript.selection.lines.borrow(), x, y)
            || on_text(&self.transcript.selection.preview.borrow().1, x, y)
    }

    /// The Markdown behind the open file's preview.
    fn preview_source(&self) -> Option<String> {
        let viewer = self.preview.viewer.as_ref()?;
        Some(match self.viewer_notebook_lines() {
            Some(lines) => lines.join("\n"),
            None => viewer.lines.join("\n"),
        })
    }

    /// Plain text of every block of the open file's Markdown preview.
    fn preview_blocks(&self) -> Option<Vec<String>> {
        let text = self.preview_source()?;
        let body =
            lumen_core::markdown::split_front_matter(&text).map_or(text.as_str(), |(_, body)| body);
        Some(
            lumen_core::markdown::parse_blocks(body)
                .iter()
                .map(lumen_core::markdown::block_plain)
                .collect(),
        )
    }

    /// The text a selection position `index` counts in: a message, or a preview block.
    fn selection_unit(&self, preview: bool, index: usize) -> Option<String> {
        if preview {
            self.preview_blocks()?.into_iter().nth(index)
        } else {
            self.message_plain_text(index)
        }
    }

    /// The file whose Markdown preview holds the selection.
    pub(crate) fn preview_selection_path(&self) -> Option<&str> {
        self.selection_bounds()?;
        self.transcript.selection.current.as_ref()?.doc.as_deref()
    }

    /// Press on transcript text: start a drag selection. Returns false (and clears any selection)
    /// when the press is not on selectable text.
    #[cfg(any(test, feature = "test-support"))]
    pub fn selection_pointer_down(&mut self, x: f32, y: f32) -> bool {
        self.selection_pointer_down_ext(x, y, false, 1)
    }

    /// Press with modifiers and click count (`lumen_input::PointerDown`): one click starts a drag
    /// selection (`shift` extends the existing one from its anchor), two select the word, three
    /// the paragraph (text between blank lines).
    pub fn selection_pointer_down_ext(&mut self, x: f32, y: f32, shift: bool, clicks: u8) -> bool {
        let previous = self.transcript.selection.current.take();
        let extending = shift && previous.is_some();
        // The preview and the transcript sit side by side: the press picks which one.
        let doc = {
            let preview = self.transcript.selection.preview.borrow();
            let hit = on_text(&preview.1, x, y)
                || extending
                    && previous.as_ref().is_some_and(|prev| prev.doc.is_some())
                    && preview
                        .1
                        .iter()
                        .any(|line| y >= line.top && y < line.bottom);
            hit.then(|| preview.0.clone())
        };
        // Shift-click may land right of a short line; plain presses must hit the glyphs.
        let on_row = self
            .transcript
            .selection
            .lines
            .borrow()
            .iter()
            .any(|line| y >= line.top && y < line.bottom);
        let allowed = doc.is_some()
            || if extending {
                on_row
            } else {
                on_text(&self.transcript.selection.lines.borrow(), x, y)
            };
        if !allowed {
            return false;
        }
        let preview = doc.is_some();
        let (Some(pos), Some(session)) = (self.position_at(x, y, preview), self.active_session())
        else {
            return false;
        };
        let session_id = session.id.clone();
        if shift
            && let Some(mut selection) =
                previous.filter(|prev| prev.session_id == session_id && prev.doc == doc)
        {
            selection.head = pos;
            selection.dragging = true;
            self.transcript.selection.current = Some(selection);
            return true;
        }
        let (anchor, head, dragging) = match clicks {
            0 | 1 => (pos, pos, true),
            n => match self.selection_unit(preview, pos.msg) {
                Some(text) => {
                    let (from, to) = if n == 2 {
                        word_range(&text, pos.offset)
                    } else {
                        paragraph_range(&text, pos.offset)
                    };
                    (
                        TextPos {
                            msg: pos.msg,
                            offset: from,
                        },
                        TextPos {
                            msg: pos.msg,
                            offset: to,
                        },
                        false,
                    )
                }
                None => (pos, pos, true),
            },
        };
        self.transcript.selection.current = Some(ChatSelection {
            session_id,
            doc,
            anchor,
            head,
            dragging,
        });
        true
    }

    /// Drag: move the selection head. True when the visible selection changed.
    pub fn selection_pointer_move(&mut self, x: f32, y: f32) -> bool {
        let preview = self
            .transcript
            .selection
            .current
            .as_ref()
            .is_some_and(|selection| selection.doc.is_some());
        let Some(pos) = self.position_at(x, y, preview) else {
            return false;
        };
        match self.transcript.selection.current.as_mut() {
            Some(selection) if selection.dragging && selection.head != pos => {
                selection.head = pos;
                true
            }
            _ => false,
        }
    }

    /// Release: end the drag. A press without movement leaves no selection.
    pub fn selection_pointer_up(&mut self) {
        if let Some(selection) = self.transcript.selection.current.as_mut() {
            selection.dragging = false;
            if selection.anchor == selection.head {
                self.transcript.selection.current = None;
            }
        }
    }

    /// True while a drag selection is in progress (the view keeps rebuilding on moves).
    pub fn selection_dragging(&self) -> bool {
        self.transcript
            .selection
            .current
            .as_ref()
            .is_some_and(|selection| selection.dragging)
    }

    pub fn clear_chat_selection(&mut self) {
        self.transcript.selection.current = None;
    }

    /// Whether the transcript selection covers any of message `from` or a later one.
    pub(crate) fn selection_reaches(&self, from: usize) -> bool {
        self.transcript
            .selection
            .current
            .as_ref()
            .is_some_and(|selection| {
                selection.doc.is_none() && selection.anchor.max(selection.head).msg >= from
            })
    }

    /// Select the whole transcript of the active session.
    #[cfg(any(test, feature = "test-support"))]
    pub fn chat_select_all(&mut self) {
        let Some(session) = self.active_session() else {
            return;
        };
        let count = session.messages.len();
        if count == 0 {
            return;
        }
        let session_id = session.id.clone();
        let last_len = self
            .message_plain_text(count - 1)
            .map_or(0, |text| text.chars().count());
        self.transcript.selection.current = Some(ChatSelection {
            session_id,
            doc: None,
            anchor: TextPos { msg: 0, offset: 0 },
            head: TextPos {
                msg: count - 1,
                offset: last_len,
            },
            dragging: false,
        });
    }

    /// Ordered `(start, end)` of the live selection of the active session.
    fn selection_bounds(&self) -> Option<(TextPos, TextPos)> {
        let selection = self.transcript.selection.current.as_ref()?;
        let shown = match &selection.doc {
            Some(path) => self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|v| &v.path == path),
            None => selection.session_id == self.active_session()?.id,
        };
        if !shown || selection.anchor == selection.head {
            return None;
        }
        Some((
            selection.anchor.min(selection.head),
            selection.anchor.max(selection.head),
        ))
    }

    pub fn has_chat_selection(&self) -> bool {
        self.selection_bounds().is_some()
    }

    /// Chars of the selection inside a drawn line, as `(first col, end col)` on that line, for
    /// painting the highlight. `None` when the line is not selected.
    pub fn selection_columns(
        &self,
        msg: usize,
        line_start: usize,
        line_len: usize,
    ) -> Option<(usize, usize)> {
        if self.transcript.selection.current.as_ref()?.doc.is_some() {
            return None;
        }
        self.columns_in(msg, line_start, line_len)
    }

    /// [`State::selection_columns`] for a line of block `block` of the Markdown preview.
    pub fn preview_selection_columns(
        &self,
        block: usize,
        line_start: usize,
        line_len: usize,
    ) -> Option<(usize, usize)> {
        self.transcript.selection.current.as_ref()?.doc.as_ref()?;
        self.columns_in(block, line_start, line_len)
    }

    fn columns_in(&self, msg: usize, line_start: usize, line_len: usize) -> Option<(usize, usize)> {
        let (start, end) = self.selection_bounds()?;
        if msg < start.msg || msg > end.msg {
            return None;
        }
        let from = if msg == start.msg { start.offset } else { 0 };
        let to = if msg == end.msg {
            end.offset
        } else {
            usize::MAX
        };
        let first = from.max(line_start);
        let last = to.min(line_start + line_len);
        (first < last).then(|| (first - line_start, last - line_start))
    }

    /// The selected text; messages are separated by a blank line.
    pub fn chat_selection_text(&self) -> Option<String> {
        let (start, end) = self.selection_bounds()?;
        let blocks = match self.transcript.selection.current.as_ref()?.doc {
            Some(_) => Some(self.preview_blocks()?),
            None => None,
        };
        let document = blocks.as_ref().and_then(|_| self.preview_source());
        let mut parts = Vec::new();
        for msg in start.msg..=end.msg {
            let text = match &blocks {
                Some(blocks) => blocks.get(msg)?.clone(),
                None => self.message_plain_text(msg)?,
            };
            let from = if msg == start.msg { start.offset } else { 0 };
            let to = if msg == end.msg {
                end.offset
            } else {
                usize::MAX
            };
            let source = match &document {
                Some(document) => document,
                None => &self.active_session()?.messages.get(msg)?.text,
            };
            // Code is drawn with hidden characters spelled out; the copy holds the real ones.
            let slice = lumen_core::visible::restored_slice(&text, from, to, source);
            if !slice.is_empty() {
                parts.push(slice);
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// Copy the selection; false when nothing is selected.
    pub(crate) fn copy_chat_selection(&mut self) -> bool {
        let Some(text) = self.chat_selection_text() else {
            return false;
        };
        let chars = text.chars().count();
        self.status = StatusMessage::from(if self.clipboard_set(&text) {
            lumen_i18n::tr_args(
                "a11y_i18n.plural.state.msg.copied_chars_characters",
                &[(
                    "chars",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&chars)),
                )],
            )
        } else {
            crate::status::copy_failed()
        });
        true
    }
}

/// Char range `[from, to)` of the word at char `offset`: a run of word chars, of spaces, or of
/// punctuation, whichever the char under the caret belongs to.
fn word_range(text: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let at = offset.min(chars.len() - 1);
    let class = |ch: char| {
        if ch.is_alphanumeric() || ch == '_' {
            0
        } else if ch.is_whitespace() {
            1
        } else {
            2
        }
    };
    let kind = class(chars[at]);
    let mut from = at;
    while from > 0 && class(chars[from - 1]) == kind && chars[from - 1] != '\n' {
        from -= 1;
    }
    let mut to = at + 1;
    while to < chars.len() && class(chars[to]) == kind && chars[to] != '\n' {
        to += 1;
    }
    (from, to)
}

/// Char range of the paragraph (text between blank lines) containing char `offset`.
fn paragraph_range(text: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let at = offset.min(chars.len());
    let blank_at = |i: usize| chars.get(i) == Some(&'\n') && chars.get(i + 1) == Some(&'\n');
    let mut from = at;
    while from > 0 && !(from >= 2 && blank_at(from - 2)) {
        from -= 1;
    }
    let mut to = at;
    while to < chars.len() && !blank_at(to) {
        to += 1;
    }
    (from, to)
}
