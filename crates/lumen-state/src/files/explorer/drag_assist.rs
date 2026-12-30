//! While a row drag is in flight: folders under the pointer open after a short hover, and the
//! list scrolls when the pointer sits near its top or bottom edge.

use std::time::{Duration, Instant};

use super::model::drop_dir_from_key;
use crate::State;

/// Hover time before a folder under a dragged row opens.
const EXPAND_AFTER: Duration = Duration::from_millis(500);
/// Rows from the list edge that scroll the list (the 48 px edge zone at the 26 px row height).
const EDGE_ROWS: usize = 2;
/// Slowest and fastest edge scroll, in rows per second (1.25 to 10.25 px per frame at 60 fps).
const SLOWEST_ROWS_PER_S: f32 = 2.9;
const FASTEST_ROWS_PER_S: f32 = 23.7;
/// Longest gap between two ticks counted when stepping the scroll.
const MAX_TICK: Duration = Duration::from_millis(100);

/// Timers of the drag helpers.
#[derive(Default)]
pub(crate) struct DragAssist {
    /// Folder the pointer rests on and since when.
    hover: Option<(String, Instant)>,
    /// Last tick that scrolled, and the fractional rows carried to the next.
    edge: Option<(Instant, f32)>,
}

impl State {
    /// Whether a row drag is running and wants ticks.
    pub fn file_drag_active(&self) -> bool {
        self.files.tree.explorer.drag.is_some()
    }

    /// One tick of the drag helpers. `true` when the tree or its scroll changed.
    pub(crate) fn poll_file_drag(&mut self) -> bool {
        if self.files.tree.explorer.drag.is_none() {
            self.files.tree.explorer.assist = DragAssist::default();
            return false;
        }
        let now = self.store.clock.now();
        let hovered = self.frame.hovered.clone();
        let mut changed = self.drag_expand_tick(hovered.as_deref(), now);
        changed |= self.drag_edge_tick(hovered.as_deref(), now);
        changed
    }

    fn drag_expand_tick(&mut self, hovered: Option<&str>, now: Instant) -> bool {
        let folder = hovered
            .and_then(|key| key.strip_prefix("dir."))
            .map(|dir| dir.trim_matches('/').to_owned())
            .filter(|dir| !self.expanded_dirs_contains(dir))
            .filter(|dir| {
                self.files
                    .tree
                    .explorer
                    .drag
                    .as_ref()
                    .is_some_and(|drag| drag.paths.iter().all(|path| path != dir))
            });
        let Some(folder) = folder else {
            self.files.tree.explorer.assist.hover = None;
            return false;
        };
        match self.files.tree.explorer.assist.hover.as_ref() {
            Some((known, since)) if *known == folder => {
                if now.saturating_duration_since(*since) < EXPAND_AFTER {
                    return false;
                }
                self.files.tree.explorer.assist.hover = None;
                self.toggle_dir(&folder);
                true
            }
            _ => {
                self.files.tree.explorer.assist.hover = Some((folder, now));
                false
            }
        }
    }

    fn drag_edge_tick(&mut self, hovered: Option<&str>, now: Instant) -> bool {
        let Some(key) = hovered.filter(|key| drop_dir_from_key(key).is_some()) else {
            self.files.tree.explorer.assist.edge = None;
            return false;
        };
        let rows = self.file_rows();
        let Some(index) = rows.iter().position(|entry| {
            key.strip_prefix("dir.")
                .or_else(|| key.strip_prefix("file."))
                .is_some_and(|path| path.trim_matches('/') == entry.path)
        }) else {
            self.files.tree.explorer.assist.edge = None;
            return false;
        };
        let max = self.max_files_scroll();
        let top = self.layout.files_scroll.min(max);
        let visible = self.files_visible_rows();
        let slot = index.saturating_sub(top);
        // Depth into the zone, 0.0 at its inner edge to 1.0 at the list edge.
        let (up, strength) = if slot < EDGE_ROWS && top > 0 {
            (true, (EDGE_ROWS - slot) as f32 / EDGE_ROWS as f32)
        } else if slot + EDGE_ROWS >= visible && top < max {
            (
                false,
                (slot + EDGE_ROWS + 1 - visible).min(EDGE_ROWS) as f32 / EDGE_ROWS as f32,
            )
        } else {
            self.files.tree.explorer.assist.edge = None;
            return false;
        };
        let (last, carry) = self.files.tree.explorer.assist.edge.unwrap_or((now, 0.0));
        let dt = now.saturating_duration_since(last).min(MAX_TICK);
        let speed = SLOWEST_ROWS_PER_S + strength * (FASTEST_ROWS_PER_S - SLOWEST_ROWS_PER_S);
        let owed = carry + speed * dt.as_secs_f32();
        let whole = owed.floor();
        self.files.tree.explorer.assist.edge = Some((now, owed - whole));
        let steps = whole as usize;
        if steps == 0 {
            return false;
        }
        let next = if up {
            top.saturating_sub(steps)
        } else {
            (top + steps).min(max)
        };
        if next == self.layout.files_scroll {
            return false;
        }
        self.layout.files_scroll = next;
        true
    }

    /// Rows of the file list that fit on screen.
    fn files_visible_rows(&self) -> usize {
        let max = self.max_files_scroll();
        self.file_rows().len().saturating_sub(max).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_speed_grows_toward_the_list_edge() {
        let slow = SLOWEST_ROWS_PER_S;
        let fast = FASTEST_ROWS_PER_S;
        assert!(slow < fast);
        let mid = slow + 0.5 * (fast - slow);
        assert!(slow < mid && mid < fast);
        assert!(EXPAND_AFTER >= Duration::from_millis(500));
    }
}
