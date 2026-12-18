//! Sentences (`:help sentence`): the `(` and `)` motions and the `is` / `as` text objects.
//!
//! The scan is Vim's `findsent` / `current_sent`: a sentence ends at `.`, `!` or `?` followed by
//! any number of `)`, `]`, `"`, `'` and then a space, a tab or the end of the line; an empty line or
//! a form feed starts a new sentence too. Positions are (line, byte column), and a column equal to
//! the line length is the "NUL" after the last character, which Vim's scan visits.

use super::buffer::Buffer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Pos {
    line: usize,
    col: usize,
}

struct Doc<'a> {
    lines: Vec<&'a str>,
}

const CLOSERS: &str = ")]\"'";
const STOPS: &str = ".!?)]\"'";

impl<'a> Doc<'a> {
    fn new(buf: &'a Buffer) -> Self {
        let text = buf.text.strip_suffix('\n').unwrap_or(&buf.text);
        Self {
            lines: text.split('\n').collect(),
        }
    }

    fn pos_of(&self, buf: &Buffer, offset: usize) -> Pos {
        let offset = offset.min(buf.text.len());
        let line = buf.line_of(offset).min(self.lines.len() - 1);
        let col = (offset - buf.line_start(offset)).min(self.lines[line].len());
        Pos { line, col }
    }

    fn offset_of(&self, buf: &Buffer, pos: Pos) -> usize {
        buf.offset_of_line(pos.line) + pos.col.min(self.lines[pos.line].len())
    }

    /// The character at `pos`; `'\0'` at the end of a line (Vim's NUL).
    fn at(&self, pos: Pos) -> char {
        self.lines[pos.line][pos.col.min(self.lines[pos.line].len())..]
            .chars()
            .next()
            .unwrap_or('\0')
    }

    fn empty(&self, line: usize) -> bool {
        self.lines[line].is_empty()
    }

    /// `startPS(line, NUL, FALSE)`: an empty line or a form feed starts a paragraph or section.
    fn starts_paragraph(&self, line: usize) -> bool {
        self.lines[line].is_empty() || self.lines[line].starts_with('\u{c}')
    }

    /// Vim's `inc`: next character; 2 on reaching the end of a line, 1 on a new line, -1 at the end.
    fn inc(&self, pos: &mut Pos) -> i32 {
        let line = self.lines[pos.line];
        if pos.col < line.len() {
            let width = line[pos.col..].chars().next().map_or(1, char::len_utf8);
            pos.col += width;
            return if pos.col < line.len() { 0 } else { 2 };
        }
        if pos.line + 1 < self.lines.len() {
            pos.line += 1;
            pos.col = 0;
            return 1;
        }
        -1
    }

    /// `incl`: like `inc`, but skips the NUL at the end of a non-empty line.
    fn incl(&self, pos: &mut Pos) -> i32 {
        let mut r = self.inc(pos);
        if r >= 1 && pos.col > 0 {
            r = self.inc(pos);
        }
        r
    }

    fn dec(&self, pos: &mut Pos) -> i32 {
        if pos.col > 0 {
            let line = self.lines[pos.line];
            pos.col = line[..pos.col]
                .char_indices()
                .next_back()
                .map_or(0, |(at, _)| at);
            return 0;
        }
        if pos.line > 0 {
            pos.line -= 1;
            pos.col = self.lines[pos.line].len();
            return 1;
        }
        -1
    }

    fn decl(&self, pos: &mut Pos) -> i32 {
        let mut r = self.dec(pos);
        if r == 1 && pos.col > 0 {
            r = self.dec(pos);
        }
        r
    }

