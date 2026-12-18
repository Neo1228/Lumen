//! `CTRL-A` / `CTRL-X`: add to or subtract from the number at or after the cursor (`:help CTRL-A`,
//! `:help 'nrformats'`), and the same on every line of a Visual selection (`v_CTRL-A`, `v_g_CTRL-A`).
//!
//! The scan follows Vim's `do_addsub`: a hex or binary number is recognised from any of its
//! digits, a decimal number from the first digit at or after the cursor, and a `-` right before the
//! digits makes the number negative (decimal only). Leading zeros are kept in width.

use super::super::VisualKind;
use super::super::buffer::Buffer;
use super::{Cx, Vim, ops};
use crate::vim::NumberFormats;

/// What one line change did.
struct Changed {
    /// Offset of the last character of the new number.
    last: usize,
}

fn byte_at(line: &[u8], at: usize) -> u8 {
    line.get(at).copied().unwrap_or(0)
}

fn is_bdigit(byte: u8) -> bool {
    matches!(byte, b'0' | b'1')
}

fn is_odigit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'7')
}

/// What `vim_str2nr` reads at the start of `text`.
struct Parsed {
    /// The prefix letter (`b B x X`), `'0'` for octal, 0 for decimal.
    pre: u8,
    /// Bytes consumed, a leading `-` included.
    length: usize,
    value: u64,
}

fn parse_number(text: &[u8], formats: NumberFormats, max_len: usize) -> Parsed {
    let text = &text[..text.len().min(max_len)];
    let (negative, body) = match text.first() {
        Some(b'-') => (1, &text[1..]),
        _ => (0, text),
    };
    let mut pre = 0u8;
    let mut skip = 0usize;
    if body.first() == Some(&b'0') && body.len() > 1 && !matches!(body[1], b'8' | b'9') {
        let next = body[1];
        let bin = formats.bin
            && matches!(next, b'b' | b'B')
            && body.get(2).is_some_and(|b| is_bdigit(*b));
        let hex = formats.hex
            && matches!(next, b'x' | b'X')
            && body.get(2).is_some_and(u8::is_ascii_hexdigit);
        if bin || hex {
            pre = next;
            skip = 2;
        } else if formats.octal {
            // Octal only when a digit follows the zero and every digit is 0-7 (`0`, `08` are
            // decimal).
            let digits = body.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 1 && body[..digits].iter().all(|b| is_odigit(*b)) {
                pre = b'0';
                skip = 1;
            }
        }
    }
    let radix: u64 = match pre {
        b'b' | b'B' => 2,
        b'x' | b'X' => 16,
        b'0' => 8,
        _ => 10,
    };
    let mut value = 0u64;
    let mut used = skip;
    while let Some(byte) = body.get(used) {
        let Some(digit) = char::from(*byte).to_digit(radix as u32) else {
            break;
        };
        value = value
            .checked_mul(radix)
            .and_then(|v| v.checked_add(u64::from(digit)))
            .unwrap_or(u64::MAX);
        used += 1;
    }
    Parsed {
        pre,
        length: negative + used,
        value,
    }
}

