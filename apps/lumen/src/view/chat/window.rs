//! Windowed building of a message: which vertical part of it is on screen, a column that only
//! builds the items that part touches, and the memo that keeps the layout of the rest.
//!
//! A frame used to wrap, measure and build every line of a visible message, so a long reply cost
//! as much as its whole text on every frame and every key. Heights now come from memoised block
//! layouts (keyed by the block's content, so a streamed append lays out only what changed) and
//! `El` nodes are built only for what [`Span`] touches. An item outside the span keeps its height
//! and has no element.

use crate::view::prelude::*;
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Rows a block that is one item (a code block, a table, a quote, a bubble) may hold before only
/// the rows in view are built.
pub(in crate::view) const WHOLE_ROWS: usize = 48;

/// The vertical range that is on screen, in the coordinates of whatever is being built.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Span {
    top: f32,
    bottom: f32,
}

impl Span {
    /// Everything is wanted (a full build).
    pub(in crate::view) const ALL: Self = Self {
        top: f32::NEG_INFINITY,
        bottom: f32::INFINITY,
    };
    /// Only heights are wanted (measuring).
    pub(in crate::view) const NONE: Self = Self {
        top: f32::INFINITY,
        bottom: f32::NEG_INFINITY,
    };

    pub(in crate::view) fn new(top: f32, bottom: f32) -> Self {
        Self { top, bottom }
    }

    /// Whether `[y, y + h)` touches the span, with a pixel of slack so rounding in the caller's
    /// running offset can never drop an item the slicer keeps.
    pub(in crate::view) fn hits(self, y: f32, h: f32) -> bool {
        y + h > self.top - 1.0 && y < self.bottom + 1.0
    }

    /// The same span as seen from `y` further down.
    pub(in crate::view) fn below(self, y: f32) -> Self {
        Self {
            top: self.top - y,
            bottom: self.bottom - y,
        }
    }

    /// Which of `count` rows of height `row_h` starting at `first_y` to build. Short runs are
    /// built whole.
    pub(in crate::view) fn rows(
        self,
        first_y: f32,
        row_h: f32,
        count: usize,
    ) -> std::ops::Range<usize> {
        if count <= WHOLE_ROWS {
            return 0..count;
        }
        let clamp = |at: f32| (at.max(0.0) as usize).min(count);
        let from = clamp(((self.top - first_y) / row_h).floor() - 1.0);
        let to = clamp(((self.bottom - first_y) / row_h).ceil() + 1.0);
        from..to.max(from)
    }
}

/// A message's (or block's) items top to bottom: every height, and the element of each item that
/// was built. An element is large, so one nobody will see takes no room at all.
#[derive(Default)]
pub(in crate::view) struct Items {
    heights: Vec<f32>,
    /// `(item index, element)`, in item order.
    built: Vec<(usize, El)>,
}

impl Items {
    /// The height of every item.
    pub(in crate::view) fn heights(&self) -> &[f32] {
        &self.heights
    }

    /// Items so far, built or not.
    pub(in crate::view) fn len(&self) -> usize {
        self.heights.len()
    }

    /// Height of the last item (what the next block's margin collapses with).
    pub(in crate::view) fn last_height(&self) -> Option<f32> {
        self.heights.last().copied()
    }

    /// Height of everything so far.
    pub(in crate::view) fn height(&self) -> f32 {
        self.heights.iter().sum()
    }

    /// Add an item whose element is already built.
    pub(in crate::view) fn add(&mut self, h: f32, element: El) {
        self.built.push((self.heights.len(), element));
        self.heights.push(h);
    }

    /// Add the items of `more` after these.
    pub(in crate::view) fn append(&mut self, more: Self) {
        let base = self.heights.len();
        self.built.extend(
            more.built
                .into_iter()
                .map(|(n, element)| (base + n, element)),
        );
        self.heights.extend(more.heights);
    }

    /// Take the last item off.
    pub(in crate::view) fn pop(&mut self) -> Self {
        let mut last = Self::default();
        if let Some(h) = self.heights.pop() {
            last.heights.push(h);
            if self
                .built
                .last()
                .is_some_and(|(n, _)| *n == self.heights.len())
                && let Some((_, element)) = self.built.pop()
            {
                last.built.push((0, element));
            }
        }
        last
    }

    /// Change every built element: `change` gets its item index, its top and its height.
    pub(in crate::view) fn map_built(&mut self, mut change: impl FnMut(usize, f32, f32, El) -> El) {
        let (mut next, mut y) = (0usize, 0.0_f32);
        for (n, element) in &mut self.built {
            while next < *n {
                y += self.heights[next];
                next += 1;
            }
            let taken = std::mem::replace(element, row());
            *element = change(*n, y, self.heights[*n], taken);
        }
    }

