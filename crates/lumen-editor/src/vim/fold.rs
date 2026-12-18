//! Manual folds (`:help fold-manual`): `zf` `zF` `:fold` create, `zo zO zc zC za zA zv` open and
//! close, `zR zM zr zm` change the fold level, `zd zD zE` delete, `zj zk [z ]z` move.
//!
//! A [`Folds`] value lives with the buffer's marks, so folds follow the text as it is edited. The
//! boundaries are kept as byte offsets of line starts, which [`Folds::adjust`] shifts with every
//! replacement; the algorithms below run on a copy of the tree in line numbers ([`LFold`]), which
//! is how Vim's `fold.c` thinks about them (`setManualFoldWin`, `foldCreate`, `foldMoveTo`).

use super::buffer::Buffer;

/// Whether a fold shows its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FoldState {
    Open,
    Closed,
    /// Depends on the fold level (`zR`, `zM`).
    Level,
}

/// A fold with its boundaries as offsets of the starts of its first and last line.
#[derive(Clone, Debug)]
pub(crate) struct Fold {
    start: usize,
    end: usize,
    state: FoldState,
    nested: Vec<Fold>,
}

/// The folds of a buffer and the fold level.
#[derive(Clone, Debug, Default)]
pub(crate) struct Folds {
    top: Vec<Fold>,
    level: usize,
    /// 'foldenable' off (`zn`).
    disabled: bool,
}

/// A fold in line numbers (0-based, inclusive).
#[derive(Clone, Debug)]
pub(crate) struct LFold {
    pub top: usize,
    pub bot: usize,
    pub state: FoldState,
    pub nested: Vec<LFold>,
}

impl Folds {
    pub(crate) fn is_empty(&self) -> bool {
        self.top.is_empty()
    }

    /// Shift the boundaries for a replacement of `start..end` by `new_len` bytes.
    /// `whole_lines` when the text removed was whole lines; `before` is the start of the line
    /// above `start`.
    pub(crate) fn adjust(
        &mut self,
        start: usize,
        end: usize,
        new_len: usize,
        whole_lines: bool,
        before: usize,
    ) {
        fn walk(
            list: &mut Vec<Fold>,
            (start, end, new_len): (usize, usize, usize),
            whole_lines: bool,
            before: usize,
        ) {
            list.retain_mut(|fold| {
                if whole_lines && fold.start >= start && fold.end < end {
                    return false;
                }
                let shift = |offset: usize| {
                    if offset >= end {
                        offset + new_len - (end - start)
                    } else if offset > start {
                        start
                    } else {
                        offset
                    }
                };
                fold.start = shift(fold.start);
                fold.end = if whole_lines && fold.end >= start && fold.end < end {
                    before
                } else {
                    shift(fold.end)
                };
                if fold.start > fold.end {
                    return false;
                }
                walk(&mut fold.nested, (start, end, new_len), whole_lines, before);
                true
            });
        }
        walk(&mut self.top, (start, end, new_len), whole_lines, before);
    }

    fn to_lines(&self, buf: &Buffer) -> Vec<LFold> {
        self.to_lines_with(|offset| buf.line_of(offset))
    }

    fn to_lines_with(&self, line_of: impl Fn(usize) -> usize + Copy) -> Vec<LFold> {
        fn convert(list: &[Fold], line_of: impl Fn(usize) -> usize + Copy) -> Vec<LFold> {
            list.iter()
                .map(|fold| LFold {
                    top: line_of(fold.start),
                    bot: line_of(fold.end),
                    state: fold.state,
                    nested: convert(&fold.nested, line_of),
                })
                .collect()
        }
        convert(&self.top, line_of)
    }

