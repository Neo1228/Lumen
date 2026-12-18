//! Visual (word-wrapped) layout of a text field and the index/pixel mapping both the view and the
//! pointer handlers use, so painting and hit-testing can never disagree.
//!
//! Nothing here knows a font: callers pass `measure`, the advance width of a string in px.
//! Wrapping follows CSS `white-space: pre-wrap; overflow-wrap: break-word`: lines break after
//! whitespace, trailing spaces hang past the edge, a word wider than the box breaks between
//! graphemes.

use unicode_segmentation::UnicodeSegmentation;

use super::boundary;

/// One visual line: `text[start..end]` (no line break). A hard line ended with `\n`; a soft line
/// was wrapped and continues at `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub hard: bool,
}

/// Wrapped lines of one text. Always at least one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub lines: Vec<Line>,
}

/// Wrap `text` into lines no wider than `max_w` (a trailing run of spaces may hang past it).
pub fn layout(text: &str, max_w: f32, measure: &dyn Fn(&str) -> f32) -> Layout {
    let mut lines = Vec::new();
    let mut start = 0usize;
    loop {
        let end = boundary::line_end(text, start);
        let hard_len = text[end..]
            .chars()
            .next()
            .map_or(0, |ch| if ch == '\r' { 2 } else { ch.len_utf8() })
            .min(text.len() - end);
        let has_break = end < text.len();
        wrap_logical(text, start, end, max_w, measure, has_break, &mut lines);
        if !has_break {
            break;
        }
        start = end + hard_len;
    }
    Layout { lines }
}

fn wrap_logical(
    text: &str,
    start: usize,
    end: usize,
    max_w: f32,
    measure: &dyn Fn(&str) -> f32,
    hard: bool,
    out: &mut Vec<Line>,
) {
    if start == end {
        out.push(Line { start, end, hard });
        return;
    }
    let max_w = max_w.max(1.0);
    let mut line_start = start;
    let mut line_w = 0.0_f32;
    let mut token_start = start;
    while token_start < end {
        let token_end = token_end(text, token_start, end);
        let token = &text[token_start..token_end];
        let visible = token.trim_end_matches(' ');
        let visible_w = measure(visible);
        let full_w = if visible.len() == token.len() {
            visible_w
        } else {
            measure(token)
        };
        if line_w + visible_w <= max_w {
            line_w += full_w;
            token_start = token_end;
            continue;
        }
        if token_start > line_start {
            // Close the line before this token and retry it on a fresh line.
            out.push(Line {
                start: line_start,
                end: token_start,
                hard: false,
            });
            line_start = token_start;
            line_w = 0.0;
            continue;
        }
        // One token wider than the box: break between graphemes.
        let mut cut = token_start;
        let mut width = 0.0_f32;
        for (at, cluster) in token.grapheme_indices(true) {
            let w = measure(cluster);
            if width + w > max_w && cut > token_start {
                break;
            }
            width += w;
            cut = token_start + at + cluster.len();
        }
        if cut >= token_end {
            line_w = width + (full_w - visible_w).max(0.0);
            token_start = token_end;
        } else {
            out.push(Line {
                start: line_start,
                end: cut,
                hard: false,
            });
            line_start = cut;
            line_w = 0.0;
            token_start = cut;
        }
    }
    out.push(Line {
        start: line_start,
        end,
        hard,
    });
}

/// End of the token starting at `from`: a run of non-spaces plus the spaces after it.
fn token_end(text: &str, from: usize, limit: usize) -> usize {
    let mut at = from;
    let mut seen_text = false;
    for (offset, ch) in text[from..limit].char_indices() {
        if ch == ' ' {
            seen_text = true;
            at = from + offset + 1;
        } else if seen_text {
            return at;
        } else {
            at = from + offset + ch.len_utf8();
        }
    }
    at.max(from + 1).min(limit)
}

impl Layout {
    /// Index of the line the caret at byte `caret` is drawn on (a caret on a soft wrap belongs to
    /// the line it starts).
    pub fn line_of(&self, caret: usize) -> usize {
        self.lines
            .iter()
            .rposition(|line| line.start <= caret)
            .unwrap_or(0)
    }

    /// Pixel x of byte `caret` inside its line.
    pub fn x_of(&self, text: &str, caret: usize, measure: &dyn Fn(&str) -> f32) -> f32 {
        let line = self.lines[self.line_of(caret)];
        let upto = caret.clamp(line.start, line.end);
        measure(&text[line.start..upto])
    }

    /// Byte offset nearest to pixel `x` on line `line_index` (grapheme boundary).
    pub fn index_at(
        &self,
        text: &str,
        line_index: usize,
        x: f32,
        measure: &dyn Fn(&str) -> f32,
    ) -> usize {
        let line = self.lines[line_index.min(self.lines.len() - 1)];
        if x <= 0.0 {
            return line.start;
        }
        let mut prev_w = 0.0_f32;
        let mut at = line.start;
        for (offset, cluster) in text[line.start..line.end].grapheme_indices(true) {
            let end = line.start + offset + cluster.len();
            let w = measure(&text[line.start..end]);
            if x < (prev_w + w) / 2.0 {
                return line.start + offset;
            }
            prev_w = w;
            at = end;
        }
        self.settle(text, line_index, at)
    }

    /// The caret position for "end of this visual line": a soft-wrapped line ends before its
    /// last hanging space so the caret stays on the line.
    pub fn visual_end(&self, text: &str, line_index: usize) -> usize {
        let index = line_index.min(self.lines.len() - 1);
        let line = self.lines[index];
        self.settle(text, index, line.end)
    }

    /// Start of the visual line holding `caret`.
    pub fn visual_start(&self, caret: usize) -> usize {
        self.lines[self.line_of(caret)].start
    }

    /// Keep a caret placed at the end of a soft line on that line (its end equals the next
    /// line's start, which would draw it on the next line).
    fn settle(&self, text: &str, line_index: usize, at: usize) -> usize {
        let line = self.lines[line_index];
        if line.hard || line_index + 1 >= self.lines.len() || at < line.end {
            return at;
        }
        match text[line.start..line.end]
            .grapheme_indices(true)
            .next_back()
        {
            Some((offset, " ")) => line.start + offset,
            _ => at,
        }
    }

    /// One visual line up or down from `caret`, aiming at pixel `goal_x` (taken from the caret
    /// when `None`). Returns the new caret and the goal x to keep, or `None` past the first/last
    /// line.
    pub fn vertical(
        &self,
        text: &str,
        caret: usize,
        up: bool,
        goal_x: Option<f32>,
        measure: &dyn Fn(&str) -> f32,
    ) -> Option<(usize, f32)> {
        let current = self.line_of(caret);
        let target = if up {
            current.checked_sub(1)?
        } else {
            let next = current + 1;
            (next < self.lines.len()).then_some(next)?
        };
        let x = goal_x.unwrap_or_else(|| self.x_of(text, caret, measure));
        Some((self.index_at(text, target, x, measure), x))
    }
}