    /// `findsent`: move `pos` `count` sentences. False when it cannot.
    fn find_sentence(&self, pos: &mut Pos, forward: bool, mut count: usize) -> bool {
        let mut here = *pos;
        let step = |doc: &Self, p: &mut Pos| {
            if forward { doc.incl(p) } else { doc.decl(p) }
        };
        while count > 0 {
            count -= 1;
            let mut noskip = false;
            let mut found = false;
            let c = self.at(here);
            if c == '\0' {
                loop {
                    if step(self, &mut here) == -1 {
                        break;
                    }
                    if self.at(here) != '\0' {
                        break;
                    }
                }
                if forward {
                    found = true;
                }
            } else if forward && here.col == 0 && self.starts_paragraph(here.line) {
                if here.line + 1 >= self.lines.len() {
                    return false;
                }
                here.line += 1;
                found = true;
            } else if !forward {
                self.decl(&mut here);
            }
            if !found {
                // Go back over white space and punctuation to the sentence's last word.
                let mut found_dot = false;
                loop {
                    let c = self.at(here);
                    if !(c == ' ' || c == '\t' || STOPS.contains(c) && c != '\0') {
                        break;
                    }
                    let mut tpos = here;
                    if self.decl(&mut tpos) == -1 || (self.empty(tpos.line) && forward) {
                        break;
                    }
                    if found_dot {
                        break;
                    }
                    if matches!(c, '.' | '!' | '?') {
                        found_dot = true;
                    }
                    if CLOSERS.contains(c)
                        && !(STOPS.contains(self.at(tpos)) && self.at(tpos) != '\0')
                    {
                        break;
                    }
                    self.decl(&mut here);
                }
                let start_line = here.line;
                loop {
                    let c = self.at(here);
                    if c == '\0' || (here.col == 0 && self.starts_paragraph(here.line)) {
                        if !forward && here.line != start_line {
                            here.line += 1;
                            here.col = 0;
                        }
                        break;
                    }
                    if matches!(c, '.' | '!' | '?') {
                        let mut tpos = here;
                        let mut next;
                        let mut ended = false;
                        loop {
                            if self.inc(&mut tpos) == -1 {
                                ended = true;
                                next = '\0';
                                break;
                            }
                            next = self.at(tpos);
                            if !(next != '\0' && CLOSERS.contains(next)) {
                                break;
                            }
                        }
                        if ended || next == ' ' || next == '\t' || next == '\0' {
                            here = tpos;
                            if self.at(here) == '\0' {
                                self.inc(&mut here);
                            }
                            break;
                        }
                    }
                    if step(self, &mut here) == -1 {
                        if count > 0 {
                            return false;
                        }
                        noskip = true;
                        break;
                    }
                }
            }
            // Skip white space after the sentence start.
            while !noskip && matches!(self.at(here), ' ' | '\t') {
                if self.incl(&mut here) == -1 {
                    break;
                }
            }
        }
        *pos = here;
        true
    }

    /// Back to the start of the white space or word before `pos` (Vim's `find_first_blank`).
    fn first_blank(&self, pos: &mut Pos) {
        while self.decl(pos) != -1 {
            let c = self.at(*pos);
            if c != ' ' && c != '\t' {
                self.incl(pos);
                break;
            }
        }
    }

