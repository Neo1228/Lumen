//! Timed fades of the runtime's own overlays: hover and press tint, focus ring, scrollbar thumb.
//!
//! A fade holds a value that eases from where it was to a new target. Retargeting mid-flight
//! continues from the value shown, so quick pointer sweeps never jump. Under reduced motion
//! (and on a zero-length frame, which hosts use to settle a scene) a retarget lands at once.

use super::animate_spec::Transition;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
struct Fade {
    from: f32,
    to: f32,
    start: f64,
    transition: Transition,
    settled: bool,
}

impl Fade {
    fn value(&self, now: f64, reduce: bool) -> f32 {
        if self.settled {
            return self.to;
        }
        let elapsed = (now - self.start).max(0.0) as f32;
        self.transition.mix(self.from, self.to, elapsed, reduce)
    }

    fn done(&self, now: f64) -> bool {
        now - self.start >= f64::from(self.transition.duration)
    }
}

/// Fades by id (`channel:key`).
#[derive(Debug, Default)]
pub(super) struct Fades {
    map: HashMap<String, Fade>,
}

impl Fades {
    /// Move `id` to `to`. A new id starts at 0. `instant` lands without easing.
    pub(super) fn retarget(
        &mut self,
        id: &str,
        to: f32,
        now: f64,
        transition: Transition,
        instant: bool,
    ) {
        let reduce = instant;
        match self.map.get_mut(id) {
            Some(fade) if (fade.to - to).abs() < f32::EPSILON => {
                if instant && !fade.settled {
                    fade.from = to;
                    fade.settled = true;
                }
            }
            Some(fade) => {
                let shown = fade.value(now, reduce);
                *fade = Fade {
                    from: if instant { to } else { shown },
                    to,
                    start: now,
                    transition,
                    settled: instant,
                };
            }
            None => {
                if to == 0.0 {
                    return;
                }
                self.map.insert(
                    id.to_owned(),
                    Fade {
                        from: if instant { to } else { 0.0 },
                        to,
                        start: now,
                        transition,
                        settled: instant,
                    },
                );
            }
        }
    }

    /// Current value of `id` (0 when absent).
    pub(super) fn value(&self, id: &str, now: f64) -> f32 {
        self.map.get(id).map_or(0.0, |fade| fade.value(now, false))
    }

    /// Target of `id` (0 when absent).
    pub(super) fn target(&self, id: &str) -> f32 {
        self.map.get(id).map_or(0.0, |fade| fade.to)
    }

    /// Ids with the given prefix, sorted, with their values above `floor`.
    pub(super) fn live(&self, prefix: &str, now: f64, floor: f32) -> Vec<(String, f32)> {
        let mut out: Vec<(String, f32)> = self
            .map
            .iter()
            .filter_map(|(id, fade)| {
                let key = id.strip_prefix(prefix)?;
                let value = fade.value(now, false);
                (value > floor).then(|| (key.to_owned(), value))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Ids with `prefix` that are not in `keep`: retarget these to 0.
    pub(super) fn others(&self, prefix: &str, keep: &[&str]) -> Vec<String> {
        self.map
            .keys()
            .filter_map(|id| id.strip_prefix(prefix))
            .filter(|key| !keep.contains(key))
            .map(str::to_owned)
            .collect()
    }

    /// Advance bookkeeping to `now`. True while any fade still needs a repaint, including the
    /// frame in which it lands.
    pub(super) fn step(&mut self, now: f64) -> bool {
        let mut moving = false;
        for fade in self.map.values_mut() {
            if fade.settled {
                continue;
            }
            moving = true;
            if fade.done(now) {
                fade.settled = true;
            }
        }
        // Gone once settled at nothing.
        self.map
            .retain(|_, fade| !(fade.settled && fade.to == 0.0 && !moving));
        moving
    }

    /// Whether any fade is in flight.
    pub(super) fn active(&self) -> bool {
        self.map.values().any(|fade| !fade.settled)
    }

    pub(super) fn settle(&mut self) {
        for fade in self.map.values_mut() {
            fade.from = fade.to;
            fade.settled = true;
        }
    }
}
