//! Natural text widths from glyph advances, and greedy word wrap.

use super::*;
use crate::view::theme::{FS_BODY as BODY, FS_SMALL as SMALL};

/// Advance of printable ASCII (`0x20..=0x7e`) in the embedded sans at 13 px (measured with
/// `the_glyph_table_matches_the_embedded_font` in `estimate.rs`).
#[rustfmt::skip]
pub(super) const ASCII_13: [f32; 95] = [
    3.25, 2.77, 4.50, 6.21, 8.18, 10.43, 8.06, 2.31, 3.56, 3.56, 5.59, 7.25,
    2.61, 5.45, 2.61, 4.90, 8.75, 4.49, 8.05, 7.97, 7.99, 8.14, 7.71, 7.07,
    7.85, 7.71, 3.86, 3.86, 7.07, 7.02, 7.07, 7.27, 11.78, 8.68, 8.74, 9.14,
    9.17, 7.71, 7.42, 9.10, 9.02, 3.26, 7.38, 8.07, 7.16, 11.15, 9.41, 9.61,
    8.20, 9.53, 8.74, 8.32, 7.30, 8.96, 8.54, 12.16, 7.88, 7.74, 7.07, 4.51,
    5.91, 4.51, 5.54, 7.24, 3.22, 7.16, 7.61, 6.97, 7.61, 7.17, 4.09, 7.60,
    7.48, 2.92, 3.25, 7.04, 3.34, 11.15, 7.30, 7.32, 7.61, 7.61, 4.42, 6.63,
    4.26, 7.48, 6.97, 10.65, 7.10, 6.98, 6.78, 5.06, 3.43, 5.06, 6.80,
];

/// Natural width of a piece of text and what the wrap needs to know about it.
#[derive(Clone, Copy, Default)]
pub(super) struct Ink {
    pub(super) px: f32,
    /// Part of `px` that is CJK / Hangul.
    pub(super) wide: f32,
    pub(super) words: u32,
    /// Widest run of non-space glyphs (a URL, a Chinese sentence): it breaks only when it is
    /// wider than the hard width of the lane.
    pub(super) longest: f32,
}

impl Ink {
    pub(super) fn add(&mut self, other: Ink) {
        self.px += other.px;
        self.wide += other.wide;
        self.words += other.words;
        self.longest = self.longest.max(other.longest);
    }

    /// Greedy wrap loses about half an average word at each line end; a text that is one long
    /// word (URL, base64) breaks anywhere and loses nothing.
    pub(super) fn slack(&self) -> f32 {
        if self.words <= 1 {
            0.0
        } else {
            (self.px / self.words as f32 * 0.55).clamp(3.0, 40.0)
        }
    }
}

pub(super) fn is_wide(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x1100..=0x11ff
            | 0x3130..=0x318f
            | 0xac00..=0xd7a3
            | 0x2e80..=0x9fff
            | 0xf900..=0xfaff
            | 0xfe30..=0xfe4f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f300..=0x1faff
            | 0x20000..=0x3ffff
    )
}

/// Advance of a non-ASCII glyph at body size, measured once per thread through the same
/// font system the layout uses. A host without a CJK fallback picks a different face (and
/// different advance) than macOS; measuring here keeps the estimate matched to what is drawn.
pub(super) fn measured_advance(ch: char) -> f32 {
    thread_local! {
        static ADVANCES: RefCell<HashMap<char, f32>> = RefCell::new(HashMap::new());
    }
    ADVANCES.with(|cache| {
        if let Some(width) = cache.borrow().get(&ch).copied() {
            return width;
        }
        let mut buffer = [0u8; 4];
        let width = text_width(ch.encode_utf8(&mut buffer), BODY, false);
        cache.borrow_mut().insert(ch, width);
        width
    })
}

pub(super) fn glyph(ch: char, scale: f32) -> (f32, bool) {
    let code = u32::from(ch);
    if (0x20..=0x7e).contains(&code) {
        return (ASCII_13[(code - 0x20) as usize] * scale, false);
    }
    if code <= 0x1f || code == 0x7f {
        return (0.0, false);
    }
    (measured_advance(ch) * scale, is_wide(ch))
}

/// Natural width of inline markdown at `size`: `` `code` `` spans are monospace chips, `*`
/// emphasis markers print nothing, whitespace separates words.
pub(super) fn ink(text: &str, size: f32) -> Ink {
    ink_words(text, size, None)
}

