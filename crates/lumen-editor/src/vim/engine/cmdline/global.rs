//! `:global`, `:vglobal` and `:normal`.

use super::super::super::ex::{self, RangeSpec};
use super::super::super::{Mode, VimKey};
use super::super::decode_keys;
use super::super::{Cx, Pending, SearchState, Vim};
/// Most lines `:g` marks (they are tracked as buffer marks in a private-use range).
const MAX_GLOBAL_LINES: usize = 6_000;
const GLOBAL_MARK_BASE: u32 = 0xE000;

impl Vim {
    pub(super) fn global(
        &mut self,
        arg: &str,
        invert: bool,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let mut chars = arg.chars();
        let delim = chars.next().ok_or("E35: No previous regular expression")?;
        let (pattern, rest) = ex::split_delimited(&arg[delim.len_utf8()..], delim);
        let command = if rest.trim().is_empty() {
            "p".to_owned()
        } else {
            rest.trim().to_owned()
        };
        let pattern = if pattern.is_empty() {
            self.search
                .as_ref()
                .map(|s| s.pattern.clone())
                .ok_or("E35: No previous regular expression")?
        } else {
            pattern
        };
        let finder = self.finder(&pattern)?;
        let mut targets = Vec::new();
        for line in first..=last {
            let start = cx.buf.offset_of_line(line);
            let end = cx.buf.line_end(start);
            let hit = finder.find_in(&cx.buf.text, start, end).is_some();
            if hit != invert {
                targets.push(start);
            }
        }
        if targets.is_empty() {
            return Err(format!("E486: Pattern not found: {pattern}"));
        }
        if targets.len() > MAX_GLOBAL_LINES {
            return Err("E1: too many matching lines for :g".into());
        }
        let marks: Vec<char> = (0..targets.len())
            .filter_map(|i| char::from_u32(GLOBAL_MARK_BASE + i as u32))
            .collect();
        for (mark, at) in marks.iter().zip(&targets) {
            cx.buf.set_mark(*mark, *at);
        }
        self.search = Some(SearchState {
            pattern,
            forward: true,
            offset: None,
        });
        let mut done = 0;
        for mark in &marks {
            let Some(at) = cx.buf.mark(*mark) else {
                continue;
            };
            cx.buf.cursor = cx.buf.line_start(at);
            self.ex(&command, cx);
            done += 1;
        }
        for mark in &marks {
            cx.buf.marks.remove(*mark);
        }
        if self.message.is_none() && done > 2 {
            self.message = Some(format!(":g ran on {done} lines"));
        }
        Ok(())
    }

    /// `:normal`: the keys run on each line of the range, counted by line number (lines the keys
    /// add or remove do not shift the walk, as in Vim); a command left unfinished is dropped.
    pub(super) fn normal_cmd(
        &mut self,
        keys: &str,
        range: &RangeSpec,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) {
        let keys = decode_keys(keys.trim_start());
        let lines: Vec<usize> = if *range == RangeSpec::None {
            vec![cx.buf.line_of(cx.buf.cursor)]
        } else {
            (first..=last).collect()
        };
        for line in lines {
            if *range != RangeSpec::None {
                cx.buf.cursor = cx.buf.offset_of_line(line);
            }
            self.replaying += 1;
            self.mode = Mode::Normal;
            self.pending = Pending::default();
            for key in &keys {
                self.feed(*key, cx, false);
            }
            if matches!(
                self.mode,
                Mode::Insert | Mode::Replace | Mode::Visual(_) | Mode::Command(_)
            ) {
                self.feed(VimKey::Escape, cx, false);
            }
            self.pending = Pending::default();
            self.replaying -= 1;
        }
    }
}
