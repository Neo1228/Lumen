//! Line-oriented Ex commands: `:sort`, `:move`, `:copy`, `:retab`, alignment.

use super::super::super::ex::{self, RangeSpec};
use super::super::ops;
use super::super::{Cx, Vim};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Decimal,
    Float,
    Hex,
    Octal,
    Binary,
}

struct SortFlags {
    kind: Kind,
    unique: bool,
    fold: bool,
    on_match: bool,
    pattern: Option<String>,
}

/// The number a line sorts on: the first run of digits, with a sign, from the first one on.
fn sort_number(key: &str, kind: Kind) -> Option<f64> {
    let text = key;
    let find = |valid: fn(char) -> bool| -> Option<&str> {
        let at = text.find(valid)?;
        let negative = kind == Kind::Decimal && at > 0 && text[..at].ends_with('-');
        let run = text[at..]
            .find(|c| !valid(c))
            .map_or(text.len(), |n| at + n);
        let from = if negative { at - 1 } else { at };
        Some(&text[from..run])
    };
    match kind {
        Kind::Decimal => find(|c| c.is_ascii_digit())?.parse::<f64>().ok(),
        Kind::Float => {
            let at = text.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.')?;
            let run = text[at..]
                .find(|c: char| !(c.is_ascii_digit() || "-+.eE".contains(c)))
                .map_or(text.len(), |n| at + n);
            text[at..run].parse().ok()
        }
        Kind::Hex => {
            let digits = find(|c| c.is_ascii_hexdigit())?;
            let digits = digits.trim_start_matches("0x").trim_start_matches("0X");
            i64::from_str_radix(digits.trim_start_matches('-'), 16)
                .ok()
                .map(|n| n as f64)
        }
        Kind::Octal => {
            let digits = find(|c| ('0'..='7').contains(&c))?;
            i64::from_str_radix(digits.trim_start_matches('-'), 8)
                .ok()
                .map(|n| n as f64)
        }
        Kind::Binary => {
            let digits = find(|c| c == '0' || c == '1')?;
            i64::from_str_radix(digits.trim_start_matches('-'), 2)
                .ok()
                .map(|n| n as f64)
        }
        Kind::Text => None,
    }
}

