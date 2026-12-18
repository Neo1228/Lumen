//! Matching a compiled pattern against text: backtracking with a step budget.

use super::parse::{Cmp, Item, Match, Node, Pattern, Set, is_keyword};

/// Backtracking steps one search call may spend.
const STEP_BUDGET: usize = 4_000_000;

struct Cx<'t> {
    text: &'t str,
    ignore_case: bool,
    steps: usize,
    spent: bool,
    caps: [Option<(usize, usize)>; 10],
    zs: Option<usize>,
    ze: Option<usize>,
}

type Cont<'k, 't> = &'k mut dyn FnMut(&mut Cx<'t>, usize) -> bool;

fn fold(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

impl Set {
    fn matches(&self, c: char, ignore_case: bool) -> bool {
        if c == '\n' {
            return self.nl;
        }
        let hit = |c: char| {
            self.items.iter().any(|item| match item {
                Item::Ch(x) => *x == c,
                Item::Range(a, b) => (*a..=*b).contains(&c),
                Item::Test(test) => test(c),
            })
        };
        let mut found = hit(c);
        if !found && ignore_case {
            found = c.to_lowercase().any(hit) || c.to_uppercase().any(hit);
        }
        found != self.negate
    }
}

/// The last offset a match may start at: a final line break ends the last line, it does not
/// start another one.
fn scan_limit(text: &str) -> usize {
    if text.ends_with('\n') {
        text.len() - 1
    } else {
        text.len()
    }
}

/// The last character of a match (its start when it is empty).
fn last_char(text: &str, found: &Match) -> usize {
    if found.end > found.start {
        text[..found.end]
            .char_indices()
            .next_back()
            .map_or(found.start, |(at, _)| at)
    } else {
        found.start
    }
}

fn compare(cmp: Cmp, have: usize, want: usize) -> bool {
    match cmp {
        Cmp::Eq => have == want,
        Cmp::Less => have < want,
        Cmp::Greater => have > want,
    }
}

impl Pattern {
    /// The position after one character `node` matches at `pos`, for the nodes that take exactly
    /// one character.
    fn one(&self, cx: &Cx<'_>, node: &Node, pos: usize) -> Option<Option<usize>> {
        let next = |c: char| pos + c.len_utf8();
        let c = cx.text[pos..].chars().next();
        match node {
            Node::Lit(x) => Some(c.filter(|c| *c != '\n' || *x == '\n').and_then(|c| {
                let same = if cx.ignore_case { fold(c, *x) } else { c == *x };
                same.then(|| next(c))
            })),
            Node::Any => Some(c.filter(|c| *c != '\n').map(next)),
            Node::AnyNl => Some(c.map(next)),
            Node::Nl => Some(c.filter(|c| *c == '\n').map(next)),
            Node::Set(set) => Some(c.filter(|c| set.matches(*c, cx.ignore_case)).map(next)),
            _ => None,
        }
    }

    fn step(&self, cx: &mut Cx<'_>) -> bool {
        cx.steps += 1;
        if cx.steps > STEP_BUDGET {
            cx.spent = true;
        }
        !cx.spent
    }

    fn word_before(cx: &Cx<'_>, pos: usize) -> bool {
        cx.text[..pos].chars().next_back().is_some_and(is_keyword)
    }

    fn word_after(cx: &Cx<'_>, pos: usize) -> bool {
        cx.text[pos..].chars().next().is_some_and(is_keyword)
    }

    fn line_col(cx: &Cx<'_>, pos: usize) -> (usize, usize) {
        let line = cx.text[..pos].matches('\n').count() + 1;
        let start = cx.text[..pos].rfind('\n').map_or(0, |at| at + 1);
        (line, pos - start + 1)
    }

    fn m<'t>(&self, cx: &mut Cx<'t>, node: &Node, pos: usize, k: Cont<'_, 't>) -> bool {
        if !self.step(cx) {
            return false;
        }
        if let Some(result) = self.one(cx, node, pos) {
            return match result {
                Some(next) => k(cx, next),
                None => false,
            };
        }
        match node {
            Node::Empty => k(cx, pos),
            Node::Never => false,
            Node::Bol => {
                (pos == 0 || (cx.text.as_bytes()[pos - 1] == b'\n' && pos < cx.text.len()))
                    && k(cx, pos)
            }
            Node::Eol => (pos == cx.text.len() || cx.text.as_bytes()[pos] == b'\n') && k(cx, pos),
            Node::WordStart => {
                Self::word_after(cx, pos) && !Self::word_before(cx, pos) && k(cx, pos)
            }
            Node::WordEnd => Self::word_before(cx, pos) && !Self::word_after(cx, pos) && k(cx, pos),
            Node::FileStart => pos == 0 && k(cx, pos),
            Node::FileEnd => pos == cx.text.len() && k(cx, pos),
            Node::SetStart => {
                let old = cx.zs.replace(pos);
                if k(cx, pos) {
                    true
                } else {
                    cx.zs = old;
                    false
                }
            }
            Node::SetEnd => {
                let old = cx.ze.replace(pos);
                if k(cx, pos) {
                    true
                } else {
                    cx.ze = old;
                    false
                }
            }
            Node::Line(cmp, n) => compare(*cmp, Self::line_col(cx, pos).0, *n) && k(cx, pos),
            Node::Col(cmp, n) => {
                let col = Self::line_col(cx, pos).1;
                compare(*cmp, col, *n) && k(cx, pos)
            }
            Node::VCol(cmp, n) => {
                let start = cx.text[..pos].rfind('\n').map_or(0, |at| at + 1);
                let col = cx.text[start..pos].chars().count() + 1;
                compare(*cmp, col, *n) && k(cx, pos)
            }
            Node::Group(inner, index) => match index {
                None => self.m(cx, inner, pos, k),
                Some(n) => {
                    let n = *n;
                    self.m(cx, inner, pos, &mut |cx, end| {
                        let old = cx.caps[n].replace((pos, end));
                        if k(cx, end) {
                            true
                        } else {
                            cx.caps[n] = old;
                            false
                        }
                    })
                }
            },
            Node::Seq(nodes) => self.seq(cx, nodes, pos, k),
            Node::Alt(branches) => branches.iter().any(|branch| self.m(cx, branch, pos, k)),
            Node::And(parts) => {
                let Some((last, before)) = parts.split_last() else {
                    return k(cx, pos);
                };
                for part in before {
                    if !self.m(cx, part, pos, &mut |_, _| true) {
                        return false;
                    }
                }
                self.m(cx, last, pos, k)
            }
            Node::Repeat {
                node,
                min,
                max,
                greedy,
            } => self.repeat(cx, node, (*min, *max, *greedy), pos, k),
            Node::Look {
                node,
                ahead,
                negate,
            } => {
                let saved = cx.caps;
                let hit = if *ahead {
                    self.m(cx, node, pos, &mut |_, _| true)
                } else {
                    self.behind(cx, node, pos)
                };
                if *negate {
                    cx.caps = saved;
                    !hit && k(cx, pos)
                } else if hit {
                    if k(cx, pos) {
                        true
                    } else {
                        cx.caps = saved;
                        false
                    }
                } else {
                    false
                }
            }
            Node::Atomic(inner) => {
                let mut end = None;
                if self.m(cx, inner, pos, &mut |_, p| {
                    end = Some(p);
                    true
                }) {
                    end.is_some_and(|end| k(cx, end))
                } else {
                    false
                }
            }
            Node::Backref(n) => {
                let Some((a, b)) = cx.caps[*n] else {
                    return k(cx, pos);
                };
                let wanted = &cx.text[a..b];
                let have = &cx.text[pos..];
                let len = wanted.len();
                let same = if cx.ignore_case {
                    have.get(..len)
                        .is_some_and(|h| h.to_lowercase() == wanted.to_lowercase())
                } else {
                    have.starts_with(wanted)
                };
                same && k(cx, pos + len)
            }
            Node::Optional(parts) => self.optional(cx, parts, pos, k),
            Node::Lit(_) | Node::Any | Node::AnyNl | Node::Nl | Node::Set(_) => false,
        }
    }

    fn seq<'t>(&self, cx: &mut Cx<'t>, nodes: &[Node], pos: usize, k: Cont<'_, 't>) -> bool {
        match nodes.split_first() {
            None => k(cx, pos),
            Some((first, [])) => self.m(cx, first, pos, k),
            Some((first, rest)) => {
                self.m(cx, first, pos, &mut |cx, next| self.seq(cx, rest, next, k))
            }
        }
    }

    fn optional<'t>(&self, cx: &mut Cx<'t>, parts: &[Node], pos: usize, k: Cont<'_, 't>) -> bool {
        if let Some((first, rest)) = parts.split_first()
            && self.m(cx, first, pos, &mut |cx, next| {
                self.optional(cx, rest, next, k)
            })
        {
            return true;
        }
        k(cx, pos)
    }

    fn repeat<'t>(
        &self,
        cx: &mut Cx<'t>,
        node: &Node,
        (min, max, greedy): (usize, Option<usize>, bool),
        pos: usize,
        k: Cont<'_, 't>,
    ) -> bool {
        // One character at a time: walk it in a loop instead of recursing.
        if self.one(cx, node, pos).is_some() {
            let mut stops = vec![pos];
            let mut at = pos;
            while max.is_none_or(|max| stops.len() - 1 < max) {
                if !self.step(cx) {
                    return false;
                }
                match self.one(cx, node, at) {
                    Some(Some(next)) => {
                        at = next;
                        stops.push(at);
                    }
                    _ => break,
                }
            }
            if stops.len() - 1 < min {
                return false;
            }
            return if greedy {
                (min..stops.len()).rev().any(|n| k(cx, stops[n]))
            } else {
                (min..stops.len()).any(|n| k(cx, stops[n]))
            };
        }
        self.repeat_nodes(cx, node, (min, max, greedy), 0, pos, k)
    }

    fn repeat_nodes<'t>(
        &self,
        cx: &mut Cx<'t>,
        node: &Node,
        (min, max, greedy): (usize, Option<usize>, bool),
        count: usize,
        pos: usize,
        k: Cont<'_, 't>,
    ) -> bool {
        if !self.step(cx) {
            return false;
        }
        let more = |this: &Self, cx: &mut Cx<'t>, k: Cont<'_, 't>| {
            max.is_none_or(|max| count < max)
                && this.m(cx, node, pos, &mut |cx, next| {
                    // An empty round cannot lead anywhere new.
                    if next == pos && count >= min {
                        return false;
                    }
                    this.repeat_nodes(cx, node, (min, max, greedy), count + 1, next, k)
                })
        };
        if greedy {
            if more(self, cx, k) {
                return true;
            }
            count >= min && k(cx, pos)
        } else {
            if count >= min && k(cx, pos) {
                return true;
            }
            more(self, cx, k)
        }
    }

    /// Whether `node` matches some text that ends at `pos`, starting on this line or the one
    /// before.
    fn behind(&self, cx: &mut Cx<'_>, node: &Node, pos: usize) -> bool {
        let line_start = cx.text[..pos].rfind('\n').map_or(0, |at| at + 1);
        let floor = cx.text[..line_start.saturating_sub(1)]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let mut start = pos;
        loop {
            if self.m(cx, node, start, &mut |_, end| end == pos) {
                return true;
            }
            if start <= floor {
                return false;
            }
            start = cx.text[..start]
                .char_indices()
                .next_back()
                .map_or(0, |(at, _)| at);
        }
    }

    fn fresh<'t>(&self, text: &'t str) -> Cx<'t> {
        Cx {
            text,
            ignore_case: self.ignore_case,
            steps: 0,
            spent: false,
            caps: [None; 10],
            zs: None,
            ze: None,
        }
    }

    /// The match that starts scanning exactly at `at` (its reported start may be later with `\zs`).
    fn match_at(&self, cx: &mut Cx<'_>, at: usize) -> Option<Match> {
        cx.caps = [None; 10];
        cx.zs = None;
        cx.ze = None;
        let mut end = at;
        if !self.m(cx, &self.root, at, &mut |_, p| {
            end = p;
            true
        }) {
            return None;
        }
        let start = cx.zs.unwrap_or(at).min(cx.text.len());
        let end = cx.ze.unwrap_or(end).max(start);
        Some(Match {
            start,
            end,
            scan: at,
            groups: cx.caps[1..].to_vec(),
        })
    }

    /// The leftmost match whose scan starts at or after `from`.
    pub(crate) fn find_at(&self, text: &str, from: usize) -> Option<Match> {
        let mut cx = self.fresh(text);
        let limit = scan_limit(text);
        let mut at = from.min(limit);
        loop {
            if let Some(found) = self.match_at(&mut cx, at) {
                return Some(found);
            }
            if cx.spent || at >= limit {
                return None;
            }
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }

    /// The leftmost match whose scan starts in `from..=until` (the whole line when `until` is its
    /// end), for commands that work line by line.
    pub(crate) fn find_in(&self, text: &str, from: usize, until: usize) -> Option<Match> {
        let mut cx = self.fresh(text);
        let mut at = from.min(scan_limit(text));
        loop {
            if let Some(found) = self.match_at(&mut cx, at) {
                return Some(found);
            }
            if cx.spent || at >= until.min(scan_limit(text)) {
                return None;
            }
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }

    /// Whether the pattern can match a line break (`\n`, `\_s`, `\_.`, `[\n]`).
    pub(crate) fn multiline(&self) -> bool {
        fn walk(node: &Node) -> bool {
            match node {
                Node::Nl | Node::AnyNl => true,
                Node::Set(set) => set.nl,
                Node::Group(inner, _) | Node::Atomic(inner) => walk(inner),
                Node::Look { node, .. } | Node::Repeat { node, .. } => walk(node),
                Node::Seq(nodes) | Node::Alt(nodes) | Node::And(nodes) | Node::Optional(nodes) => {
                    nodes.iter().any(walk)
                }
                _ => false,
            }
        }
        walk(&self.root)
    }

    /// The first match at or after `from` as a search sees it: its start (or, with `end`, its
    /// last character) must not be before `from`. Wraps to the top when `wrap`; the bool says
    /// it wrapped.
    pub(crate) fn next_by(
        &self,
        text: &str,
        from: usize,
        end: bool,
        wrap: bool,
    ) -> Option<(Match, bool)> {
        let line_start = text[..from.min(text.len())]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let begin = if end || self.has_zs { line_start } else { from };
        let search = |begin: usize, check: bool| -> Option<Match> {
            let mut at = begin;
            loop {
                let found = self.find_at(text, at)?;
                let ok = !check
                    || if end {
                        last_char(text, &found) >= from
                    } else {
                        found.start >= from
                    };
                if ok {
                    return Some(found);
                }
                at = found.scan + text[found.scan..].chars().next().map_or(1, char::len_utf8);
                if at > text.len() {
                    return None;
                }
            }
        };
        match search(begin, true) {
            Some(found) => Some((found, false)),
            None if wrap && from > 0 => search(0, false).map(|found| (found, true)),
            None => None,
        }
    }

    /// First match starting at or after `from`, wrapping to the top; the bool says it wrapped.
    pub(crate) fn next(&self, text: &str, from: usize, wrap: bool) -> Option<(Match, bool)> {
        self.next_by(text, from, false, wrap)
    }

    /// The last match before `before` (by start, or with `end` by last character), wrapping to
    /// the bottom.
    pub(crate) fn previous_by(
        &self,
        text: &str,
        before: usize,
        end: bool,
        wrap: bool,
    ) -> Option<(Match, bool)> {
        let last_before = |limit: usize, check: bool| -> Option<Match> {
            let mut cx = self.fresh(text);
            let mut at = limit.min(text.len());
            loop {
                if at == 0 {
                    return None;
                }
                at = text[..at].char_indices().next_back().map_or(0, |(i, _)| i);
                if let Some(found) = self.match_at(&mut cx, at) {
                    let ok = !check
                        || if end {
                            last_char(text, &found) < before
                        } else {
                            found.start < before
                        };
                    if ok {
                        return Some(found);
                    }
                }
                if cx.spent {
                    return None;
                }
            }
        };
        match last_before(before, true) {
            Some(found) => Some((found, false)),
            None if wrap => last_before(scan_limit(text) + 1, false)
                .filter(|found| found.start >= before.saturating_sub(usize::from(end)))
                .map(|found| (found, true)),
            None => None,
        }
    }

    /// Last match starting before `before`, wrapping to the bottom.
    pub(crate) fn previous(&self, text: &str, before: usize, wrap: bool) -> Option<(Match, bool)> {
        self.previous_by(text, before, false, wrap)
    }

    /// Whether the pattern matches anywhere in `text`.
    pub(crate) fn is_match(&self, text: &str) -> bool {
        self.find_at(text, 0).is_some()
    }

    /// `replacement` for the match `found` as `:s` writes it: `&` and `\0` the match, `\1`-`\9`
    /// the groups, `\r` a line break, `\n` a NUL, `\t` a tab, `\u \U \l \L \e \E` case, `\&` a
    /// literal `&`, `~` the previous replacement (given as `previous`).
    pub(crate) fn expand(
        &self,
        text: &str,
        found: &Match,
        replacement: &str,
        previous: &str,
    ) -> String {
        #[derive(Clone, Copy, PartialEq)]
        enum Case {
            Keep,
            Upper,
            Lower,
        }
        let mut out = String::new();
        let mut mode = Case::Keep;
        let mut once: Option<Case> = None;
        let push = |out: &mut String, piece: &str, mode: Case, once: &mut Option<Case>| {
            for ch in piece.chars() {
                let how = once.take().unwrap_or(mode);
                match how {
                    Case::Keep => out.push(ch),
                    Case::Upper => out.extend(ch.to_uppercase()),
                    Case::Lower => out.extend(ch.to_lowercase()),
                }
            }
        };
        let group = |n: usize| -> &str {
            if n == 0 {
                return &text[found.start..found.end];
            }
            found
                .groups
                .get(n - 1)
                .copied()
                .flatten()
                .map_or("", |(a, b)| &text[a..b])
        };
        let mut chars = replacement.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '&' => push(&mut out, group(0), mode, &mut once),
                '~' => push(&mut out, previous, mode, &mut once),
                '\r' => out.push('\n'),
                '\\' => match chars.next() {
                    Some(d) if d.is_ascii_digit() => {
                        push(&mut out, group(d as usize - '0' as usize), mode, &mut once);
                    }
                    Some('n') => out.push('\0'),
                    Some('r') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('U') => mode = Case::Upper,
                    Some('L') => mode = Case::Lower,
                    Some('E' | 'e') => {
                        mode = Case::Keep;
                        once = None;
                    }
                    Some('u') => once = Some(Case::Upper),
                    Some('l') => once = Some(Case::Lower),
                    Some(other) => push(&mut out, other.encode_utf8(&mut [0; 4]), mode, &mut once),
                    None => out.push('\\'),
                },
                other => push(&mut out, other.encode_utf8(&mut [0; 4]), mode, &mut once),
            }
        }
        out
    }
}
