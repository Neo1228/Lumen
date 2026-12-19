//! Static text: the words a frame paints that no element names.
//!
//! A chat message, a code line, a terminal row or a status caption is painted text, not an element
//! with a label. Without a node for it a screen reader finds the container and nothing to read.
//! This pass turns the visible text primitives of the scene into `Role::Label` runs, attached to
//! the innermost element that holds them:
//!
//! - text inside a control that already has a name (a button, a text input, a slider) is skipped,
//!   because the control's own name and value are what an assistive technology should announce;
//! - text the owner's label already says is skipped (no double reading);
//! - runs on one visual line join into one node, so a styled sentence reads as a sentence;
//! - clipped-out and off-screen text is skipped.

use std::collections::HashMap;

use lumen_ui::{Rect, Scene};

use super::nodes::needs_own_name;
use super::tree::Entry;

/// Most static runs one frame exposes: a bound on the tree for a frame full of tiny labels.
pub(super) const MAX_STATIC_RUNS: usize = 4000;

/// One run of static text and the element slot it belongs to (`None` = the window).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct StaticRun {
    pub(super) owner: Option<usize>,
    pub(super) rect: Rect,
    pub(super) text: String,
}

/// A text primitive that survived the filters.
struct Piece<'a> {
    owner: usize,
    rect: Rect,
    size: f32,
    text: &'a str,
}

/// Static runs of `scene` in reading order, grouped by owner slot (`usize::MAX` = window).
pub(super) fn collect(
    scene: &Scene,
    entries: &[Entry<'_>],
    active_layer: u8,
    window: (f32, f32),
) -> Vec<StaticRun> {
    if scene.texts.is_empty() {
        return Vec::new();
    }
    let finder = OwnerFinder::new(entries);
    let mut pieces: Vec<Piece<'_>> = Vec::new();
    for text in &scene.texts {
        if text.layer < active_layer || text.content.trim().is_empty() {
            continue;
        }
        let Some(rect) = visible(text.rect, text.clip, window) else {
            continue;
        };
        let (cx, cy) = rect.center();
        let owner = finder.owner_of(cx, cy);
        if let Some(slot) = owner {
            let entry = &entries[slot];
            if owner_names_itself(entry, text.content.trim()) {
                continue;
            }
        }
        pieces.push(Piece {
            owner: owner.unwrap_or(usize::MAX),
            rect,
            size: text.size.max(1.0),
            text: text.content.trim_end_matches('\n'),
        });
    }
    // Reading order: owner, then top to bottom.
    pieces.sort_by(|a, b| {
        a.owner
            .cmp(&b.owner)
            .then(a.rect.y.total_cmp(&b.rect.y))
            .then(a.rect.x.total_cmp(&b.rect.x))
    });
    let mut out: Vec<StaticRun> = Vec::new();
    let mut line: Vec<&Piece<'_>> = Vec::new();
    let mut line_rect = Rect::default();
    for piece in &pieces {
        let same_line = line.first().is_some_and(|first| {
            first.owner == piece.owner && overlaps_vertically(line_rect, piece.rect)
        });
        if same_line {
            line_rect = union(line_rect, piece.rect);
            line.push(piece);
            continue;
        }
        flush_line(&mut line, &mut out);
        line_rect = piece.rect;
        line.push(piece);
    }
    flush_line(&mut line, &mut out);
    out.truncate(MAX_STATIC_RUNS);
    out
}

/// The part of `rect` a viewer can see, or `None` when none of it is.
fn visible(rect: Rect, clip: Option<Rect>, window: (f32, f32)) -> Option<Rect> {
    if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let mut left = rect.x;
    let mut top = rect.y;
    let mut right = rect.right();
    let mut bottom = rect.bottom();
    if let Some(clip) = clip {
        left = left.max(clip.x);
        top = top.max(clip.y);
        right = right.min(clip.right());
        bottom = bottom.min(clip.bottom());
    }
    left = left.max(0.0);
    top = top.max(0.0);
    right = right.min(window.0);
    bottom = bottom.min(window.1);
    (right > left && bottom > top).then(|| Rect::new(left, top, right - left, bottom - top))
}

fn union(a: Rect, b: Rect) -> Rect {
    let left = a.x.min(b.x);
    let top = a.y.min(b.y);
    Rect::new(
        left,
        top,
        a.right().max(b.right()) - left,
        a.bottom().max(b.bottom()) - top,
    )
}

/// Whether two boxes share at least half of the shorter one's height.
fn overlaps_vertically(a: Rect, b: Rect) -> bool {
    let shared = a.bottom().min(b.bottom()) - a.y.max(b.y);
    shared >= 0.5 * a.h.min(b.h)
}

/// Whether the owner's own name or value already covers `text`.
fn owner_names_itself(entry: &Entry<'_>, text: &str) -> bool {
    let hit = entry.hit;
    if needs_own_name(hit) {
        return true;
    }
    hit.label
        .as_deref()
        .is_some_and(|label| label.contains(text))
}

/// Join the pieces of one visual line (sorted by x) into runs: pieces close together read as one
/// sentence, pieces far apart (table cells, a title and its far-right time) stay separate.
fn flush_line(line: &mut Vec<&Piece<'_>>, out: &mut Vec<StaticRun>) {
    if line.is_empty() {
        return;
    }
    line.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    let mut current: Option<(StaticRun, f32)> = None;
    for piece in line.iter() {
        let owner = (piece.owner != usize::MAX).then_some(piece.owner);
        match current.as_mut() {
            Some((run, size)) if joins(run, *size, piece) => {
                let gap = piece.rect.x - run.rect.right();
                let spaced = run.text.ends_with(char::is_whitespace)
                    || piece.text.starts_with(char::is_whitespace);
                if !spaced && gap > 0.15 * *size {
                    run.text.push(' ');
                }
                run.text.push_str(piece.text);
                run.rect = union(run.rect, piece.rect);
            }
            _ => {
                if let Some((run, _)) = current.take() {
                    push_run(out, run);
                }
                current = Some((
                    StaticRun {
                        owner,
                        rect: piece.rect,
                        text: piece.text.to_owned(),
                    },
                    piece.size,
                ));
            }
        }
    }
    if let Some((run, _)) = current.take() {
        push_run(out, run);
    }
    line.clear();
}

fn joins(run: &StaticRun, size: f32, piece: &Piece<'_>) -> bool {
    let single_line = |height: f32, size: f32| height <= size * 1.9;
    single_line(run.rect.h, size)
        && single_line(piece.rect.h, piece.size)
        && piece.rect.x - run.rect.right() <= 1.5 * size
        && !piece.text.contains('\n')
        && !run.text.contains('\n')
}

fn push_run(out: &mut Vec<StaticRun>, run: StaticRun) {
    let duplicate = out.last().is_some_and(|last| {
        last.owner == run.owner && last.rect == run.rect && last.text == run.text
    });
    if !duplicate {
        out.push(run);
    }
}

/// Finds the innermost element under a point: the last entry (document order puts children after
/// parents) whose rect contains it, through a coarse grid so a frame of thousands of hits stays
/// linear.
struct OwnerFinder<'a> {
    entries: &'a [Entry<'a>],
    grid: HashMap<(i32, i32), Vec<usize>>,
    large: Vec<usize>,
}

