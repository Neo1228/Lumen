//! `:s`, `:&`, `:~` and `:s///c`: the substitution state machine.

use super::super::super::VimKey;
use super::super::super::buffer::Buffer;
use super::super::super::ex::{SubFlags, Substitute};
use super::super::super::pattern::{Match, Pattern};
use super::super::{Cx, SearchState, Vim};

/// Where a `:s` is: the pattern, the line it works on and the tally.
#[derive(Debug)]
pub(in crate::vim) struct SubState {
    pat: Pattern,
    multiline: bool,
    pattern: String,
    replacement: String,
    previous: String,
    flags: SubFlags,
    line: usize,
    last_line: usize,
    /// Where the scan of the current line goes on; `None` at its start.
    from: Option<usize>,
    /// Where the previous match ended, for the empty-match rule.
    prev_end: Option<usize>,
    line_hit: bool,
    total: usize,
    touched: usize,
    last_touched: Option<usize>,
    /// The match `c` asks about.
    pending: Option<Match>,
    all: bool,
    /// The last match took a line break.
    joined: bool,
}

impl SubState {
    /// Go on with the line after the one just done (a line the substitution joined or split
    /// counts as one).
    fn end_line(&mut self, buf: &Buffer) {
        self.line = if self.line_hit {
            buf.line_of(self.from.unwrap_or(0).min(buf.len())) + 1
        } else {
            self.line + 1
        };
        self.from = None;
        self.prev_end = None;
        self.line_hit = false;
    }
}

/// `~` in a replacement stands for the previous replacement string; `\~` is a plain tilde.
fn expand_previous_replacement(replacement: &str, previous: &str) -> String {
    let mut out = String::new();
    let mut chars = replacement.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('~') => out.push('~'),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            },
            '~' => out.push_str(previous),
            other => out.push(other),
        }
    }
    out
}

impl Vim {
    /// `&`: repeat the last substitute (without flags) on the current line.
    pub(in crate::vim) fn repeat_substitute(&mut self, cx: &mut Cx<'_>) {
        let line = cx.buf.line_of(cx.buf.cursor);
        if let Err(message) = self.repeat_with(SubFlags::default(), None, false, line, line, cx) {
            self.message = Some(message);
        }
    }

    /// `:s` with a new pattern, over lines `first..=last` (0-based); a count in the command makes
    /// it that many lines from the last of the range.
    pub(super) fn substitute_range(
        &mut self,
        sub: Substitute,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) {
        let (first, last) = match sub.count {
            Some(n) => (last, last + n.saturating_sub(1)),
            None => (first, last),
        };
        self.substitute(
            &sub,
            first,
            last.min(cx.buf.line_count().saturating_sub(1)),
            cx,
        );
    }

    /// `:s` / `:&` / `:~` with no pattern: the last substitute again, with the given flags (`&`
    /// keeps the old ones); `search_pattern` for `:~` and the `r` flag.
    pub(in crate::vim) fn repeat_with(
        &mut self,
        flags: SubFlags,
        count: Option<usize>,
        search_pattern: bool,
        first: usize,
        last: usize,
        cx: &mut Cx<'_>,
    ) -> Result<(), String> {
        let Some(old) = self.last_sub.clone() else {
            return Err("E35: No previous regular expression".into());
        };
        let flags = if flags.keep {
            SubFlags {
                keep: false,
                ..SubFlags {
                    // The old flags, plus what was typed now.
                    global: old.flags.global || flags.global,
                    ignore_case: flags.ignore_case.or(old.flags.ignore_case),
                    count_only: old.flags.count_only || flags.count_only,
                    no_error: old.flags.no_error || flags.no_error,
                    confirm: old.flags.confirm || flags.confirm,
                    last_search: flags.last_search,
                    keep: false,
                }
            }
        } else {
            flags
        };
        let pattern = if search_pattern || flags.last_search {
            self.search
                .as_ref()
                .map(|s| s.pattern.clone())
                .ok_or("E35: No previous regular expression")?
        } else {
            old.pattern.clone()
        };
        let sub = Substitute {
            pattern,
            replacement: old.replacement,
            flags,
            count,
        };
        self.substitute_range(sub, first, last, cx);
        Ok(())
    }