    /// Every fold as (first line, last line, closed), outermost first.
    pub(crate) fn report(
        &self,
        line_of: impl Fn(usize) -> usize + Copy,
    ) -> Vec<(usize, usize, bool)> {
        fn walk(
            list: &[LFold],
            level: usize,
            use_level: bool,
            fold_level: usize,
            out: &mut Vec<(usize, usize, bool)>,
        ) {
            for fold in list {
                let mut inherit = use_level;
                let closed = is_closed(fold, level, &mut inherit, fold_level);
                out.push((fold.top, fold.bot, closed));
                walk(&fold.nested, level + 1, inherit, fold_level, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.to_lines_with(line_of), 0, false, self.level, &mut out);
        out
    }

    /// Outermost closed folds as (first line, last line): what a view folds into one row.
    pub(crate) fn closed_lines(
        &self,
        line_of: impl Fn(usize) -> usize + Copy,
    ) -> Vec<(usize, usize)> {
        if self.disabled {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut hidden_until = None;
        for (first, last, closed) in self.report(line_of) {
            if let Some(end) = hidden_until {
                if first <= end {
                    continue;
                }
                hidden_until = None;
            }
            if closed && last > first {
                out.push((first, last));
                hidden_until = Some(last);
            }
        }
        out
    }

    fn set_lines(&mut self, tree: &[LFold], buf: &Buffer) {
        fn convert(list: &[LFold], buf: &Buffer) -> Vec<Fold> {
            list.iter()
                .map(|fold| Fold {
                    start: buf.offset_of_line(fold.top),
                    end: buf.offset_of_line(fold.bot),
                    state: fold.state,
                    nested: convert(&fold.nested, buf),
                })
                .collect()
        }
        self.top = convert(tree, buf);
    }
}

/// Index of the fold in `list` that holds `line`, else of the first fold after it (`foldFind`).
fn find(list: &[LFold], line: usize) -> (usize, bool) {
    for (i, fold) in list.iter().enumerate() {
        if line < fold.top {
            return (i, false);
        }
        if line <= fold.bot {
            return (i, true);
        }
    }
    (list.len(), false)
}

fn is_closed(fold: &LFold, level: usize, use_level: &mut bool, fold_level: usize) -> bool {
    let mut closed = false;
    if *use_level || fold.state == FoldState::Level {
        *use_level = true;
        closed = level >= fold_level;
    } else if fold.state == FoldState::Closed {
        closed = true;
    }
    // A fold of one line cannot be closed ('foldminlines').
    if fold.bot == fold.top {
        closed = false;
    }
    closed
}

fn list_at<'a>(tree: &'a mut Vec<LFold>, path: &[usize]) -> &'a mut Vec<LFold> {
    let mut list = tree;
    for index in path {
        list = &mut list[*index].nested;
    }
    list
}

fn open_nested(fold: &mut LFold) {
    for nested in &mut fold.nested {
        open_nested(nested);
        nested.state = FoldState::Open;
    }
}

fn deepest(list: &[LFold]) -> usize {
    list.iter()
        .map(|fold| 1 + deepest(&fold.nested))
        .max()
        .unwrap_or(0)
}

/// Create a fold over lines `first..=last` (closed), as `foldCreate` does.
fn create(tree: &mut Vec<LFold>, first: usize, last: usize) {
    let mut path: Vec<usize> = Vec::new();
    loop {
        let gap = list_at(tree, &path);
        let (index, found) = find(gap, first);
        if found && gap[index].bot > last {
            // Completely inside this fold: one level deeper.
            path.push(index);
            continue;
        }
        let (mut first, mut last) = (first, last);
        let mut contained = 0;
        while index + contained < gap.len() && gap[index + contained].top <= last {
            contained += 1;
        }
        let moved: Vec<LFold> = if contained > 0 {
            if first > gap[index].top {
                first = gap[index].top;
            }
            let tail = gap[index + contained - 1].bot;
            if last < tail {
                last = tail;
            }
            gap.drain(index..index + contained).collect()
        } else {
            Vec::new()
        };
        gap.insert(
            index,
            LFold {
                top: first,
                bot: last,
                state: FoldState::Closed,
                nested: moved,
            },
        );
        return;
    }
}

/// Open or close the fold at `line` (`setManualFoldWin`). True when something changed; `found`
/// tells whether a fold held the line.
fn set_manual(
    tree: &mut Vec<LFold>,
    line: usize,
    opening: bool,
    recurse: bool,
    fold_level: usize,
) -> (bool, bool) {
    let mut path: Vec<usize> = Vec::new();
    let mut found: Option<Vec<usize>> = None;
    let mut level = 0;
    let mut use_level = false;
    let mut done = false;
    let mut found_fold = false;
    loop {
        let gap = list_at(tree, &path);
        let (index, hit) = find(gap, line);
        if !hit {
            break;
        }
        found_fold = true;
        let fold = &mut gap[index];
        if use_level || fold.state == FoldState::Level {
            use_level = true;
            fold.state = if level >= fold_level {
                FoldState::Closed
            } else {
                FoldState::Open
            };
            for nested in &mut fold.nested {
                nested.state = FoldState::Level;
            }
        }
        if !opening && recurse {
            if fold.state != FoldState::Closed {
                done = true;
                fold.state = FoldState::Closed;
            }
        } else if fold.state == FoldState::Closed {
            if opening {
                fold.state = FoldState::Open;
                done = true;
                if recurse {
                    open_nested(fold);
                }
            }
            break;
        }
        path.push(index);
        found = Some(path.clone());
        level += 1;
    }
    if found_fold
        && !opening
        && let Some(path) = found
        && let Some((last, parents)) = path.split_last()
    {
        list_at(tree, parents)[*last].state = FoldState::Closed;
        done = true;
    }
    (done, found_fold)
}

fn closed_at(tree: &[LFold], line: usize, fold_level: usize) -> Option<(usize, usize)> {
    let mut list = tree;
    let mut level = 0;
    let mut use_level = false;
    loop {
        let (index, hit) = find(list, line);
        if !hit {
            return None;
        }
        let fold = &list[index];
        if is_closed(fold, level, &mut use_level, fold_level) {
            return Some((fold.top, fold.bot));
        }
        list = &fold.nested;
        level += 1;
    }
}

/// `zj` / `zk` (`updown`) and `[z` / `]z`: the line the cursor moves to, or `None`
/// (`foldMoveTo`).
fn move_to(
    tree: &[LFold],
    cursor: usize,
    updown: bool,
    forward: bool,
    count: usize,
    fold_level: usize,
) -> Option<usize> {
    let mut at = cursor;
    let mut moved = false;
    for _ in 0..count {
        let mut list = tree;
        if list.is_empty() {
            break;
        }
        let mut use_level = false;
        let mut level = 0;
        let mut found = at;
        let mut last = false;
        loop {
            let (index, hit) = find(list, at);
            // The fold the step is measured from; -1 when the first fold lies below the cursor.
            let mut reference = index as isize;
            if !hit {
                if !updown {
                    break;
                }
                // Moving down looks at a fold below the cursor, moving up at one above it.
                if forward {
                    if index >= list.len() {
                        break;
                    }
                    reference -= 1;
                } else if index == 0 {
                    break;
                }
                last = true;
            }
            if !last {
                if is_closed(&list[index], level, &mut use_level, fold_level) {
                    last = true;
                }
                // `[z` and `]z` stop at a closed fold.
                if last && !updown {
                    break;
                }
            }
            if updown {
                if forward {
                    if let Some(next) = usize::try_from(reference + 1)
                        .ok()
                        .and_then(|i| list.get(i))
                        && next.top > at
                    {
                        found = next.top;
                    }
                } else if let Some(before) = usize::try_from(reference - 1)
                    .ok()
                    .and_then(|i| list.get(i))
                    && reference > 0
                    && before.bot < at
                {
                    found = before.bot;
                }
            } else if forward {
                if list[index].bot > at {
                    found = list[index].bot;
                }
            } else if list[index].top < at {
                found = list[index].top;
            }
            if last {
                break;
            }
            list = &list[index].nested;
            level += 1;
        }
        if found == at {
            break;
        }
        at = found;
        moved = true;
    }
    moved.then_some(at)
}

impl Buffer {
    /// Lines (first, last) of the outermost closed fold that holds `line`, 0-based.
    pub fn closed_fold(&self, line: usize) -> Option<(usize, usize)> {
        let folds = &self.marks.folds;
        if folds.is_empty() || folds.disabled {
            return None;
        }
        closed_at(&folds.to_lines(self), line, folds.level)
    }