/// Add `amount` (negative to subtract) to the number found in `line_start..line_end` from byte
/// `from`; `limit` is the end of the part a Visual selection allows. Returns what changed.
#[allow(
    clippy::too_many_arguments,
    reason = "the scan state of one `do_addsub` call, kept flat like Vim's"
)]
fn add_sub(
    buf: &mut Buffer,
    line_start: usize,
    from: usize,
    limit: Option<usize>,
    amount: i64,
    visual: bool,
    formats: NumberFormats,
    was_positive_out: &mut bool,
) -> Option<Changed> {
    let line_end = buf.line_end(line_start);
    let line: Vec<u8> = buf.text.as_bytes()[line_start..line_end].to_vec();
    let pos = from - line_start;
    let end_limit = limit.map_or(line.len(), |end| (end - line_start).min(line.len()));
    let at = |i: usize| byte_at(&line, i);
    let mut col = pos;
    let mut negative = false;
    let mut was_positive = true;
    if visual {
        while col < end_limit
            && !at(col).is_ascii_digit()
            && !(formats.alpha && at(col).is_ascii_alphabetic())
        {
            col += 1;
        }
        if col >= end_limit {
            return None;
        }
        if col > pos && at(col - 1) == b'-' && !formats.unsigned {
            negative = true;
            was_positive = false;
        }
    } else {
        if formats.bin {
            while col > 0 && is_bdigit(at(col)) {
                col -= 1;
            }
        }
        if formats.hex {
            while col > 0 && at(col).is_ascii_hexdigit() {
                col -= 1;
            }
        }
        if formats.bin
            && formats.hex
            && !(col > 0
                && matches!(at(col), b'x' | b'X')
                && at(col - 1) == b'0'
                && at(col + 1).is_ascii_hexdigit())
        {
            col = pos;
            while col > 0 && at(col).is_ascii_digit() {
                col -= 1;
            }
        }
        if (formats.hex
            && col > 0
            && matches!(at(col), b'x' | b'X')
            && at(col - 1) == b'0'
            && at(col + 1).is_ascii_hexdigit())
            || (formats.bin
                && col > 0
                && matches!(at(col), b'b' | b'B')
                && at(col - 1) == b'0'
                && is_bdigit(at(col + 1)))
        {
            col -= 1;
        } else {
            col = pos;
            while col < line.len()
                && !at(col).is_ascii_digit()
                && !(formats.alpha && at(col).is_ascii_alphabetic())
            {
                col += 1;
            }
            while col > 0
                && at(col - 1).is_ascii_digit()
                && !(formats.alpha && at(col).is_ascii_alphabetic())
            {
                col -= 1;
            }
        }
    }
    let first = at(col);
    if !first.is_ascii_digit() && !(formats.alpha && first.is_ascii_alphabetic()) {
        return None;
    }
    if formats.alpha && first.is_ascii_alphabetic() {
        let (low, high) = if first.is_ascii_uppercase() {
            (b'A', b'Z')
        } else {
            (b'a', b'z')
        };
        let moved = i64::from(first) + amount;
        let new = moved.clamp(i64::from(low), i64::from(high));
        let at_offset = line_start + col;
        buf.replace(at_offset..at_offset + 1, &char::from(new as u8).to_string());
        return Some(Changed { last: at_offset });
    }
    if !visual && col > 0 && at(col - 1) == b'-' && !formats.unsigned {
        col -= 1;
        negative = true;
    }
    let max_len = if visual {
        end_limit.saturating_sub(col)
    } else {
        usize::MAX
    };
    let parsed = parse_number(&line[col..], formats, max_len);
    let mut length = parsed.length;
    if parsed.pre != 0 && negative {
        // A `-` before a hex, octal or binary number is not a sign.
        col += 1;
        length -= 1;
        negative = false;
    }
    let mut subtract = amount < 0;
    if negative {
        subtract = !subtract;
    }
    let step = amount.unsigned_abs();
    let old = parsed.value;
    let mut n = if subtract {
        old.wrapping_sub(step)
    } else {
        old.wrapping_add(step)
    };
    if parsed.pre == 0 {
        if subtract {
            if n > old {
                n = 1u64.wrapping_add(n ^ u64::MAX);
                negative = !negative;
            }
        } else if n < old {
            n ^= u64::MAX;
            negative = !negative;
        }
        if n == 0 {
            negative = false;
        }
    }
    if formats.unsigned && negative {
        n = if subtract { 0 } else { u64::MAX };
        negative = false;
    }
    if visual && !was_positive && !negative && col > 0 {
        // The `-` goes away with the sign.
        col -= 1;
        length += 1;
    }
    let number_start = line_start + col;
    let old_text = &line[col..(col + length).min(line.len())];
    let mut hex_upper = false;
    for byte in old_text {
        if byte.is_ascii_alphabetic() {
            hex_upper = byte.is_ascii_uppercase();
        }
    }
    if old_text.first() == Some(&b'-') {
        length -= 1;
    }
    let mut out = String::new();
    if negative && (!visual || was_positive) {
        out.push('-');
    }
    if parsed.pre != 0 {
        out.push('0');
        length = length.saturating_sub(1);
    }
    if matches!(parsed.pre, b'b' | b'B' | b'x' | b'X') {
        out.push(char::from(parsed.pre));
        length = length.saturating_sub(1);
    }
    let digits = match parsed.pre {
        b'b' | b'B' => format!("{n:b}"),
        b'0' => format!("{n:o}"),
        b'x' | b'X' if hex_upper => format!("{n:X}"),
        b'x' | b'X' => format!("{n:x}"),
        _ => n.to_string(),
    };
    length = length.saturating_sub(digits.len());
    if first == b'0' && !(formats.octal && parsed.pre == 0) {
        out.push_str(&"0".repeat(length));
    }
    out.push_str(&digits);
    let old_len = old_text.len();
    buf.replace(number_start..number_start + old_len, &out);
    *was_positive_out = was_positive;
    Some(Changed {
        last: number_start + out.len().saturating_sub(1),
    })
}

