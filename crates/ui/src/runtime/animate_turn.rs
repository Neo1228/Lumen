//! Eased icon rotation: icons marked [`crate::El::rotate_eased`] turn from the angle they showed
//! to the angle the view now asks for (a disclosure chevron opening and closing).
//!
//! Matching is by element key. The first appearance of a key shows the angle at once, as do
//! reduced motion and zero-length frames. A change mid-flight continues from the angle on screen.

use super::animate_spec::{Transition, transitions};
use crate::runtime::Runtime;
use std::collections::HashMap;

/// Chevron turn: 200 ms ease-in-out (`transition-transform duration-200`).
const TURN: Transition = transitions::COLLAPSE;

#[derive(Clone, Copy, Debug)]
struct Turn {
    from: f32,
    to: f32,
    start: f64,
    settled: bool,
    seen: bool,
}

impl Turn {
    fn shown(&self, now: f64) -> f32 {
        if self.settled {
            return self.to;
        }
        let elapsed = (now - self.start).max(0.0) as f32;
        TURN.mix(self.from, self.to, elapsed, false)
    }
}

#[derive(Debug, Default)]
pub(super) struct Turns {
    map: HashMap<String, Turn>,
}

impl Turns {
    pub(super) fn active(&self) -> bool {
        self.map.values().any(|turn| !turn.settled)
    }

    /// Bookkeeping per frame; true while a repaint is needed (including the landing frame).
    pub(super) fn step(&mut self, now: f64) -> bool {
        let mut moving = false;
        for turn in self.map.values_mut().filter(|turn| !turn.settled) {
            moving = true;
            if now - turn.start >= f64::from(TURN.duration) {
                turn.settled = true;
            }
        }
        moving
    }

    pub(super) fn settle(&mut self) {
        for turn in self.map.values_mut() {
            turn.from = turn.to;
            turn.settled = true;
        }
    }

    fn begin_pass(&mut self) {
        for turn in self.map.values_mut() {
            turn.seen = false;
        }
    }

    fn end_pass(&mut self) {
        self.map.retain(|_, turn| turn.seen);
    }

    /// The angle to paint for `id` whose view angle is `target`.
    fn paint(&mut self, id: &str, target: f32, now: f64, instant: bool) -> f32 {
        match self.map.get_mut(id) {
            None => {
                self.map.insert(
                    id.to_owned(),
                    Turn {
                        from: target,
                        to: target,
                        start: now,
                        settled: true,
                        seen: true,
                    },
                );
                target
            }
            Some(turn) => {
                turn.seen = true;
                if (turn.to - target).abs() > f32::EPSILON {
                    let shown = turn.shown(now);
                    turn.from = if instant { target } else { shown };
                    turn.to = target;
                    turn.start = now;
                    turn.settled = instant;
                } else if instant {
                    turn.settled = true;
                }
                turn.shown(now)
            }
        }
    }
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: replace each easing icon's angle by its in-between angle.
    pub(super) fn settle_turns(&mut self) {
        let now = self.time;
        let instant = self.instant_frame || self.reduce_motion;
        self.turns.begin_pass();
        let mut dupes: HashMap<&str, u32> = HashMap::new();
        for (index, key) in &self.scene.turners {
            let Some(icon) = self.scene.icons.get_mut(*index as usize) else {
                continue;
            };
            let seen = dupes.entry(key).or_insert(0);
            let id = if *seen == 0 {
                key.to_string()
            } else {
                format!("{key}#{seen}")
            };
            *seen += 1;
            icon.rotation = self.turns.paint(&id, icon.rotation, now, instant);
        }
        self.turns.end_pass();
    }
}