    /// Every item in order: its height and, when it was built, its element.
    pub(in crate::view) fn into_each(self) -> impl Iterator<Item = (f32, Option<El>)> {
        let mut built = self.built.into_iter().peekable();
        self.heights.into_iter().enumerate().map(move |(n, h)| {
            let element = built
                .next_if(|(at, _)| *at == n)
                .map(|(_, element)| element);
            (h, element)
        })
    }

    /// `(height, element)` pairs, an empty row standing for an element that was not built.
    pub(in crate::view) fn into_pairs(self) -> Vec<(f32, El)> {
        self.into_each()
            .map(|(h, element)| (h, element.unwrap_or_else(row)))
            .collect()
    }
}

/// Items collected top to bottom; only those in the span are built.
pub(in crate::view) struct Column {
    items: Items,
    span: Span,
    y: f32,
}

impl Column {
    pub(in crate::view) fn new(span: Span) -> Self {
        Self {
            items: Items::default(),
            span,
            y: 0.0,
        }
    }

    /// Add an item `h` tall; `build` gets the span in the item's own coordinates.
    pub(in crate::view) fn push(&mut self, h: f32, build: impl FnOnce(Span) -> El) {
        if self.span.hits(self.y, h) {
            let element = build(self.span.below(self.y));
            self.items.add(h, element);
        } else {
            self.items.heights.push(h);
        }
        self.y += h;
    }

    /// Add items built over [`Self::rest`].
    pub(in crate::view) fn append(&mut self, items: Items) {
        self.y += items.height();
        self.items.append(items);
    }

    /// Add already built items.
    pub(in crate::view) fn extend(&mut self, items: impl IntoIterator<Item = (f32, El)>) {
        for (h, element) in items {
            self.y += h;
            self.items.add(h, element);
        }
    }

    /// Items so far.
    pub(in crate::view) fn len(&self) -> usize {
        self.items.len()
    }

    /// Height of the last item (what the next block's margin collapses with).
    pub(in crate::view) fn last_height(&self) -> Option<f32> {
        self.items.last_height()
    }

    /// The span in the coordinates of the next item.
    pub(in crate::view) fn rest(&self) -> Span {
        self.span.below(self.y)
    }

    pub(in crate::view) fn finish(self) -> Items {
        self.items
    }
}

const HASH_MUL: u64 = 0x517c_c1b7_2722_0a95;

pub(in crate::view) fn mix(hash: u64, word: u64) -> u64 {
    (hash.rotate_left(5) ^ word).wrapping_mul(HASH_MUL)
}

/// Word-at-a-time hash: a one-word difference always shows, far cheaper than byte-wise FNV.
pub(in crate::view) fn hash_str(seed: u64, text: &str) -> u64 {
    let bytes = text.as_bytes();
    let mut hash = mix(seed, bytes.len() as u64);
    let (words, rest) = bytes.as_chunks::<8>();
    for word in words {
        hash = mix(hash, u64::from_le_bytes(*word));
    }
    let mut tail = 0u64;
    for (shift, byte) in rest.iter().enumerate() {
        tail |= u64::from(*byte) << (shift * 8);
    }
    mix(hash, tail)
}

/// Which builder a memo entry belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::view) enum MemoKind {
    Wrapped,
    Lines,
    List,
    Table,
    TableText,
    Code,
    CodeKeys,
    PlainLen,
    Bubble,
}

/// What a memo entry was made from: two independent hashes of the content, so equal keys mean
/// equal content, and the layout inputs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::view) struct MemoKey {
    kind: MemoKind,
    content: [u64; 2],
    params: u64,
}

impl MemoKey {
    /// A key over the pieces of `content` and the numbers in `params`.
    pub(in crate::view) fn new<'a>(
        kind: MemoKind,
        content: impl IntoIterator<Item = &'a str>,
        params: &[u64],
    ) -> Self {
        let mut hashes = [0xcbf2_9ce4_8422_2325_u64, 0x9e37_79b9_7f4a_7c15];
        for piece in content {
            hashes[0] = hash_str(hashes[0], piece);
            hashes[1] = hash_str(hashes[1].rotate_left(17), piece);
        }
        Self {
            kind,
            content: hashes,
            params: params.iter().fold(0, |hash, value| mix(hash, *value)),
        }
    }

    /// One number for the builder, the content's first hash and the inputs.
    pub(in crate::view) fn params_hash(self) -> u64 {
        mix(mix(self.content[0], self.params), self.kind as u64)
    }
}