impl Vim {
    /// `CTRL-A` / `CTRL-X` in Normal mode: `count` added to the number under or after the cursor.
    pub(super) fn increment(&mut self, subtract: bool, cx: &mut Cx<'_>) {
        let amount = i64::try_from(self.count_or_one()).unwrap_or(i64::MAX);
        let amount = if subtract { -amount } else { amount };
        let line_start = cx.buf.line_start(cx.buf.cursor);
        let mut was_positive = true;
        let formats = self.opts.number_formats;
        match add_sub(
            cx.buf,
            line_start,
            cx.buf.cursor,
            None,
            amount,
            false,
            formats,
            &mut was_positive,
        ) {
            Some(changed) => {
                cx.buf.cursor = changed.last;
                self.complete(true);
            }
            None => self.cancel_pending(),
        }
    }

    /// `CTRL-A` / `CTRL-X` / `g CTRL-A` / `g CTRL-X` on a Visual selection: every line's first
    /// number; `progressive` adds one more `count` per line that changed.
    pub(super) fn visual_increment(&mut self, subtract: bool, progressive: bool, cx: &mut Cx<'_>) {
        let Some(visual) = self.visual else {
            self.cancel_pending();
            return;
        };
        let count = i64::try_from(self.count_or_one()).unwrap_or(i64::MAX);
        let spans = ops::visual_spans(cx.buf, visual);
        let linewise = visual.kind == VisualKind::Line;
        let shape = ops::shape_of_visual(cx.buf, visual);
        let formats = self.opts.number_formats;
        // (line, byte offset of the part inside its line, its length), taken before any change.
        let mut rows: Vec<(usize, usize, usize)> = Vec::new();
        for span in &spans {
            // A charwise or linewise selection is one span over several lines: cut it per line.
            let mut from = span.start;
            loop {
                let line_end = cx.buf.line_end(from);
                let to = span.end.min(line_end);
                rows.push((
                    cx.buf.line_of(from),
                    from - cx.buf.line_start(from),
                    to.saturating_sub(from),
                ));
                if line_end + 1 >= span.end {
                    break;
                }
                from = line_end + 1;
            }
        }
        let first = spans.first().map_or(0, |s| s.start);
        let first_line = cx.buf.line_of(first);
        let first_col = cx.buf.column(first);
        self.leave_visual_keep(cx);
        let mut amount = count;
        let mut changed_lines = 0usize;
        for (line, inside, len) in rows {
            let start = cx.buf.offset_of_line(line);
            let limit = if linewise {
                None
            } else {
                Some(start + inside + len)
            };
            let signed = if subtract { -amount } else { amount };
            let mut was_positive = true;
            if add_sub(
                cx.buf,
                start,
                start + inside,
                limit,
                signed,
                true,
                formats,
                &mut was_positive,
            )
            .is_some()
            {
                changed_lines += 1;
                if progressive {
                    amount += count;
                }
            }
        }
        cx.buf.cursor = cx
            .buf
            .at_column(cx.buf.offset_of_line(first_line), first_col);
        if changed_lines > 2 {
            self.message = Some(format!("{changed_lines} lines changed"));
        }
        self.complete_visual_public(true, shape);
    }
}
