//! Keyframed highlight flashes of elements marked [`crate::El::flash`]: editor reveal, pane focus
//! rim, workspace reveal glow, settings target, note attention and composer glow. Each frame the
//! runtime restores the element's as-built primitives and applies the interpolated stop (opacity,
//! scale about the element's centre and a horizontal shift) to everything painted inside the
//! marked element, so a ring with several layers fades as one.

use super::animate_spec::FlashStop;
use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;
use crate::scene::{FlashRange, IconPrimitive, ImagePrimitive, RectPrimitive, TextPrimitive};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
struct FlashState {
    start: f64,
}

#[derive(Clone, Debug, Default)]
struct Originals {
    rects: Vec<(usize, RectPrimitive)>,
    texts: Vec<(usize, TextPrimitive)>,
    icons: Vec<(usize, IconPrimitive)>,
    images: Vec<(usize, ImagePrimitive)>,
}

#[derive(Debug, Default)]
pub(super) struct Flashes {
    map: HashMap<String, FlashState>,
    originals: Originals,
    /// Some flash is still running: each frame applies its stop again.
    active: bool,
    /// A running flash changes its look on every frame.
    moving: bool,
    /// The earliest time a flash holding one look changes it.
    change_at: Option<f64>,
}

fn scale_rect(r: Rect, centre: (f32, f32), scale: f32, dx: f32, dy: f32) -> Rect {
    Rect::new(
        centre.0 + (r.x - centre.0) * scale + dx,
        centre.1 + (r.y - centre.1) * scale + dy,
        r.w * scale,
        r.h * scale,
    )
}

fn move_rect(r: Rect, centre: (f32, f32), scale: f32, dx: f32, dy: f32) -> Rect {
    let (cx, cy) = (
        centre.0 + (r.x + r.w * 0.5 - centre.0) * scale + dx,
        centre.1 + (r.y + r.h * 0.5 - centre.1) * scale + dy,
    );
    Rect::new(cx - r.w * 0.5, cy - r.h * 0.5, r.w, r.h)
}