    /// `g&`: `:%s//~/&`.
    pub(in crate::vim) fn repeat_everywhere(&mut self, cx: &mut Cx<'_>) {
        let last = cx.buf.line_count().saturating_sub(1);
        let keep = SubFlags {
            keep: true,
            ..SubFlags::default()
        };
        if let Err(message) = self.repeat_with(keep, None, true, 0, last, cx) {
            self.message = Some(message);
        }
    }

    /// `:s` over lines `first..=last` (0-based).
    fn substitute(&mut self, sub: &Substitute, first: usize, last: usize, cx: &mut Cx<'_>) {
        let pattern = if sub.pattern.is_empty() {
            match self.search.as_ref() {
                Some(s) => s.pattern.clone(),
                None => {
                    self.message = Some("E35: No previous regular expression".into());
                    return;
                }
            }
        } else {
            sub.pattern.clone()
        };
        let ignore = match sub.flags.ignore_case {
            Some(fold) => fold,
            None => self.opts.ignore_case,
        };
        let smart = self.opts.smart_case && sub.flags.ignore_case.is_none();
        let previous = self
            .last_sub
            .as_ref()
            .map(|s| s.replacement.clone())
            .unwrap_or_default();
        let compiled = match Pattern::new(&pattern, ignore, smart, &previous) {
            Ok(p) => p,
            Err(err) => {
                self.message = Some(err);
                return;
            }
        };
        // `~` in the replacement is the previous replacement string.
        let replacement = expand_previous_replacement(&sub.replacement, &previous);
        self.last_sub = Some(Substitute {
            pattern: pattern.clone(),
            replacement: replacement.clone(),
            flags: sub.flags,
            count: None,
        });
        self.search = Some(SearchState {
            pattern: pattern.clone(),
            forward: true,
            offset: None,
        });
        self.regs.set_special('/', &pattern);
        self.no_highlight = false;
        let state = SubState {
            multiline: compiled.multiline(),
            pat: compiled,
            pattern,
            replacement,
            previous,
            flags: sub.flags,
            line: first,
            last_line: last,
            from: None,
            prev_end: None,
            line_hit: false,
            total: 0,
            touched: 0,
            last_touched: None,
            pending: None,
            all: false,
            joined: false,
        };
        self.sub_run(Box::new(state), cx);
    }

    /// Run (or resume) a substitution until it is done or waits for a `c` answer.
    fn sub_run(&mut self, mut st: Box<SubState>, cx: &mut Cx<'_>) {
        loop {
            if st.line > st.last_line || st.line >= cx.buf.line_count() {
                self.sub_finish(&st, cx);
                return;
            }
            let from = st.from.unwrap_or_else(|| cx.buf.offset_of_line(st.line));
            let line_end = cx.buf.line_end(from);
            let Some(found) = st.pat.find_in(&cx.buf.text, from, line_end) else {
                st.end_line(cx.buf);
                continue;
            };
            if found.start == found.end && st.prev_end == Some(found.start) {
                // An empty match right after the previous match does not count.
                if found.start >= line_end {
                    st.end_line(cx.buf);
                } else {
                    let next = cx.buf.next_offset(found.start);
                    st.from = Some(next);
                    // Reaching the end of the line this way ends the line.
                    if !st.multiline && (next >= cx.buf.len() || cx.buf.char_at(next) == Some('\n'))
                    {
                        st.end_line(cx.buf);
                    }
                }
                continue;
            }
            if st.flags.confirm && !st.all && !st.flags.count_only {
                cx.buf.cursor = found.start.min(cx.buf.len());
                self.message = Some(format!(
                    "replace with {} (y/n/a/q/l/^E/^Y)?",
                    st.pat
                        .expand(&cx.buf.text, &found, &st.replacement, &st.previous)
                ));
                st.pending = Some(found);
                self.sub_confirm = Some(st);
                return;
            }
            self.sub_apply(&mut st, &found, cx);
        }
    }

