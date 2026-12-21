//! Fill transitions: elements marked [`crate::El::fade_fill`] ease from the fill they showed to
//! the fill the view now asks for (hover, selected and pressed states painted by the view).
//!
//! Matching is by element key. The first appearance of a key paints at once, as do reduced
//! motion and zero-length frames. A change mid-flight continues from the colour on screen.

use super::animate_spec::{Transition, transitions};
use crate::geometry::Color;
use crate::runtime::Runtime;
use std::collections::HashMap;

const FILL_FADE: Transition = transitions::HOVER_OUT;

#[derive(Clone, Copy, Debug)]
struct FillFade {
    from: Color,
    to: Color,
    start: f64,
    settled: bool,
    seen: bool,
}

#[derive(Debug, Default)]
pub(super) struct FillFades {
    map: HashMap<String, FillFade>,
}

fn lerp(from: Color, to: Color, t: f32) -> Color {
    // A transparent end borrows the other end's hue so the ramp stays a pure opacity change.
    let (from_rgb, to_rgb) = match (from.a, to.a) {
        (0, 0) => (from, to),
        (0, _) => (to, to),
        (_, 0) => (from, from),
        _ => (from, to),
    };
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color::rgba(
        ch(from_rgb.r, to_rgb.r),
        ch(from_rgb.g, to_rgb.g),
        ch(from_rgb.b, to_rgb.b),
        ch(from.a, to.a),
    )
}

impl FillFade {
    fn shown(&self, now: f64) -> Color {
        if self.settled {
            return self.to;
        }
        let elapsed = (now - self.start).max(0.0) as f32;
        lerp(self.from, self.to, FILL_FADE.progress(elapsed, false))
    }
}

impl FillFades {
    pub(super) fn active(&self) -> bool {
        self.map.values().any(|fade| !fade.settled)
    }

    /// Bookkeeping per frame; true while a repaint is needed (including the landing frame).
    pub(super) fn step(&mut self, now: f64) -> bool {
        let mut moving = false;
        for fade in self.map.values_mut().filter(|fade| !fade.settled) {
            moving = true;
            if now - fade.start >= f64::from(FILL_FADE.duration) {
                fade.settled = true;
            }
        }
        moving
    }

    pub(super) fn settle(&mut self) {
        for fade in self.map.values_mut() {
            fade.from = fade.to;
            fade.settled = true;
        }
    }

    fn begin_pass(&mut self) {
        for fade in self.map.values_mut() {
            fade.seen = false;
        }
    }

    fn end_pass(&mut self) {
        self.map.retain(|_, fade| fade.seen);
    }

    /// The colour to paint for `id` whose view fill is `target`.
    fn paint(&mut self, id: &str, target: Color, now: f64, instant: bool) -> Color {
        match self.map.get_mut(id) {
            None => {
                self.map.insert(
                    id.to_owned(),
                    FillFade {
                        from: target,
                        to: target,
                        start: now,
                        settled: true,
                        seen: true,
                    },
                );
                target
            }
            Some(fade) => {
                fade.seen = true;
                if fade.to != target {
                    let shown = fade.shown(now);
                    fade.from = if instant { target } else { shown };
                    fade.to = target;
                    fade.start = now;
                    fade.settled = instant;
                } else if instant {
                    fade.settled = true;
                }
                fade.shown(now)
            }
        }
    }
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: replace each fading fill by its in-between colour.
    pub(super) fn settle_fill_fades(&mut self) {
        let now = self.time;
        let instant = self.instant_frame || self.reduce_motion;
        self.fill_fades.begin_pass();
        let mut dupes: HashMap<&str, u32> = HashMap::new();
        for (index, key) in &self.scene.fadables {
            let Some(rect) = self.scene.rects.get_mut(*index as usize) else {
                continue;
            };
            let seen = dupes.entry(key).or_insert(0);
            let id = if *seen == 0 {
                key.to_string()
            } else {
                format!("{key}#{seen}")
            };
            *seen += 1;
            rect.fill = self.fill_fades.paint(&id, rect.fill, now, instant);
        }
        self.fill_fades.end_pass();
    }
}
