//! Inline Markdown text: width measurement, word wrapping and `rich_line` painting of styled runs (emphasis, inline code, links).

use crate::markdown::inline_spans;
use crate::state::i18n::Arg;
use crate::view::chat::code::stable_key;
use crate::view::chat::metrics::{
    BODY_LINE_HEIGHT_RATIO, INLINE_BOLD_SLACK_PX, INLINE_CODE_EXTRA_W_PX, INLINE_CODE_MIN_W_PX,
    INLINE_CODE_PAD_X_PX, INLINE_MIN_LINE_W_PX, INLINE_MIN_RUN_W_PX, INLINE_MIN_WRAP_EM,
    inline_code_size,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::text::{looks_like_file_path, mono_width, text_width};
use crate::view::theme::{RADIUS_SM, code_text, inline_code};

/// Width of one styled run: inline code is monospace with its chip padding, prose is measured at
/// its weight (`rich_line` paints exactly these widths).
fn span_width(text: &str, size: f32, mono: bool, bold: bool) -> f32 {
    if mono {
        // Whole pixels: the chip is a rounded box, so its width stays on the pixel grid.
        (mono_width(text, inline_code_size(size)) + INLINE_CODE_EXTRA_W_PX).ceil()
    } else {
        text_width(text, size, bold) + INLINE_BOLD_SLACK_PX
    }
}

/// Gap that puts an inline code chip's left edge on a whole pixel: its fill and border are a
/// rounded box, so a fractional left edge (the sum of the prose widths before it) would blur.
fn blank_w(w: f32, h: f32) -> El {
    row().size(Size::Fixed(w), Size::Fixed(h))
}

fn chip_gap(x: f32) -> f32 {
    let gap = x.ceil() - x;
    if gap < 0.01 || gap > 0.99 { 0.0 } else { gap }
}

pub(in crate::view) fn inline_line_width(text: &str, size: f32) -> f32 {
    let mut scanner = InlineScanner::new(size);
    scanner.feed(text);
    scanner.width()
}

/// Incremental `inline_line_width`. Plain text and backtick code are a left-to-right state
/// machine, so the scanner keeps the width of the finished spans and the open run: growing a line
/// by one word measures only the open run. Emphasis (`*` / `_` delimiter runs) resolves against
/// the whole line (CommonMark flanking rules), so once either character appears the width falls
/// back to the one-shot parse of the text fed so far. Both paths sum in the same order as
/// `inline_spans`, so results are bit-identical (the differential test in `tests/inline.rs` pins it).
#[derive(Clone, Default)]
pub(in crate::view) struct InlineScanner {
    /// Sum of the widths of the finished spans (emphasis-free text only).
    done: f32,
    /// Open run (the span `inline_spans` would emit last).
    buffer: String,
    mono: bool,
    /// Style of `buffer`: spans merge while the style holds, so a backtick pair around
    /// nothing (` `` `) does not split a run.
    buffer_mono: bool,
    /// Everything fed so far; the one-shot parse input once emphasis shows up.
    raw: String,
    emphasis: bool,
    /// Body font size every run is measured at.
    size: f32,
}

impl InlineScanner {
    pub(in crate::view) fn new(size: f32) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            self.done += span_width(&self.buffer, self.size, self.buffer_mono, false);
            self.buffer.clear();
        }
    }

    /// Append `text` to the line being measured.
    pub(in crate::view) fn feed(&mut self, text: &str) {
        self.raw.push_str(text);
        if self.emphasis {
            return;
        }
        for ch in text.chars() {
            if ch == '`' {
                self.mono = !self.mono;
            } else if (ch == '*' || ch == '_' || ch == '[') && !self.mono {
                self.emphasis = true;
                return;
            } else {
                if self.buffer_mono != self.mono {
                    self.flush();
                }
                self.buffer_mono = self.mono;
                self.buffer.push(ch);
            }
        }
    }

    /// Width of everything fed so far.
    pub(in crate::view) fn width(&self) -> f32 {
        if self.emphasis || self.raw.contains(['*', '_', '[']) {
            return inline_spans(&self.raw).iter().fold(0.0, |acc, span| {
                acc + span_width(&span.text, self.size, span.mono, span.bold)
            });
        }
        let mut width = self.done;
        if !self.buffer.is_empty() {
            width += span_width(&self.buffer, self.size, self.buffer_mono, false);
        }
        width
    }
}