/// `ink`, also listing the width of every word (`split_inline_words`: whitespace separates
/// words except inside a backtick span).
pub(super) fn ink_words(text: &str, size: f32, words: Option<&mut Vec<f32>>) -> Ink {
    ink_words_plain(&without_link_targets(text), size, words)
}

/// `[label](target)` as `label`: the target takes no room on the line.
pub(super) fn without_link_targets(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("](") {
        return std::borrow::Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    // One shared search position keeps many unclosed `[a](` linear.
    let mut stop = 0usize;
    while index < chars.len() {
        if chars[index] == '['
            && let Some((close, end, _)) = crate::markdown::link_from(&chars, index, &mut stop)
        {
            out.extend(&chars[index + 1..close]);
            index = end + 1;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    std::borrow::Cow::Owned(out)
}

pub(super) fn ink_words_plain(text: &str, size: f32, mut words: Option<&mut Vec<f32>>) -> Ink {
    let scale = size / BODY;
    let mut out = Ink::default();
    let mut mono = false;
    let mut in_word = false;
    let mut word_start = 0.0_f32;
    for ch in text.chars() {
        match ch {
            '`' => {
                mono = !mono;
                if mono {
                    out.px += CHIP_PAD;
                }
                if !in_word {
                    out.words += 1;
                    in_word = true;
                    word_start = out.px;
                }
            }
            '*' if !mono => {}
            _ if ch.is_whitespace() && !mono => {
                if in_word {
                    out.longest = out.longest.max(out.px - word_start);
                    if let Some(list) = words.as_deref_mut() {
                        list.push(out.px - word_start);
                    }
                }
                let (width, _) = glyph(' ', scale);
                out.px += width;
                in_word = false;
            }
            _ => {
                if !in_word {
                    out.words += 1;
                    in_word = true;
                    word_start = out.px;
                }
                if mono {
                    out.px += (if is_wide(ch) { MONO_WIDE_12 } else { MONO_12 }) * scale;
                } else {
                    let (width, wide) = glyph(ch, scale);
                    out.px += width;
                    if wide {
                        out.wide += width;
                    }
                }
            }
        }
    }
    if in_word {
        out.longest = out.longest.max(out.px - word_start);
        if let Some(list) = words {
            list.push(out.px - word_start);
        }
    }
    out
}

pub(super) fn mono_px(line: &str, size: f32) -> f32 {
    let scale = size / SMALL;
    line.chars()
        .take(8000)
        .map(|ch| (if is_wide(ch) { MONO_WIDE_12 } else { MONO_12 }) * scale)
        .sum()
}

pub(super) fn lines_in(px: f32, slack: f32, avail: f32) -> f32 {
    if px <= avail {
        return 1.0;
    }
    let effective = (avail - slack.min(avail * 0.3)).max(1.0);
    (px / effective + LINE_EXTRA).max(2.0)
}

/// Width of `text` with markup removed, in the proportional font, and its longest
/// whitespace-separated word.
pub(super) fn plain_ink(text: &str, size: f32) -> (f32, f32) {
    let scale = size / BODY;
    let (mut px, mut longest, mut word) = (0.0_f32, 0.0_f32, 0.0_f32);
    for ch in text.chars() {
        if ch == '`' || ch == '*' {
            continue;
        }
        let (width, _) = glyph(ch, scale);
        px += width;
        if ch.is_whitespace() {
            longest = longest.max(word);
            word = 0.0;
        } else {
            word += width;
        }
    }
    (px, longest.max(word))
}

/// Lines a greedy wrap puts `words` into, `avail` wide; a word wider than `avail` is cut.
pub(super) fn wrap_words(words: &[f32], space: f32, avail: f32) -> f32 {
    let (mut lines, mut line) = (1.0_f32, 0.0_f32);
    for &word in words {
        let fits = if line > 0.0 {
            line + space + word
        } else {
            word
        };
        if fits <= avail {
            line = fits;
            continue;
        }
        if line > 0.0 {
            lines += 1.0;
        }
        if word <= avail {
            line = word;
        } else {
            let chunks = (word / avail).ceil();
            lines += chunks - 1.0;
            line = word - (chunks - 1.0) * avail;
        }
    }
    lines
}
