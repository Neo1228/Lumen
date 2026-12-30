//! Inline spans of one line: code, emphasis and links.

use super::Span;

/// One scanned unit of an inline line: a literal char or a `*`/`_` delimiter run.
enum Inline {
    Ch {
        ch: char,
        mono: bool,
        link: u16,
    },
    Delim {
        ch: char,
        /// Run length as written (rule of 3).
        orig: usize,
        /// Delimiter chars not consumed by an emphasis match; they print literally.
        left: usize,
        can_open: bool,
        can_close: bool,
        link: u16,
    },
}

/// `[label](target)` starting at `chars[at]` (a `[`): the index of the closing `]` and `)` and the
/// target. The label may hold code spans but no nested `[`; the target has no whitespace.
pub fn link_at(chars: &[char], at: usize) -> Option<(usize, usize, String)> {
    link_from(chars, at, &mut 0)
}

/// [`link_at`] within one left-to-right scan of a line. `stop` keeps where the last target search
/// ended, so many unclosed `[a](` do not each read the rest of the line. Start it at 0 and pass
/// increasing `at` values.
pub fn link_from(chars: &[char], at: usize, stop: &mut usize) -> Option<(usize, usize, String)> {
    if at > 0 && chars[at - 1].is_alphanumeric() {
        return None;
    }
    let mut index = at + 1;
    let mut mono = false;
    while let Some(&ch) = chars.get(index) {
        match ch {
            '`' => mono = !mono,
            '[' if !mono => return None,
            ']' if !mono => break,
            _ => {}
        }
        index += 1;
    }
    let close = index;
    if close == at + 1 || chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let from = close + 2;
    if *stop < from {
        *stop = chars[from..]
            .iter()
            .position(|&ch| ch == ')' || ch.is_whitespace())
            .map_or(chars.len(), |found| from + found);
    }
    let end = *stop;
    if end == from || chars.get(end) != Some(&')') {
        return None;
    }
    Some((close, end, chars[from..end].iter().collect()))
}

/// Hangul, kana and Han letters.
fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{1100}'..='\u{11FF}'
        | '\u{3040}'..='\u{30FF}'
        | '\u{3130}'..='\u{318F}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}')
}

fn is_punct(ch: char) -> bool {
    ch.is_ascii_punctuation() || (!ch.is_alphanumeric() && !ch.is_whitespace())
}

/// Inline spans: backtick code, `**bold**`, `*italic*`, `_italic_` (CommonMark flanking rules, so
/// `snake_case_name` and `2 * 3 * 4` stay literal; `***both***` is bold and italic).
pub fn inline_spans(line: &str) -> Vec<Span> {
    // Without a code, emphasis or link marker the line is one run, as written.
    if !line.contains(['`', '*', '_', '[']) {
        let run = (!line.is_empty()).then(|| Span {
            text: line.to_owned(),
            mono: false,
            bold: false,
            italic: false,
            link: None,
        });
        return run.into_iter().collect();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut nodes: Vec<Inline> = Vec::with_capacity(chars.len());
    let mut mono = false;
    let mut index = 0usize;
    let mut targets: Vec<String> = Vec::new();
    // Link in force: its target index (1-based), where its label ends and where the whole link ends.
    let mut link = 0u16;
    let (mut label_end, mut link_end) = (0usize, 0usize);
    let mut target_stop = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if link > 0 && index == label_end {
            index = link_end + 1;
            link = 0;
            continue;
        }
        if ch == '`' {
            mono = !mono;
            index += 1;
            continue;
        }
        if !mono
            && link == 0
            && ch == '['
            && targets.len() < usize::from(u16::MAX)
            && let Some((close, end, target)) = link_from(&chars, index, &mut target_stop)
        {
            targets.push(target);
            link = targets.len() as u16;
            (label_end, link_end) = (close, end);
            index += 1;
            continue;
        }
        if mono || (ch != '*' && ch != '_') {
            nodes.push(Inline::Ch { ch, mono, link });
            index += 1;
            continue;
        }
        let mut end = index;
        while chars.get(end) == Some(&ch) {
            end += 1;
        }
        let before = if index == 0 {
            None
        } else {
            chars.get(index - 1).copied()
        };
        let after = chars.get(end).copied();
        let before_ws = before.is_none_or(char::is_whitespace);
        let after_ws = after.is_none_or(char::is_whitespace);
        let before_punct = before.is_some_and(is_punct);
        let after_punct = after.is_some_and(is_punct);
        let left = !after_ws && (!after_punct || before_ws || before_punct);
        let mut right = !before_ws && (!before_punct || after_ws || after_punct);
        let mut left = left;
        // CJK text joins particles to a word, so `**"강조"**는` has no space to close on.
        // Such a letter beside a `*` run counts as a boundary.
        if ch == '*' {
            right |= !before_ws && after.is_some_and(is_cjk);
            left |= !after_ws && before.is_some_and(is_cjk);
        }
        let (can_open, can_close) = if ch == '*' {
            (left, right)
        } else {
            (
                left && (!right || before_punct),
                right && (!left || after_punct),
            )
        };
        nodes.push(Inline::Delim {
            ch,
            orig: end - index,
            left: end - index,
            can_open,
            can_close,
            link,
        });
        index = end;
    }
    let emphasis = resolve_emphasis(&mut nodes);
    collect_spans(&nodes, &targets, &emphasis)
}