impl Vim {
    /// `:sort[!] [i n f x o b u r] [/pattern/]`.
    pub(super) fn sort_lines(
        &mut self,
        first: usize,
        last: usize,
        reverse: bool,
        arg: &str,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let SortFlags {
            kind,
            unique,
            fold,
            on_match,
            pattern,
        } = self.sort_flags(arg)?;
        let compiled = pattern.as_deref().map(|p| self.finder(p)).transpose()?;
        let start = cx.buf.offset_of_line(first);
        let end = cx.buf.after_line(cx.buf.offset_of_line(last));
        let block = cx.buf.text[start..end].to_owned();
        let had_newline = block.ends_with('\n');
        let lines: Vec<&str> = block
            .strip_suffix('\n')
            .unwrap_or(&block)
            .split('\n')
            .collect();
        // The text each line is sorted on.
        let key_of = |line: &'_ str| -> String {
            match &compiled {
                Some(pat) => match pat.find_at(line, 0) {
                    Some(found) if on_match => line[found.start..found.end].to_owned(),
                    Some(found) => line[found.end..].to_owned(),
                    None if on_match => String::new(),
                    None => line.to_owned(),
                },
                None => line.to_owned(),
            }
        };
        let number = |key: &str| sort_number(key, kind);
        let mut keyed: Vec<(usize, &str, String)> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| (i, *line, key_of(line)))
            .collect();
        let compare = |a: &(usize, &str, String), b: &(usize, &str, String)| {
            let ordering = if kind == Kind::Text {
                if fold {
                    a.2.to_lowercase().cmp(&b.2.to_lowercase())
                } else {
                    a.2.cmp(&b.2)
                }
            } else {
                // Lines without a number come first.
                match (number(&a.2), number(&b.2)) {
                    (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
            };
            ordering.then(a.0.cmp(&b.0))
        };
        keyed.sort_by(compare);
        if reverse {
            keyed.reverse();
        }
        let mut out_lines: Vec<&str> = Vec::with_capacity(keyed.len());
        let mut previous: Option<&(usize, &str, String)> = None;
        for item in &keyed {
            let same = previous.is_some_and(|p| {
                if kind == Kind::Text {
                    if fold {
                        p.2.to_lowercase() == item.2.to_lowercase()
                    } else {
                        p.2 == item.2
                    }
                } else {
                    number(&p.2) == number(&item.2)
                }
            });
            if unique && same {
                continue;
            }
            out_lines.push(item.1);
            previous = Some(item);
        }
        let mut out = out_lines.join("\n");
        if had_newline {
            out.push('\n');
        }
        if out != block {
            cx.buf.replace(start..end, &out);
        }
        cx.buf.cursor = cx.buf.first_nonblank(start);
        Ok(())
    }

    fn sort_flags(&self, arg: &str) -> Result<SortFlags, String> {
        let mut kind = Kind::Text;
        let (mut unique, mut fold, mut on_match) = (false, false, false);
        let mut pattern: Option<String> = None;
        let mut rest = arg.trim();
        while let Some(ch) = rest.chars().next() {
            match ch {
                ' ' | '\t' => {}
                'i' => fold = true,
                'u' => unique = true,
                'r' => on_match = true,
                'n' => kind = Kind::Decimal,
                'f' => kind = Kind::Float,
                'x' => kind = Kind::Hex,
                'o' => kind = Kind::Octal,
                'b' => kind = Kind::Binary,
                delim if !delim.is_alphanumeric() && delim != '"' => {
                    let (text, after) = ex::split_delimited(&rest[delim.len_utf8()..], delim);
                    pattern = Some(if text.is_empty() {
                        self.search
                            .as_ref()
                            .map(|s| s.pattern.clone())
                            .ok_or("E35: No previous regular expression")?
                    } else {
                        text
                    });
                    rest = after;
                    continue;
                }
                other => return Err(format!("E474: Invalid argument: {other}")),
            }
            rest = &rest[ch.len_utf8()..];
        }
        Ok(SortFlags {
            kind,
            unique,
            fold,
            on_match,
            pattern,
        })
    }

    pub(super) fn move_or_copy(
        &mut self,
        is_move: bool,
        arg: &str,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let mut rest = arg.trim();
        let address =
            ex::parse(&format!("{rest}d")).map_err(|_invalid| "E14: Invalid address".to_owned())?;
        rest = "";
        let _ = rest;
        let dest = match address.range {
            RangeSpec::One(addr) => {
                let current = cx.buf.line_of(cx.buf.cursor);
                self.address(&addr, current, cx.buf)?
            }
            _ => return Err("E14: Invalid address".into()),
        };
        let start = cx.buf.offset_of_line(first);
        let end = cx.buf.after_line(cx.buf.offset_of_line(last));
        let text = cx.buf.text[start..end].to_owned();
        let text = if text.ends_with('\n') {
            text
        } else {
            format!("{text}\n")
        };
        if is_move && dest != usize::MAX && dest >= first && dest < last {
            return Err("E134: Cannot move a range of lines into itself".into());
        }
        let dest_offset = if dest == usize::MAX {
            0
        } else {
            let at = cx.buf.offset_of_line(dest);
            let line_end = cx.buf.line_end(at);
            if line_end >= cx.buf.len() && !cx.buf.text.ends_with('\n') {
                cx.buf.insert(cx.buf.len(), "\n");
            }
            cx.buf.after_line(at)
        };
        if is_move {
            if dest_offset > start {
                cx.buf.insert(dest_offset, &text);
                cx.buf.delete(start..end);
                cx.buf.cursor = dest_offset - (end - start);
            } else {
                cx.buf.delete(start..end);
                cx.buf.insert(dest_offset, &text);
                cx.buf.cursor = dest_offset;
            }
        } else {
            cx.buf.insert(dest_offset, &text);
            cx.buf.cursor = dest_offset;
        }
        // The cursor ends on the last moved or copied line.
        let moved = text.matches('\n').count().saturating_sub(1);
        let line = cx.buf.line_of(cx.buf.cursor) + moved;
        let start = cx.buf.offset_of_line(line);
        cx.buf.cursor = cx.buf.first_nonblank(start);
        Ok(())
    }

    /// `:retab[!] [N]` (`:help :retab`).
    pub(super) fn retab(
        &mut self,
        first: usize,
        last: usize,
        bang: bool,
        arg: &str,
        cx: &mut Cx<'_>,
    ) {
        let old_ts = self.opts.tabstop.max(1);
        let new_ts = arg
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .unwrap_or(old_ts);
        let expand = self.opts.expandtab;
        for line in (first..=last).rev() {
            let start = cx.buf.offset_of_line(line);
            let end = cx.buf.line_end(start);
            let text = cx.buf.text[start..end].to_owned();
            let mut out = String::new();
            let mut vcol = 0usize;
            let cursor_in = (cx.buf.line_of(cx.buf.cursor) == line).then(|| cx.buf.cursor - start);
            let mut cursor_out: Option<usize> = None;
            let mut chars = text.char_indices().peekable();
            while let Some((at, ch)) = chars.next() {
                if cursor_out.is_none() && cursor_in.is_some_and(|c| c <= at) {
                    cursor_out = Some(out.len() + cursor_in.map_or(0, |c| c - at));
                }
                if ch != ' ' && ch != '\t' {
                    out.push(ch);
                    vcol += 1;
                    continue;
                }
                // A run of white space: its width under the old tabstop.
                let run_start = vcol;
                let mut got_tab = ch == '\t';
                let mut original = String::from(ch);
                vcol += if ch == '\t' {
                    old_ts - vcol % old_ts
                } else {
                    1
                };
                while let Some((_, next)) = chars.next_if(|(_, c)| *c == ' ' || *c == '\t') {
                    got_tab |= next == '\t';
                    original.push(next);
                    vcol += if next == '\t' {
                        old_ts - vcol % old_ts
                    } else {
                        1
                    };
                }
                let len = vcol - run_start;
                let mut spaces = len;
                let mut tabs = 0usize;
                if !expand {
                    let first_stop = new_ts - run_start % new_ts;
                    if spaces >= first_stop {
                        spaces -= first_stop;
                        tabs += 1;
                    }
                    tabs += spaces / new_ts;
                    spaces -= spaces / new_ts * new_ts;
                }
                if expand || got_tab || (bang && len > 1 && spaces + tabs < len) {
                    out.push_str(&"\t".repeat(tabs));
                    out.push_str(&" ".repeat(spaces));
                } else {
                    out.push_str(&original);
                }
            }
            if out != text {
                cx.buf.replace(start..end, &out);
                if let Some(at) = cursor_out.or(cursor_in.map(|_| out.len())) {
                    cx.buf.cursor = start + at.min(out.len());
                }
            }
        }
        self.opts.tabstop = new_ts;
    }

    /// `:left [indent]`, `:right [width]`, `:center [width]`.
    pub(super) fn align_lines(
        &mut self,
        name: &str,
        first: usize,
        last: usize,
        arg: &str,
        cx: &mut Cx<'_>,
    ) {
        let width = arg.trim().parse::<usize>().ok();
        let ts = self.opts.tabstop.max(1);
        let expand = self.opts.expandtab;
        for line in (first..=last).rev() {
            let start = cx.buf.offset_of_line(line);
            let end = cx.buf.line_end(start);
            let text = cx.buf.text[start..end].to_owned();
            if text.trim().is_empty() && name != "left" {
                continue;
            }
            let body = text.trim().to_owned();
            let body_width = body.chars().count();
            let indent = match name {
                "left" => width.unwrap_or(0),
                "right" => width.unwrap_or(80).saturating_sub(body_width),
                _ => width.unwrap_or(80).saturating_sub(body_width) / 2,
            };
            let mut out = ops::indent_of(indent, expand, ts);
            out.push_str(if name == "left" {
                text.trim_start()
            } else {
                &body
            });
            if out != text {
                cx.buf.replace(start..end, &out);
            }
        }
        // The cursor stays on its line, at the first non-blank.
        let at = cx.buf.line_start(cx.buf.cursor);
        cx.buf.cursor = cx.buf.first_nonblank(at);
    }
}