const CELL: f32 = 64.0;
/// An element covering more cells than this is checked linearly instead of being indexed.
const MAX_CELLS: i64 = 48;

impl<'a> OwnerFinder<'a> {
    fn new(entries: &'a [Entry<'a>]) -> Self {
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        let mut large = Vec::new();
        for (slot, entry) in entries.iter().enumerate() {
            let rect = entry.hit.rect;
            let (x0, y0) = cell_of(rect.x, rect.y);
            let (x1, y1) = cell_of(rect.right(), rect.bottom());
            let count = i64::from(x1 - x0 + 1) * i64::from(y1 - y0 + 1);
            if count > MAX_CELLS {
                large.push(slot);
                continue;
            }
            for cx in x0..=x1 {
                for cy in y0..=y1 {
                    grid.entry((cx, cy)).or_default().push(slot);
                }
            }
        }
        Self {
            entries,
            grid,
            large,
        }
    }

    fn owner_of(&self, x: f32, y: f32) -> Option<usize> {
        let in_cell = self.grid.get(&cell_of(x, y)).into_iter().flatten().copied();
        in_cell
            .chain(self.large.iter().copied())
            .filter(|slot| self.entries[*slot].hit.rect.contains(x, y))
            .max()
    }
}

fn cell_of(x: f32, y: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (y / CELL).floor() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_pieces_on_one_line_only() {
        let a = Rect::new(0.0, 0.0, 40.0, 14.0);
        let b = Rect::new(44.0, 1.0, 30.0, 14.0);
        let below = Rect::new(0.0, 30.0, 30.0, 14.0);
        assert!(overlaps_vertically(a, b));
        assert!(!overlaps_vertically(a, below));
    }

    #[test]
    fn visible_cuts_to_clip_and_window() {
        let rect = Rect::new(-10.0, 0.0, 100.0, 20.0);
        assert_eq!(
            visible(rect, None, (50.0, 100.0)),
            Some(Rect::new(0.0, 0.0, 50.0, 20.0))
        );
        let clip = Rect::new(60.0, 0.0, 10.0, 20.0);
        assert_eq!(
            visible(rect, Some(clip), (500.0, 100.0)),
            Some(Rect::new(60.0, 0.0, 10.0, 20.0))
        );
        assert_eq!(
            visible(rect, Some(Rect::new(200.0, 0.0, 5.0, 5.0)), (500.0, 100.0)),
            None
        );
        assert_eq!(
            visible(Rect::new(0.0, 0.0, 0.0, 5.0), None, (9.0, 9.0)),
            None
        );
    }
}
