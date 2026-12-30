//! Motions that jump: search repeats and marks.

use super::*;

/// `n` / `N`, with the search offset applied.
pub(super) fn search_next(buf: &Buffer, reverse: bool, ctx: &MotionCtx<'_>) -> Option<Landing> {
    let from = buf.cursor;
    let count = ctx.count.unwrap_or(1).max(1);
    let (finder, forward) = ctx.search?;
    let forward = forward != reverse;
    let by_end = matches!(ctx.search_offset, Some(SearchOffset::End(_)));
    let mut at = from;
    let mut wrapped = false;
    let mut last = None;
    for _ in 0..count {
        // A character offset moves the place the search starts from the other way, so
        // that `n` does not find the same match again.
        let mut before_start = false;
        let start = match ctx.search_offset {
            Some(SearchOffset::Start(n) | SearchOffset::End(n)) if n != 0 => {
                // Moving back past the start of the text puts the search before it.
                before_start = n > 0 && buf.text[..at].chars().count() < n as usize;
                shift_chars(buf, at, -n)
            }
            _ => at,
        };
        let step = if forward {
            let after = if before_start {
                0
            } else if buf.char_at(start).is_some() {
                buf.next_offset(start).max(start + 1)
            } else {
                start + 1
            };
            finder.next_by(&buf.text, after.min(buf.len() + 1), by_end, true)
        } else {
            finder.previous_by(&buf.text, start, by_end, true)
        };
        let (found, did_wrap) = step?;
        if did_wrap && !ctx.wrap_scan {
            return None;
        }
        wrapped |= did_wrap;
        at = if by_end {
            last_char_of(buf, &found)
        } else {
            found.start
        };
        last = Some(found);
    }
    let found = last?;
    let landing = Landing {
        jump: true,
        wrapped,
        ..Landing::at(found.start)
    };
    Some(match ctx.search_offset {
        None => landing,
        Some(SearchOffset::Start(n)) => Landing {
            offset: shift_chars(buf, found.start, n),
            ..landing
        },
        Some(SearchOffset::End(n)) => Landing {
            offset: shift_chars(buf, buf.prev_offset(found.end.max(1)).max(found.start), n),
            inclusive: true,
            ..landing
        },
        Some(SearchOffset::Line(n)) => {
            let line = buf.line_of(found.start) as isize + n;
            let line = line.clamp(0, buf.line_count() as isize - 1) as usize;
            Landing {
                offset: buf.first_nonblank(buf.offset_of_line(line)),
                linewise: true,
                ..landing
            }
        }
    })
}

/// Where a mark leads.
pub(super) fn mark_landing(buf: &Buffer, name: char, exact: bool, jump: bool) -> Option<Landing> {
    // The `'` mark starts at the first line, as Vim's previous-context mark does.
    let at = buf
        .mark(name)
        .or_else(|| (name == '\'').then_some(0))?
        .min(buf.len());
    let at = if name == '>' && buf.marks.gt_at_line_end {
        buf.line_end(at)
    } else {
        at
    };
    if exact {
        Some(Landing {
            jump,
            ..Landing::at(at)
        })
    } else {
        Some(Landing {
            jump,
            ..Landing::lines(buf.first_nonblank(buf.line_start(at)))
        })
    }
}