    /// Every fold as (first line, last line, closed), outermost first, for a host that draws them.
    pub fn folds(&self) -> Vec<(usize, usize, bool)> {
        self.marks.folds.report(|offset| self.line_of(offset))
    }

    /// Run `f` on the fold tree in line numbers and keep what it leaves.
    fn with_fold_lines<R>(&mut self, f: impl FnOnce(&mut Vec<LFold>, usize) -> R) -> R {
        let mut folds = std::mem::take(&mut self.marks.folds);
        let mut tree = folds.to_lines(self);
        let out = f(&mut tree, folds.level);
        folds.set_lines(&tree, self);
        self.marks.folds = folds;
        out
    }

    pub(crate) fn fold_create(&mut self, first: usize, last: usize) {
        self.with_fold_lines(|tree, _| create(tree, first, last));
    }

    /// Open (`opening`) or close the fold at `line`; whether anything changed and whether a fold
    /// was there.
    pub(crate) fn fold_set(&mut self, line: usize, opening: bool, recurse: bool) -> (bool, bool) {
        self.with_fold_lines(|tree, level| set_manual(tree, line, opening, recurse, level))
    }

    /// `zv`: open folds until `line` shows.
    pub(crate) fn fold_reveal(&mut self, line: usize) {
        for _ in 0..64 {
            if self.closed_fold(line).is_none() {
                break;
            }
            self.fold_set(line, true, false);
        }
    }