fn fade(c: Color, alpha: f32) -> Color {
    c.alpha((f32::from(c.a) * alpha).round().clamp(0.0, 255.0) as u8)
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: learn new flash keys, keep the primitives as built, apply.
    pub(super) fn settle_flashes(&mut self) {
        let now = self.time;
        let keys: Vec<String> = self
            .scene
            .flashes
            .iter()
            .map(|range| range.key.to_string())
            .collect();
        self.flashes.map.retain(|key, _| keys.contains(key));
        for key in &keys {
            self.flashes
                .map
                .entry(key.clone())
                .or_insert(FlashState { start: now });
        }
        self.flashes.originals = Originals::default();
        for range in &self.scene.flashes {
            let orig = &mut self.flashes.originals;
            for i in range.rects.start as usize..range.rects.end as usize {
                if let Some(p) = self.scene.rects.get(i) {
                    orig.rects.push((i, p.clone()));
                }
            }
            for i in range.texts.start as usize..range.texts.end as usize {
                if let Some(p) = self.scene.texts.get(i) {
                    orig.texts.push((i, p.clone()));
                }
            }
            for i in range.icons.start as usize..range.icons.end as usize {
                if let Some(p) = self.scene.icons.get(i) {
                    orig.icons.push((i, p.clone()));
                }
            }
            for i in range.images.start as usize..range.images.end as usize {
                if let Some(p) = self.scene.images.get(i) {
                    orig.images.push((i, p.clone()));
                }
            }
        }
        self.apply_flashes();
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_flashes(&mut self) -> bool {
        if !self.flashes.active {
            return false;
        }
        self.apply_flashes();
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    /// Restore the as-built primitives, then apply the flash stop of every range. Returns whether
    /// any flash still has frames to play.
    fn apply_flashes(&mut self) -> bool {
        if self.scene.flashes.is_empty() {
            self.flashes.active = false;
            self.flashes.moving = false;
            self.flashes.change_at = None;
            return false;
        }
        let orig = self.flashes.originals.clone();
        for (i, p) in &orig.rects {
            if let Some(slot) = self.scene.rects.get_mut(*i) {
                slot.clone_from(p);
            }
        }
        for (i, p) in &orig.texts {
            if let Some(slot) = self.scene.texts.get_mut(*i) {
                slot.clone_from(p);
            }
        }
        for (i, p) in &orig.icons {
            if let Some(slot) = self.scene.icons.get_mut(*i) {
                slot.clone_from(p);
            }
        }
        for (i, p) in &orig.images {
            if let Some(slot) = self.scene.images.get_mut(*i) {
                slot.clone_from(p);
            }
        }
        let now = self.time;
        let reduce = self.reduce_motion;
        let ranges: Vec<FlashRange> = self.scene.flashes.clone();
        let mut active = false;
        let mut moving = false;
        let mut change_at: Option<f64> = None;
        for range in &ranges {
            let Some(state) = self.flashes.map.get(range.key.as_ref()) else {
                continue;
            };
            let held = reduce && !range.flash.reduced_animates;
            let elapsed = (now - state.start).max(0.0) as f32;
            let duration = range.flash.duration.max(f32::EPSILON);
            let cycles = elapsed / duration;
            let (stop, running) = if held {
                let stop = range
                    .flash
                    .reduced_stop()
                    .unwrap_or_else(|| range.flash.value(0.0));
                (stop, false)
            } else if range.flash.repeat {
                (range.flash.value(cycles.fract()), true)
            } else if cycles >= 1.0 {
                (range.flash.value(1.0), false)
            } else {
                (range.flash.value(cycles), true)
            };
            if running {
                active = true;
                let progress = if range.flash.repeat {
                    cycles.fract()
                } else {
                    cycles
                };
                match range.flash.steady_until(progress) {
                    Some(until) => {
                        let at = now + f64::from((until - progress) * duration);
                        change_at = Some(change_at.map_or(at, |first| first.min(at)));
                    }
                    None => moving = true,
                }
            }
            apply_stop(&mut self.scene, range, stop);
        }
        self.flashes.active = active;
        self.flashes.moving = moving;
        self.flashes.change_at = change_at;
        active
    }

    /// A flash changes its look on every frame.
    pub(super) fn flashing(&self) -> bool {
        self.flashes.moving
    }

    /// Seconds until a flash holding one look changes it.
    pub(super) fn next_flash_in(&self) -> Option<f64> {
        self.flashes.change_at.map(|at| (at - self.time).max(0.001))
    }
}

fn apply_stop(scene: &mut crate::scene::Scene, range: &FlashRange, stop: FlashStop) {
    let centre = (
        range.rect.x + range.rect.w * 0.5,
        range.rect.y + range.rect.h * 0.5,
    );
    let dx = stop.dx + stop.dx_fraction * range.rect.w;
    let dy = stop.dy + stop.dy_fraction * range.rect.h;
    let (scale, alpha, tint) = (stop.scale, stop.alpha, stop.color);
    let tinted = |c: Color| match tint {
        Some(tint) => fade(tint, alpha),
        None => fade(c, alpha),
    };
    for i in range.rects.start as usize..range.rects.end as usize {
        if let Some(p) = scene.rects.get_mut(i) {
            p.rect = scale_rect(p.rect, centre, scale, dx, dy);
            p.radius *= scale;
            if let Some(radii) = &mut p.radii {
                for r in radii {
                    *r *= scale;
                }
            }
            p.border_width *= scale;
            if let Some(clip) = &mut p.clip {
                *clip = scale_rect(*clip, centre, scale, dx, dy);
            }
            if let Some(round) = &mut p.clip_round {
                round.rect = scale_rect(round.rect, centre, scale, dx, dy);
                for r in &mut round.radii {
                    *r *= scale;
                }
            }
            p.fill = fade(p.fill, alpha);
            if let Some(tint) = tint {
                p.fill = fade(tint, alpha);
            }
            p.border_color = tinted(p.border_color);
        }
    }
    for i in range.texts.start as usize..range.texts.end as usize {
        if let Some(p) = scene.texts.get_mut(i) {
            p.rect = move_rect(p.rect, centre, scale, dx, dy);
            if let Some(clip) = &mut p.clip {
                *clip = scale_rect(*clip, centre, scale, dx, dy);
            }
            p.color = tinted(p.color);
        }
    }
    for i in range.icons.start as usize..range.icons.end as usize {
        if let Some(p) = scene.icons.get_mut(i) {
            p.rect = move_rect(p.rect, centre, scale, dx, dy);
            if let Some(clip) = &mut p.clip {
                *clip = scale_rect(*clip, centre, scale, dx, dy);
            }
            p.color = tinted(p.color);
        }
    }
    for i in range.images.start as usize..range.images.end as usize {
        if let Some(p) = scene.images.get_mut(i) {
            p.rect = scale_rect(p.rect, centre, scale, dx, dy);
            if let Some(clip) = &mut p.clip {
                *clip = scale_rect(*clip, centre, scale, dx, dy);
            }
        }
    }
}