    /// `findsent_forward`: skip `count / 2` sentences and as many gaps between them.
    fn sentences_forward(&self, cursor: &mut Pos, mut count: usize, mut at_start: bool) {
        while count > 0 {
            count -= 1;
            self.find_sentence(cursor, true, 1);
            if at_start {
                self.first_blank(cursor);
            }
            if count == 0 || at_start {
                self.decl(cursor);
            }
            at_start = !at_start;
        }
    }
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Offset reached by `(` (`forward` false) or `)` from `from`, `count` sentences away.
pub(super) fn find(buf: &Buffer, from: usize, forward: bool, count: usize) -> Option<usize> {
    let doc = Doc::new(buf);
    let mut pos = doc.pos_of(buf, from);
    doc.find_sentence(&mut pos, forward, count.max(1))
        .then(|| doc.offset_of(buf, pos))
}

/// What `is` / `as` select.
pub(super) struct Selected {
    /// Start of the selection.
    pub start: usize,
    /// End: exclusive for an operator (`inclusive` false), the last character when `inclusive`.
    pub end: usize,
    pub inclusive: bool,
}

/// The sentence object at the cursor for an operator (`current_sent` outside Visual mode), or for
/// Visual mode: `visual` is the anchor when a selection is already there; the result then holds the
/// new anchor in `start` and the new cursor in `end`.
pub(super) fn object(
    buf: &Buffer,
    around: bool,
    count: usize,
    visual: Option<usize>,
) -> Option<Selected> {
    let doc = Doc::new(buf);
    let mut start_pos = doc.pos_of(buf, buf.cursor);
    let mut pos = start_pos;
    let mut cursor = start_pos;
    doc.find_sentence(&mut cursor, true, 1);
    let selection = visual.map(|anchor| doc.pos_of(buf, anchor));
    let mut count = count.max(1);

    if let Some(anchor) = selection
        && anchor != start_pos
    {
        // Extend the selection.
        if start_pos < anchor {
            let mut at_start = true;
            doc.decl(&mut pos);
            while pos < cursor {
                if !is_blank(doc.at(pos)) {
                    at_start = false;
                    break;
                }
                doc.incl(&mut pos);
            }
            if !at_start {
                doc.find_sentence(&mut cursor, false, 1);
                if cursor == start_pos {
                    at_start = true;
                } else {
                    doc.find_sentence(&mut cursor, true, 1);
                }
            }
            if around {
                count *= 2;
            }
            while count > 0 {
                count -= 1;
                if at_start {
                    doc.first_blank(&mut cursor);
                }
                let c = doc.at(cursor);
                if !at_start || (!around && !is_blank(c)) {
                    doc.find_sentence(&mut cursor, false, 1);
                }
                at_start = !at_start;
            }
        } else {
            doc.incl(&mut pos);
            let mut at_start = true;
            if pos != cursor {
                at_start = false;
                while pos < cursor {
                    if !is_blank(doc.at(pos)) {
                        at_start = true;
                        break;
                    }
                    doc.incl(&mut pos);
                }
                if at_start {
                    doc.find_sentence(&mut cursor, false, 1);
                } else {
                    cursor = start_pos;
                }
            }
            if around {
                count *= 2;
            }
            doc.sentences_forward(&mut cursor, count, at_start);
        }
        return Some(Selected {
            start: doc.offset_of(buf, anchor),
            end: doc.offset_of(buf, cursor),
            inclusive: true,
        });
    }

    // Started on blanks just before the next sentence?
    while is_blank(doc.at(pos)) {
        if doc.incl(&mut pos) == -1 {
            break;
        }
    }
    let start_blank = pos == cursor;
    if start_blank {
        doc.first_blank(&mut start_pos);
    } else {
        doc.find_sentence(&mut cursor, false, 1);
        start_pos = cursor;
    }
    let mut ncount = if around {
        count * 2
    } else if start_blank {
        count - 1
    } else {
        count
    };
    if ncount > 0 {
        doc.sentences_forward(&mut cursor, ncount, true);
    } else {
        doc.decl(&mut cursor);
        ncount = 0;
    }
    let _ = ncount;
    if around {
        if start_blank {
            doc.first_blank(&mut cursor);
            if is_blank(doc.at(cursor)) {
                doc.decl(&mut cursor);
            }
        } else if !is_blank(doc.at(cursor)) {
            doc.first_blank(&mut start_pos);
        }
    }
    if selection.is_some() {
        if start_pos == cursor {
            // Stuck on a single blank before a sentence: grow it like an extension.
            return None;
        }
        return Some(Selected {
            start: doc.offset_of(buf, start_pos),
            end: doc.offset_of(buf, cursor),
            inclusive: true,
        });
    }
    // Include a line break after the sentence, if there is one.
    let inclusive = doc.incl(&mut cursor) == -1;
    Some(Selected {
        start: doc.offset_of(buf, start_pos),
        end: doc.offset_of(buf, cursor),
        inclusive,
    })
}
