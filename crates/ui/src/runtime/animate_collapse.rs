//! Collapsible height reveal of containers marked [`crate::El::collapse`]: opening eases the
//! height from 0 to the content height over 200 ms ease-out (`collapsible-down`), closing eases it
//! back over 180 ms ease-out (`collapsible-up`), with the paint's opacity following the same
//! fraction. The view and tree are unchanged while it runs: the layout reads the shown fraction
//! and the runtime rebuilds the scene each frame.

use super::animate_spec::{Transition, transitions};
use crate::el::{El, MAX_TREE_DEPTH};
use crate::geometry::Color;
use crate::runtime::Runtime;
use crate::scene::CollapseRange;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
struct CollapseTrack {
    from: f32,
    to: f32,
    start: f64,
    transition: Transition,
    settled: bool,
    seen: bool,
}

impl CollapseTrack {
    fn shown(&self, now: f64) -> f32 {
        if self.settled {
            return self.to;
        }
        let elapsed = (now - self.start).max(0.0) as f32;
        self.transition.mix(self.from, self.to, elapsed, false)
    }
}

#[derive(Debug, Default)]
pub(super) struct Collapses {
    map: HashMap<String, CollapseTrack>,
}

impl Collapses {
    pub(super) fn shown(&self, key: &str, now: f64) -> Option<f32> {
        self.map.get(key).map(|track| track.shown(now))
    }

    pub(super) fn active(&self) -> bool {
        self.map.values().any(|track| !track.settled)
    }
}

fn collect(el: &El, depth: usize, out: &mut Vec<(String, bool, Option<Transition>)>) {
    if let (Some(open), Some(key)) = (el.style.collapse, el.key.as_deref()) {
        out.push((key.to_owned(), open, el.style.collapse_curve));
    }
    if depth < MAX_TREE_DEPTH {
        for child in &el.children {
            collect(child, depth + 1, out);
        }
    }
}

impl<S: 'static> Runtime<S> {
    /// Learn the collapse targets of a fresh tree: a changed `open` starts a reveal from the
    /// fraction on screen; new keys start from 0 (an open one reveals on mount).
    pub(super) fn settle_collapse_targets(&mut self) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let mut targets = Vec::new();
        collect(tree, 0, &mut targets);
        let now = self.time;
        let instant = self.reduce_motion || self.instant_frame;
        for track in self.collapses.map.values_mut() {
            track.seen = false;
        }
        for (key, open, curve) in targets {
            let to = if open { 1.0 } else { 0.0 };
            let transition = curve.unwrap_or(if open {
                transitions::COLLAPSE_OPEN
            } else {
                transitions::COLLAPSE_CLOSE
            });
            match self.collapses.map.get_mut(&key) {
                None => {
                    let from = if instant { to } else { 0.0 };
                    self.collapses.map.insert(
                        key,
                        CollapseTrack {
                            from,
                            to,
                            start: now,
                            transition,
                            settled: instant || (from - to).abs() < 1e-4,
                            seen: true,
                        },
                    );
                }
                Some(track) => {
                    track.seen = true;
                    if (track.to - to).abs() > 1e-4 {
                        let shown = track.shown(now);
                        track.from = if instant { to } else { shown };
                        track.to = to;
                        track.start = now;
                        track.transition = transition;
                        track.settled = instant || (track.from - to).abs() < 1e-4;
                    } else if instant {
                        track.from = to;
                        track.settled = true;
                    }
                }
            }
        }
        self.collapses.map.retain(|_, track| track.seen);
    }

    /// Advance the collapse clock; true while a rebuild is needed (including the landing frame).
    pub(super) fn step_collapses(&mut self, now: f64) -> bool {
        let mut moving = false;
        for track in self.collapses.map.values_mut().filter(|t| !t.settled) {
            moving = true;
            let elapsed = (now - track.start).max(0.0) as f32;
            if elapsed >= track.transition.duration {
                track.from = track.to;
                track.settled = true;
            }
        }
        moving
    }

    /// Multiply the opacity of the primitives inside each collapsing element by its fraction.
    pub(super) fn apply_collapse_opacity(&mut self) {
        let ranges: Vec<CollapseRange> = self.scene.collapses.clone();
        for range in &ranges {
            let factor = range.progress.clamp(0.0, 1.0);
            if factor >= 0.999 {
                continue;
            }
            for i in range.rects.start as usize..range.rects.end as usize {
                if let Some(p) = self.scene.rects.get_mut(i) {
                    p.fill = fade(p.fill, factor);
                    p.border_color = fade(p.border_color, factor);
                }
            }
            for i in range.texts.start as usize..range.texts.end as usize {
                if let Some(p) = self.scene.texts.get_mut(i) {
                    p.color = fade(p.color, factor);
                }
            }
            for i in range.icons.start as usize..range.icons.end as usize {
                if let Some(p) = self.scene.icons.get_mut(i) {
                    p.color = fade(p.color, factor);
                }
            }
        }
    }

    pub(super) fn collapsing(&self) -> bool {
        self.collapses.active()
    }
}

fn fade(c: Color, factor: f32) -> Color {
    c.alpha((f32::from(c.a) * factor).round().clamp(0.0, 255.0) as u8)
}