/// Bytes of memoised layout past which unused entries are dropped.
const MEMO_BYTES: usize = 24 * 1024 * 1024;
/// Layout passes an entry may stay unused before an overflow sweep drops it.
const MEMO_KEEP_PASSES: u64 = 2;

struct MemoEntry {
    value: Rc<dyn Any>,
    cost: usize,
    used: u64,
}

#[derive(Default)]
struct Memo {
    map: HashMap<MemoKey, MemoEntry>,
    bytes: usize,
    pass: u64,
}

impl Memo {
    fn sweep(&mut self) {
        let floor = self.pass.saturating_sub(MEMO_KEEP_PASSES);
        self.map.retain(|_, entry| entry.used >= floor);
        self.bytes = self.map.values().map(|entry| entry.cost).sum();
        if self.bytes > MEMO_BYTES / 4 * 3 {
            self.map.clear();
            self.bytes = 0;
        }
    }
}

thread_local! {
    static MEMO: RefCell<Memo> = RefCell::new(Memo::default());
}

/// A new layout pass: what is used from now on survives the next sweep.
pub(in crate::view) fn memo_pass() {
    MEMO.with(|memo| memo.borrow_mut().pass += 1);
}

/// The memoised value of `key`, built on a miss. `cost` is its size in bytes, roughly.
pub(in crate::view) fn memo<T: 'static>(
    key: MemoKey,
    cost: usize,
    build: impl FnOnce() -> T,
) -> Rc<T> {
    let known = MEMO.with(|memo| {
        let mut memo = memo.borrow_mut();
        let pass = memo.pass;
        let entry = memo.map.get_mut(&key)?;
        entry.used = pass;
        Rc::clone(&entry.value).downcast::<T>().ok()
    });
    if let Some(value) = known {
        return value;
    }
    // Built outside the borrow: a layout asks the memo for its wrapped lines.
    let value = Rc::new(build());
    MEMO.with(|memo| {
        let mut memo = memo.borrow_mut();
        if memo.bytes + cost > MEMO_BYTES {
            memo.sweep();
        }
        let entry = MemoEntry {
            value: value.clone(),
            cost,
            used: memo.pass,
        };
        if let Some(old) = memo.map.insert(key, entry) {
            memo.bytes = memo.bytes.saturating_sub(old.cost);
        }
        memo.bytes += cost;
    });
    value
}

/// Forget every memoised layout (tests).
#[cfg(test)]
pub(in crate::view) fn memo_reset() {
    MEMO.with(|memo| *memo.borrow_mut() = Memo::default());
}

/// Entries and bytes held (tests).
#[cfg(test)]
pub(in crate::view) fn memo_size() -> (usize, usize) {
    MEMO.with(|memo| {
        let memo = memo.borrow();
        (memo.map.len(), memo.bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_items_in_the_span_are_built() {
        let mut built = Vec::new();
        let mut column = Column::new(Span::new(100.0, 160.0));
        for n in 0..20 {
            column.push(20.0, |_| {
                built.push(n);
                row()
            });
        }
        let items = column.finish();
        assert_eq!((items.len(), items.height()), (20, 400.0));
        assert_eq!(built, [4, 5, 6, 7, 8]);
        let kept: Vec<usize> = items
            .into_each()
            .enumerate()
            .filter_map(|(n, (_, element))| element.map(|_| n))
            .collect();
        assert_eq!(kept, [4, 5, 6, 7, 8]);
    }

    #[test]
    fn short_runs_are_built_whole_and_long_ones_by_row() {
        let span = Span::new(1000.0, 1160.0);
        assert_eq!(span.rows(0.0, 16.0, 40), 0..40);
        assert_eq!(span.rows(0.0, 16.0, 1000), 61..74);
        assert_eq!(Span::ALL.rows(0.0, 16.0, 1000), 0..1000);
        assert!(Span::NONE.rows(0.0, 16.0, 1000).is_empty());
    }

    #[test]
    fn the_memo_drops_what_no_recent_pass_used() {
        memo_reset();
        let key = |n: usize| MemoKey::new(MemoKind::Wrapped, [n.to_string().as_str()], &[1]);
        memo(key(0), MEMO_BYTES / 2, || 0usize);
        for _ in 0..4 {
            memo_pass();
        }
        memo(key(1), MEMO_BYTES / 2 + 1, || 1usize);
        assert_eq!(memo_size(), (1, MEMO_BYTES / 2 + 1));
        assert_eq!(*memo(key(1), 1, || 7usize), 1, "a hit does not rebuild");
        memo_reset();
    }
}