/// Match the delimiter runs. Returns, for each node, one past the last node that the bold
/// (`[0]`) and italic (`[1]`) matches beginning there cover; empty when nothing matched. Ranges,
/// and a stack of openers, keep a line of any shape linear.
fn resolve_emphasis(nodes: &mut [Inline]) -> Vec<[usize; 2]> {
    let mut emphasis = Vec::new();
    // The earlier runs that can still open, `*` and `_` apart.
    let mut openers: [Vec<usize>; 2] = Default::default();
    // For each kind of closer (marker, whether it also opens, length modulo 3): how many of the
    // oldest openers the rule of 3 already refused, which it will do again.
    let mut floors = [[[0usize; 3]; 2]; 2];
    for closer in 0..nodes.len() {
        let Inline::Delim { ch: run, .. } = nodes[closer] else {
            continue;
        };
        let slot = usize::from(run == '_');
        while let Inline::Delim {
            orig: c_orig,
            left: c_left,
            can_open: c_open,
            can_close: true,
            ..
        } = nodes[closer]
        {
            if c_left == 0 {
                break;
            }
            let floor = &mut floors[slot][usize::from(c_open)][c_orig % 3];
            let found = openers[slot][*floor..].iter().rev().copied().find(|&at| {
                matches!(
                    nodes[at],
                    Inline::Delim { orig, can_close, .. }
                        if !((can_close || c_open)
                            && (orig + c_orig) % 3 == 0
                            && !(orig % 3 == 0 && c_orig % 3 == 0))
                )
            });
            let Some(opener) = found else {
                *floor = openers[slot].len();
                break;
            };
            let o_left = match nodes[opener] {
                Inline::Delim { left, .. } => left,
                Inline::Ch { .. } => break,
            };
            let strong = o_left >= 2 && c_left >= 2;
            let used = if strong { 2 } else { 1 };
            if let Inline::Delim { left, .. } = &mut nodes[opener] {
                *left -= used;
            }
            if let Inline::Delim { left, .. } = &mut nodes[closer] {
                *left -= used;
            }
            if emphasis.is_empty() {
                emphasis.resize(nodes.len(), [0; 2]);
            }
            let until = &mut emphasis[opener + 1][usize::from(!strong)];
            *until = closer.max(*until);
            // Runs between the two cannot pair with anything outside the match.
            for stack in &mut openers {
                while stack.last().is_some_and(|&at| at > opener) {
                    stack.pop();
                }
            }
            // A used-up opener is the newest one left.
            if o_left == used {
                openers[slot].pop();
            }
            for (stack, floors) in openers.iter().zip(&mut floors) {
                for floor in floors.iter_mut().flatten() {
                    *floor = stack.len().min(*floor);
                }
            }
        }
        if matches!(
            nodes[closer],
            Inline::Delim { can_open: true, left, .. } if left > 0
        ) {
            openers[slot].push(closer);
        }
    }
    emphasis
}

fn collect_spans(nodes: &[Inline], targets: &[String], emphasis: &[[usize; 2]]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    // Of the last span: one index compare instead of reading a long target for every char.
    let mut last_link = 0u16;
    let mut push = |text: &str, mono: bool, bold: bool, italic: bool, link: u16| {
        if text.is_empty() {
            return;
        }
        let target = usize::from(link)
            .checked_sub(1)
            .and_then(|at| targets.get(at));
        if let Some(last) = spans.last_mut()
            && last.mono == mono
            && last.bold == bold
            && last.italic == italic
            && (link == last_link || last.link.as_ref() == target)
        {
            last.text.push_str(text);
        } else {
            spans.push(Span {
                text: text.to_owned(),
                mono,
                bold,
                italic,
                link: target.cloned(),
            });
        }
        last_link = link;
    };
    let mut utf8 = [0u8; 4];
    let mut until = [0usize; 2];
    for (index, node) in nodes.iter().enumerate() {
        if let Some(starting) = emphasis.get(index) {
            until = [until[0].max(starting[0]), until[1].max(starting[1])];
        }
        let (bold, italic) = (index < until[0], index < until[1]);
        match node {
            Inline::Ch { ch, mono, link } => {
                push(ch.encode_utf8(&mut utf8), *mono, bold, italic, *link);
            }
            Inline::Delim { ch, left, link, .. } => {
                push(&ch.to_string().repeat(*left), false, bold, italic, *link);
            }
        }
    }
    spans
}