    /// Replace (or count) one match and move the scan on.
    fn sub_apply(&mut self, st: &mut SubState, found: &Match, cx: &mut Cx<'_>) {
        st.joined = false;
        let after = if st.flags.count_only {
            found.end
        } else {
            let text = st
                .pat
                .expand(&cx.buf.text, found, &st.replacement, &st.previous);
            let removed = cx.buf.text[found.start..found.end].matches('\n').count();
            st.joined = removed > 0;
            let added = text.matches('\n').count();
            cx.buf.replace(found.start..found.end, &text);
            st.last_line = (st.last_line + added).saturating_sub(removed);
            found.start + text.len()
        };
        st.total += 1;
        if !st.line_hit {
            st.line_hit = true;
            st.touched += 1;
        }
        st.last_touched = Some(cx.buf.line_of(after.min(cx.buf.len())));
        st.prev_end = Some(after);
        st.from = Some(after);
        // Without `g` the line is done; so is it when the match reached its end.
        let at_end = after >= cx.buf.len() || cx.buf.char_at(after) == Some('\n');
        // A match that took a line break goes on in the joined line even without `g`.
        let joined = st.joined;
        if (!st.flags.global && !joined) || (at_end && !st.multiline) {
            st.end_line(cx.buf);
        }
    }

    fn sub_finish(&mut self, st: &SubState, cx: &mut Cx<'_>) {
        if st.total == 0 {
            if !st.flags.no_error {
                self.message = Some(format!("E486: Pattern not found: {}", st.pattern));
            }
            return;
        }
        if st.flags.count_only {
            self.message = Some(format!(
                "{} match{} on {} line{}",
                st.total,
                if st.total == 1 { "" } else { "es" },
                st.touched,
                if st.touched == 1 { "" } else { "s" }
            ));
            return;
        }
        if let Some(line) = st.last_touched {
            let start = cx.buf.offset_of_line(line);
            cx.buf.cursor = cx.buf.first_nonblank(start);
        }
        if st.total > 2 {
            self.message = Some(format!(
                "{} substitutions on {} line{}",
                st.total,
                st.touched,
                if st.touched == 1 { "" } else { "s" }
            ));
        }
    }

    /// A key while `:s///c` asks: `y` `n` `a` `q` `l` and Escape.
    pub(in crate::vim) fn sub_confirm_key(&mut self, key: VimKey, cx: &mut Cx<'_>) {
        let Some(mut st) = self.sub_confirm.take() else {
            return;
        };
        let Some(found) = st.pending.take() else {
            return;
        };
        self.message = None;
        match key {
            VimKey::Char('y') => self.sub_apply(&mut st, &found, cx),
            VimKey::Char('a') => {
                st.all = true;
                self.sub_apply(&mut st, &found, cx);
            }
            VimKey::Char('l') => {
                self.sub_apply(&mut st, &found, cx);
                self.sub_finish(&st, cx);
                return;
            }
            VimKey::Char('n') => {
                // Skip this match: go on after it.
                let step = if found.end > found.start {
                    found.end
                } else if found.start >= cx.buf.len() || cx.buf.char_at(found.start) == Some('\n') {
                    st.end_line(cx.buf);
                    self.sub_run(st, cx);
                    return;
                } else {
                    cx.buf.next_offset(found.start)
                };
                st.prev_end = Some(found.end);
                st.from = Some(step);
                if !st.flags.global {
                    st.end_line(cx.buf);
                }
            }
            VimKey::Char('q') | VimKey::Escape | VimKey::Ctrl('[' | 'c') => {
                self.sub_finish(&st, cx);
                return;
            }
            VimKey::Ctrl('e' | 'y') => {
                st.pending = Some(found);
                self.sub_confirm = Some(st);
                return;
            }
            _ => {
                // Any other key asks again.
                self.message = Some("replace? (y/n/a/q/l/^E/^Y)".into());
                st.pending = Some(found);
                self.sub_confirm = Some(st);
                return;
            }
        }
        self.sub_run(st, cx);
    }
}