    /// `zd` (or `zD` with `recursive`): delete the fold at `line`; false when there is none.
    pub(crate) fn fold_delete(&mut self, line: usize, recursive: bool) -> bool {
        self.with_fold_lines(|tree, fold_level| {
            let mut path: Vec<usize> = Vec::new();
            let mut hit_path: Option<Vec<usize>> = None;
            let mut level = 0;
            let mut use_level = false;
            loop {
                let gap = list_at(tree, &path);
                let (index, hit) = find(gap, line);
                if !hit {
                    break;
                }
                path.push(index);
                hit_path = Some(path.clone());
                let fold = &list_at(tree, &path[..path.len() - 1])[index];
                // A closed fold is deleted whole; folds inside it are not looked at.
                if is_closed(fold, level, &mut use_level, fold_level) {
                    break;
                }
                level += 1;
            }
            let Some(path) = hit_path else {
                return false;
            };
            let Some((index, parents)) = path.split_last() else {
                return false;
            };
            let gap = list_at(tree, parents);
            let fold = gap.remove(*index);
            if !recursive {
                // Folds inside move one level up.
                let mut nested = fold.nested;
                if fold.state == FoldState::Level {
                    for inner in &mut nested {
                        inner.state = FoldState::Level;
                    }
                }
                for (offset, inner) in nested.into_iter().enumerate() {
                    gap.insert(*index + offset, inner);
                }
            }
            true
        })
    }

    pub(crate) fn fold_clear(&mut self) {
        self.marks.folds.top.clear();
    }

    /// `zR` / `zM` / `zr` / `zm`: set the fold level; every top-level fold then follows it.
    pub(crate) fn fold_level(&mut self, change: FoldLevel) {
        let max = deepest(&self.marks.folds.to_lines(self));
        let folds = &mut self.marks.folds;
        folds.level = match change {
            FoldLevel::All => max,
            FoldLevel::None => 0,
            FoldLevel::More(n) => folds.level.saturating_sub(n),
            FoldLevel::Less(n) => (folds.level + n).min(max),
        };
        for fold in &mut folds.top {
            fold.state = FoldState::Level;
        }
    }

    /// `zn` / `zN` / `zi`.
    pub(crate) fn fold_enable(&mut self, on: Option<bool>) {
        let folds = &mut self.marks.folds;
        folds.disabled = on.map_or(!folds.disabled, |on| !on);
    }

    /// The line `zj` / `zk` / `[z` / `]z` reach from `cursor`.
    pub(crate) fn fold_move(
        &self,
        cursor: usize,
        updown: bool,
        forward: bool,
        count: usize,
    ) -> Option<usize> {
        let folds = &self.marks.folds;
        move_to(
            &folds.to_lines(self),
            cursor,
            updown,
            forward,
            count,
            folds.level,
        )
    }

    pub fn has_folds(&self) -> bool {
        !self.marks.folds.is_empty()
    }
}

/// How `zR`, `zM`, `zr` and `zm` change the fold level.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FoldLevel {
    /// Open all (deepest nesting).
    All,
    /// Close all (level 0).
    None,
    /// `zm`: fewer levels open.
    More(usize),
    /// `zr`: more levels open.
    Less(usize),
}