/// Words of a logical line: whitespace separates them except inside a backtick span.
pub(in crate::view) fn split_inline_words(logical: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut mono = false;
    let mut start: Option<usize> = None;
    for (at, ch) in logical.char_indices() {
        if ch == '`' {
            mono = !mono;
            start.get_or_insert(at);
        } else if ch.is_whitespace() && !mono {
            if let Some(from) = start.take() {
                words.push(&logical[from..at]);
            }
        } else {
            start.get_or_insert(at);
        }
    }
    if let Some(from) = start {
        words.push(&logical[from..]);
    }
    words
}

/// `[a b](target)` as `[a](target) [b](target)`: every word of a link label carries the link, so
/// wrapping at spaces keeps each piece a complete link. A label holding emphasis markers stays whole.
pub(in crate::view) fn explode_links(logical: &str) -> std::borrow::Cow<'_, str> {
    if !logical.contains("](") {
        return std::borrow::Cow::Borrowed(logical);
    }
    let chars: Vec<char> = logical.chars().collect();
    let mut out = String::with_capacity(logical.len() + 16);
    let mut index = 0usize;
    let mut changed = false;
    while index < chars.len() {
        if chars[index] == '[' {
            let spans = inline_spans(&chars[index..].iter().collect::<String>());
            let linked = spans.first().filter(|span| span.link.is_some());
            if let Some(target) = linked.and_then(|span| span.link.clone())
                && let Some(close) = link_label_end(&chars, index)
            {
                let label: String = chars[index + 1..close].iter().collect();
                let end = chars[close..]
                    .iter()
                    .position(|&ch| ch == ')')
                    .map(|at| at + close);
                if let Some(end) = end
                    && label.contains(char::is_whitespace)
                    && !label.contains(['*', '_'])
                {
                    for (at, word) in split_inline_words(&label).into_iter().enumerate() {
                        if at > 0 {
                            out.push(' ');
                        }
                        out.push('[');
                        out.push_str(word);
                        out.push_str("](");
                        out.push_str(&target);
                        out.push(')');
                    }
                    index = end + 1;
                    changed = true;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    if changed {
        std::borrow::Cow::Owned(out)
    } else {
        std::borrow::Cow::Borrowed(logical)
    }
}

/// Index of the `]` that closes the link label opened at `chars[at]` (backtick code skipped).
fn link_label_end(chars: &[char], at: usize) -> Option<usize> {
    let mut mono = false;
    for (offset, &ch) in chars[at + 1..].iter().enumerate() {
        match ch {
            '`' => mono = !mono,
            ']' if !mono => return Some(at + 1 + offset),
            _ => {}
        }
    }
    None
}

pub(in crate::view) fn atoms_to_raw(atoms: &[(char, bool, bool)]) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    while index < atoms.len() {
        let (_, mono, bold) = atoms[index];
        let mut end = index + 1;
        while end < atoms.len() && atoms[end].1 == mono && atoms[end].2 == bold {
            end += 1;
        }
        let text: String = atoms[index..end].iter().map(|atom| atom.0).collect();
        if mono {
            out.push('`');
            out.push_str(&text);
            out.push('`');
        } else if bold {
            out.push_str("**");
            out.push_str(&text);
            out.push_str("**");
        } else {
            out.push_str(&text);
        }
        index = end;
    }
    out
}

pub(in crate::view) fn styled_word_chunks(word: &str, size: f32, max_w: f32) -> Vec<String> {
    let mut atoms: Vec<(char, bool, bool)> = Vec::new();
    for span in inline_spans(word) {
        for ch in span.text.chars() {
            atoms.push((ch, span.mono, span.bold));
        }
    }
    let mut chunks: Vec<String> = Vec::new();
    let mut current: Vec<(char, bool, bool)> = Vec::new();
    for atom in atoms {
        // Grow in place; an atom that does not fit is taken back and opens the next chunk. The
        // first atom of a chunk always stays (a chunk is never empty), so it is not measured.
        current.push(atom);
        if current.len() > 1 && inline_line_width(&atoms_to_raw(&current), size) > max_w {
            current.pop();
            chunks.push(atoms_to_raw(&current));
            current.clear();
            current.push(atom);
        }
    }
    if !current.is_empty() {
        chunks.push(atoms_to_raw(&current));
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

pub(in crate::view) fn wrap_inline_to_width(
    text: &str,
    size: f32,
    width: f32,
    hard_w: f32,
) -> Vec<String> {
    let soft = width.max(size * INLINE_MIN_WRAP_EM);
    let hard = hard_w.max(soft);
    let mut lines = Vec::new();
    for logical in text.lines() {
        if logical.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let logical = &*explode_links(logical);
        let mut current = String::new();
        // Measures exactly `current`: grown only when a candidate fits.
        let mut scanner = InlineScanner::new(size);
        for word in split_inline_words(logical) {
            let line_was_empty = current.is_empty();
            let mut probe = scanner.clone();
            if !line_was_empty {
                probe.feed(" ");
            }
            probe.feed(word);
            let candidate_w = probe.width();
            if candidate_w <= soft {
                if !line_was_empty {
                    current.push(' ');
                }
                current.push_str(word);
                scanner = probe;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            // With an empty line the candidate is the word itself: already measured.
            let word_w = if line_was_empty {
                candidate_w
            } else {
                inline_line_width(word, size)
            };
            scanner = InlineScanner::new(size);
            if word_w <= hard {
                scanner.feed(word);
                current.push_str(word);
                continue;
            }
            let mut chunks = styled_word_chunks(word, size, hard);
            if let Some(last) = chunks.pop() {
                lines.extend(chunks);
                scanner.feed(&last);
                current = last;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(in crate::view) fn rich_line(line: &str, size: f32, color: Color, width: f32) -> El {
    rich_line_weighted(line, size, color, width, false)
}

/// Plain-text runs of a non-code span: `(text, link target)` pairs, splitting bare `http(s)` URLs
/// out so they can be painted as links without changing the span's total width.
fn plain_link_runs(text: &str) -> Vec<(String, Option<String>)> {
    let bytes = text.as_bytes();
    let mut runs = Vec::new();
    let mut plain_start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        let rest = &text[index..];
        let scheme_len = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            0
        };
        let boundary = index == 0
            || text[..index]
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_whitespace() || matches!(ch, '(' | '[' | '<' | '"' | '\''));
        if scheme_len > 0 && boundary {
            let mut end = index + scheme_len;
            while end < text.len() {
                let ch = text[end..].chars().next().unwrap_or(' ');
                if ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\'') {
                    break;
                }
                end += ch.len_utf8();
            }
            while end > index + scheme_len {
                let last = text[..end].chars().next_back().unwrap_or(' ');
                if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}') {
                    end -= last.len_utf8();
                } else {
                    break;
                }
            }
            if end > index + scheme_len {
                if index > plain_start {
                    runs.push((text[plain_start..index].to_owned(), None));
                }
                let target = text[index..end].to_owned();
                runs.push((target.clone(), Some(target)));
                index = end;
                plain_start = end;
                continue;
            }
        }
        index += rest.chars().next().map_or(1, char::len_utf8);
    }
    if runs.is_empty() {
        return vec![(text.to_owned(), None)];
    }
    if plain_start < text.len() {
        runs.push((text[plain_start..].to_owned(), None));
    }
    runs
}

/// `rich_line` for text that is bold as a whole (headings): every plain run is semibold.
pub(in crate::view) fn rich_line_weighted(
    line: &str,
    size: f32,
    color: Color,
    width: f32,
    all_bold: bool,
) -> El {
    let line_h = (size * BODY_LINE_HEIGHT_RATIO).ceil();
    let mut out = row()
        .size(
            Size::Fixed(width.max(INLINE_MIN_LINE_W_PX)),
            Size::Fixed(line_h),
        )
        .gap(0.0)
        .align(Align::Center);
    let spans = inline_spans(line);
    if spans.is_empty() {
        return out;
    }
    let mono_size = inline_code_size(size);
    let mut x = 0.0_f32;
    for span in spans {
        if span.mono {
            let span_text = span.text;
            let mono_w = mono_width(&span_text, mono_size);
            let chip_w = (mono_w + INLINE_CODE_EXTRA_W_PX)
                .ceil()
                .max(INLINE_CODE_MIN_W_PX);
            let gap = chip_gap(x);
            if gap > 0.0 {
                out = out.child(blank_w(gap, line_h));
                x += gap;
            }
            x += chip_w;
            let label_w = mono_w.ceil();
            let label_h = (mono_size * 1.35).ceil().min(line_h);
            if looks_like_file_path(&span_text) {
                let path = span_text;
                let label = tr_args("chat.inline.open_file", &[("path", Arg::Str(&path))]);
                let key = stable_key("ref", &path, "", 0);
                let click_path = path.clone();
                out = out.child(
                    row()
                        .key(key)
                        .role("link")
                        .label(label)
                        .focusable(true)
                        .size(Size::Fixed(chip_w), Size::Fixed(line_h))
                        // The same chip as other inline code; the link ink says it opens.
                        .fill(inline_code())
                        .border(t().chat_inline_code_border, 1.0)
                        .radius(RADIUS_SM)
                        .padding(Edges::xy(INLINE_CODE_PAD_X_PX, 0.0))
                        .center()
                        .on_press(move |s: &mut State| s.open_chat_link(&click_path))
                        .child(
                            El::mono(path.clone(), mono_size, t().callout_note)
                                .size(Size::Fixed(label_w), Size::Fixed(label_h)),
                        ),
                );
            } else {
                out = out.child(
                    row()
                        .size(Size::Fixed(chip_w), Size::Fixed(line_h))
                        .fill(inline_code())
                        .border(t().chat_inline_code_border, 1.0)
                        .radius(crate::theme_tokens::RADIUS_SM)
                        .padding(Edges::xy(INLINE_CODE_PAD_X_PX, 0.0))
                        .center()
                        .child(
                            El::mono(span_text, mono_size, code_text())
                                .size(Size::Fixed(label_w), Size::Fixed(label_h)),
                        ),
                );
            }
        } else {
            let span_bold = span.bold || all_bold;
            let seg_color = color;
            let runs = match &span.link {
                Some(target) => vec![(span.text.clone(), Some(target.clone()))],
                None => plain_link_runs(&span.text),
            };
            let last = runs.len().saturating_sub(1);
            for (index, (piece, target)) in runs.into_iter().enumerate() {
                let mut w = text_width(&piece, size, span_bold);
                if index == last {
                    w += INLINE_BOLD_SLACK_PX;
                }
                x += w.max(INLINE_MIN_RUN_W_PX);
                if let Some(target) = target {
                    let key = stable_key("chat.link", &piece, &target, 0);
                    let label = tr_args("chat.inline.open_link", &[("target", Arg::Str(&target))]);
                    out = out.child(
                        El::text(piece, size, t().callout_note)
                            .then_if(span_bold, El::semibold)
                            .then_if(span.italic, El::italic)
                            .key(key)
                            .role("link")
                            .label(label)
                            .focusable(true)
                            .size(Size::Fixed(w.max(INLINE_MIN_RUN_W_PX)), Size::Fixed(line_h))
                            .on_press(move |s: &mut State| s.open_chat_link(&target)),
                    );
                } else {
                    // native-chat-markdown.css:1-8: bold stands out by weight alone, in the
                    // surrounding text color (`--chat-bold-foreground, currentColor`).
                    out = out.child(
                        El::text(piece, size, seg_color)
                            .then_if(span_bold, El::semibold)
                            .then_if(span.italic, El::italic)
                            .size(Size::Fixed(w.max(INLINE_MIN_RUN_W_PX)), Size::Fixed(line_h)),
                    );
                }
            }
        }
    }
    out
}

/// Plain text of `line` as `rich_line` draws it, and the x of every char boundary (`chars + 1`),
/// relative to the line's left edge. Mirrors `rich_line`'s run widths exactly.
pub(in crate::view) fn rich_line_boundaries(line: &str, size: f32) -> (String, Vec<f32>) {
    rich_line_boundaries_weighted(line, size, false)
}

pub(in crate::view) fn rich_line_boundaries_weighted(
    line: &str,
    size: f32,
    all_bold: bool,
) -> (String, Vec<f32>) {
    let mono_size = inline_code_size(size);
    let mut plain = String::new();
    let mut xs: Vec<f32> = Vec::new();
    let mut x = 0.0_f32;
    let mut end = 0.0_f32;
    for span in inline_spans(line) {
        if span.mono {
            x += chip_gap(x);
            let chip_w = (mono_width(&span.text, mono_size) + INLINE_CODE_EXTRA_W_PX)
                .ceil()
                .max(INLINE_CODE_MIN_W_PX);
            let label_w = mono_width(&span.text, mono_size).ceil();
            let slack = ((chip_w - 2.0 * INLINE_CODE_PAD_X_PX - label_w) * 0.5).max(0.0);
            let text_left = x + INLINE_CODE_PAD_X_PX + slack;
            let mut prefix = String::new();
            for ch in span.text.chars() {
                xs.push(text_left + mono_width(&prefix, mono_size));
                prefix.push(ch);
            }
            end = text_left + mono_width(&span.text, mono_size);
            x += (mono_width(&span.text, mono_size) + INLINE_CODE_EXTRA_W_PX)
                .ceil()
                .max(INLINE_CODE_MIN_W_PX);
        } else {
            let bold = span.bold || all_bold;
            let mut prefix = String::new();
            for ch in span.text.chars() {
                xs.push(x + text_width(&prefix, size, bold));
                prefix.push(ch);
            }
            end = x + text_width(&span.text, size, bold);
            x += (text_width(&span.text, size, bold) + INLINE_BOLD_SLACK_PX)
                .max(INLINE_MIN_RUN_W_PX);
        }
        plain.push_str(&span.text);
    }
    xs.push(end);
    (plain, xs)
}
