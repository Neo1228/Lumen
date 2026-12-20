//! Enter and exit motion of elements marked [`crate::El::enter`]: popovers, dialogs, toasts and
//! sheets fade, scale and slide in, and fade out again when the view removes them.
//!
//! The view and the layout run once, as for any state change; the runtime then patches the
//! retained scene each frame from the as-built primitives, so a transition costs no rebuild. An
//! element is tracked by [`Enter::id`]: an id seen for the first time starts its enter, an id that
//! is gone plays its exit on a copy of what was last painted (a "ghost", appended above the scene
//! and never a hit target). The first scene, a zero-length settle frame and reduced motion show
//! elements settled at once.

use super::animate_spec::Enter;
use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;
use crate::scene::{EnterRange, IconPrimitive, ImagePrimitive, RectPrimitive, TextPrimitive};
use crate::scroll::RoundedClip;
use std::collections::HashMap;

/// A live id's enter started at `start` (seconds on the runtime clock; negative infinity: settled).
#[derive(Clone, Copy, Debug)]
struct Live {
    start: f64,
}

/// One element's primitives as built.
#[derive(Clone, Debug, Default)]
struct Painted {
    enter: Option<Enter>,
    rect: Rect,
    rects: Vec<RectPrimitive>,
    texts: Vec<TextPrimitive>,
    icons: Vec<IconPrimitive>,
    images: Vec<ImagePrimitive>,
}

/// An element that went away and is fading out.
#[derive(Debug)]
struct Ghost {
    start: f64,
    parts: Vec<Painted>,
}

/// Index and as-built value of the patched primitives of the retained scene.
#[derive(Debug, Default)]
struct Originals {
    rects: Vec<(usize, RectPrimitive)>,
    texts: Vec<(usize, TextPrimitive)>,
    icons: Vec<(usize, IconPrimitive)>,
    images: Vec<(usize, ImagePrimitive)>,
}

#[derive(Debug, Default)]
pub(super) struct Enters {
    /// Ids in the retained scene.
    live: HashMap<u64, Live>,
    /// As-built primitives of the ids that have an exit, to fade out when they go.
    snapshots: HashMap<u64, Vec<Painted>>,
    ghosts: Vec<Ghost>,
    originals: Originals,
    /// Lengths of the scene arrays without ghosts: rects, texts, icons, images.
    base: [usize; 4],
    /// The scene currently differs from its as-built state.
    patched: bool,
    /// Something is still moving.
    active: bool,
    /// A scene was built before: later new ids animate.
    primed: bool,
    /// Transform applied to each skeleton sweep's bar this frame (indexed by `Scene::sweeps`).
    sweep_xf: Vec<Option<Xf>>,
    /// Transform applied to each shimmer's area this frame (indexed by `Scene::shimmers`).
    shimmer_xf: Vec<Option<Xf>>,
}

/// Transform of one frame: opacity, scale and slide about an origin.
#[derive(Clone, Copy, Debug)]
pub(super) struct Xf {
    alpha: f32,
    scale: f32,
    slide: (f32, f32),
    origin: (f32, f32),
    /// Right edge of the horizontal reveal clip (`None`: no clip reveal).
    reveal_right: Option<f32>,
    /// Bottom edge of the vertical reveal clip (`None`: no clip reveal).
    reveal_bottom: Option<f32>,
}

impl Xf {
    /// `settled` 0..1: 1 is the element as built.
    fn of(enter: &Enter, rect: Rect, settled: f32) -> Self {
        Self::build(enter, rect, settled, settled, false)
    }

    /// Exit transform: `alpha_settled` and `motion_settled` run separately so a fade can finish
    /// before the clip/slide geometry collapses (`native-chat-quiet-turn-leave`).
    fn of_exit(enter: &Enter, rect: Rect, alpha_settled: f32, motion_settled: f32) -> Self {
        Self::build(enter, rect, alpha_settled, motion_settled, true)
    }

    fn build(
        enter: &Enter,
        rect: Rect,
        alpha_settled: f32,
        motion_settled: f32,
        exit: bool,
    ) -> Self {
        let alpha_settled = alpha_settled.clamp(0.0, 1.0);
        let motion_settled = motion_settled.clamp(0.0, 1.0);
        let alpha_from = if exit && enter.exit_fade.is_some() {
            0.0
        } else {
            enter.alpha
        };
        let scale_from = if exit {
            enter.exit_scale.unwrap_or(enter.scale)
        } else {
            enter.scale
        };
        let slide_base = if exit {
            enter.exit_slide.unwrap_or(enter.slide)
        } else {
            enter.slide
        };
        let mix = |from: f32, to: f32, s: f32| from + (to - from) * s;
        Self {
            alpha: mix(alpha_from, 1.0, alpha_settled).clamp(0.0, 1.0),
            scale: mix(scale_from, 1.0, motion_settled).max(0.0),
            slide: (
                slide_base.0 * (1.0 - motion_settled)
                    + enter.slide_fraction.0 * rect.w * (1.0 - motion_settled),
                slide_base.1 * (1.0 - motion_settled)
                    + enter.slide_fraction.1 * rect.h * (1.0 - motion_settled),
            ),
            origin: (
                rect.x + rect.w * enter.origin.0,
                rect.y + rect.h * enter.origin.1,
            ),
            reveal_right: enter.clip_x.then_some(rect.x + rect.w * motion_settled),
            reveal_bottom: enter.clip_y.then_some(rect.y + rect.h * motion_settled),
        }
    }

    /// Intersect a primitive's existing scissor with the horizontal and vertical reveal clips.
    fn reveal(&self, clip: &mut Option<Rect>, rect: Rect, round: bool) {
        if let Some(right) = self.reveal_right {
            let reveal = Rect::new(rect.x, rect.y, (right - rect.x).max(0.0), rect.h);
            *clip = Some(match *clip {
                Some(existing) => intersect(existing, reveal),
                None => reveal,
            });
        }
        if let Some(bottom) = self.reveal_bottom {
            let reveal = Rect::new(rect.x, rect.y, rect.w, (bottom - rect.y).max(0.0));
            *clip = Some(match *clip {
                Some(existing) => intersect(existing, reveal),
                None => reveal,
            });
        }
        let _ = round;
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin.0 + (x - self.origin.0) * self.scale + self.slide.0,
            self.origin.1 + (y - self.origin.1) * self.scale + self.slide.1,
        )
    }

    pub(super) fn alpha(&self) -> f32 {
        self.alpha
    }

    pub(super) fn scale(&self) -> f32 {
        self.scale
    }

    /// The rect scaled about the origin (size follows the scale).
    pub(super) fn rect(&self, r: Rect) -> Rect {
        let (x, y) = self.point(r.x, r.y);
        Rect::new(x, y, r.w * self.scale, r.h * self.scale)
    }

    /// The rect moved with the scale but keeping its size: text and icons do not resize.
    fn moved(&self, r: Rect) -> Rect {
        let (cx, cy) = self.point(r.x + r.w * 0.5, r.y + r.h * 0.5);
        Rect::new(cx - r.w * 0.5, cy - r.h * 0.5, r.w, r.h)
    }

    fn color(&self, c: Color) -> Color {
        c.alpha((f32::from(c.a) * self.alpha).round() as u8)
    }

    fn clip(&self, clip: &mut Option<Rect>, round: &mut Option<RoundedClip>) {
        if let Some(rect) = clip {
            *rect = self.rect(*rect);
        }
        if let Some(round) = round {
            round.rect = self.rect(round.rect);
            for radius in &mut round.radii {
                *radius *= self.scale;
            }
        }
    }

    fn apply_rect(&self, p: &mut RectPrimitive) {
        let base = p.rect;
        p.rect = self.rect(p.rect);
        p.radius *= self.scale;
        if let Some(radii) = &mut p.radii {
            for radius in radii {
                *radius *= self.scale;
            }
        }
        p.border_width *= self.scale;
        p.fill = self.color(p.fill);
        p.border_color = self.color(p.border_color);
        self.clip(&mut p.clip, &mut p.clip_round);
        self.reveal(&mut p.clip, base, false);
    }

    fn apply_text(&self, p: &mut TextPrimitive) {
        let base = p.rect;
        p.rect = self.moved(p.rect);
        p.color = self.color(p.color);
        self.clip(&mut p.clip, &mut p.clip_round);
        self.reveal(&mut p.clip, base, false);
    }

    fn apply_icon(&self, p: &mut IconPrimitive) {
        let base = p.rect;
        p.rect = self.moved(p.rect);
        p.color = self.color(p.color);
        self.clip(&mut p.clip, &mut p.clip_round);
        self.reveal(&mut p.clip, base, false);
    }

    fn apply_image(&self, p: &mut ImagePrimitive) {
        let base = p.rect;
        p.rect = self.rect(p.rect);
        self.clip(&mut p.clip, &mut p.clip_round);
        self.reveal(&mut p.clip, base, false);
    }

    fn apply(&self, part: &mut Painted) {
        part.rects.iter_mut().for_each(|p| self.apply_rect(p));
        part.texts.iter_mut().for_each(|p| self.apply_text(p));
        part.icons.iter_mut().for_each(|p| self.apply_icon(p));
        part.images.iter_mut().for_each(|p| self.apply_image(p));
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let r = (a.x + a.w).min(b.x + b.w);
    let btm = (a.y + a.h).min(b.y + b.h);
    Rect::new(x, y, (r - x).max(0.0), (btm - y).max(0.0))
}

fn slice<T: Clone>(items: &[T], range: &std::ops::Range<u32>) -> Vec<T> {
    items
        .get(range.start as usize..range.end as usize)
        .map(<[T]>::to_vec)
        .unwrap_or_default()
}

fn painted(scene: &crate::scene::Scene, range: &EnterRange) -> Painted {
    Painted {
        enter: Some(range.enter),
        rect: range.rect,
        rects: slice(&scene.rects, &range.rects),
        texts: slice(&scene.texts, &range.texts),
        icons: slice(&scene.icons, &range.icons),
        images: slice(&scene.images, &range.images),
    }
}

impl<S: 'static> Runtime<S> {
    /// A fresh scene was built: start the enters of new ids, turn removed ids into ghosts, keep
    /// the as-built primitives, then apply the clock.
    pub(super) fn settle_enters(&mut self) {
        let now = self.time;
        let instant = self.reduce_motion || self.instant_frame || !self.enters.primed;
        self.enters.primed = true;
        let ids: Vec<u64> = self.scene.enters.iter().map(|r| r.enter.id).collect();
        // Ids that left: fade out what was last painted (when they have an exit).
        let gone: Vec<u64> = self
            .enters
            .live
            .keys()
            .copied()
            .filter(|id| !ids.contains(id))
            .collect();
        for id in gone {
            self.enters.live.remove(&id);
            if let Some(parts) = self.enters.snapshots.remove(&id)
                && !instant
            {
                self.enters.ghosts.push(Ghost { start: now, parts });
            }
        }
        self.enters.snapshots.clear();
        for range in &self.scene.enters {
            let id = range.enter.id;
            self.enters.live.entry(id).or_insert(Live {
                start: if instant { f64::NEG_INFINITY } else { now },
            });
            // An id that is back cancels its ghost; it enters again from the start.
            self.enters.ghosts.retain(|ghost| {
                !ghost
                    .parts
                    .iter()
                    .any(|part| part.enter.is_some_and(|e| e.id == id))
            });
            if range.enter.exit.is_some() {
                let part = painted(&self.scene, range);
                self.enters.snapshots.entry(id).or_default().push(part);
            }
        }
        self.enters.originals = Originals::default();
        for range in &self.scene.enters {
            let orig = &mut self.enters.originals;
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
        self.enters.base = [
            self.scene.rects.len(),
            self.scene.texts.len(),
            self.scene.icons.len(),
            self.scene.images.len(),
        ];
        self.enters.patched = false;
        self.apply_enters();
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_enters(&mut self) -> bool {
        if !self.enters.active && !self.enters.patched {
            return false;
        }
        let changed = self.apply_enters();
        if changed {
            self.render_hash.set(None);
            self.scene_dirty = true;
            self.scene_revision = self.scene_revision.wrapping_add(1);
        }
        changed
    }

    /// Restore the as-built primitives, then patch what is still moving. True when the scene now
    /// differs from before.
    fn apply_enters(&mut self) -> bool {
        let was_patched = self.enters.patched;
        let [rects, texts, icons, images] = self.enters.base;
        self.scene.rects.truncate(rects);
        self.scene.texts.truncate(texts);
        self.scene.icons.truncate(icons);
        self.scene.images.truncate(images);
        if was_patched {
            let orig = &self.enters.originals;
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
        }
        let now = self.time;
        let reduce = self.reduce_motion;
        let mut moving = false;
        let sweep_firsts: Vec<u32> = self.scene.sweeps.iter().map(|s| s.first).collect();
        let shimmer_firsts: Vec<u32> = self.scene.shimmers.iter().map(|s| s.first).collect();
        let mut sweep_xf: Vec<Option<Xf>> = vec![None; sweep_firsts.len()];
        let mut shimmer_xf: Vec<Option<Xf>> = vec![None; shimmer_firsts.len()];
        let ranges = std::mem::take(&mut self.scene.enters);
        for range in &ranges {
            let Some(live) = self.enters.live.get(&range.enter.id).copied() else {
                continue;
            };
            let elapsed = (now - live.start).max(0.0) as f32;
            let settled = range.enter.enter_progress(elapsed, reduce);
            if settled >= 1.0 {
                continue;
            }
            moving = true;
            let xf = Xf::of(&range.enter, range.rect, settled);
            for (slot, first) in sweep_xf.iter_mut().zip(&sweep_firsts) {
                if range.rects.contains(first) {
                    *slot = Some(xf);
                }
            }
            for (slot, first) in shimmer_xf.iter_mut().zip(&shimmer_firsts) {
                if range.texts.contains(first) {
                    *slot = Some(xf);
                }
            }
            for i in range.rects.start as usize..range.rects.end as usize {
                if let Some(p) = self.scene.rects.get_mut(i) {
                    xf.apply_rect(p);
                }
            }
            for i in range.texts.start as usize..range.texts.end as usize {
                if let Some(p) = self.scene.texts.get_mut(i) {
                    xf.apply_text(p);
                }
            }
            for i in range.icons.start as usize..range.icons.end as usize {
                if let Some(p) = self.scene.icons.get_mut(i) {
                    xf.apply_icon(p);
                }
            }
            for i in range.images.start as usize..range.images.end as usize {
                if let Some(p) = self.scene.images.get_mut(i) {
                    xf.apply_image(p);
                }
            }
        }
        self.scene.enters = ranges;
        self.enters.sweep_xf = sweep_xf;
        self.enters.shimmer_xf = shimmer_xf;
        // Ghosts: what was removed, fading out above everything else.
        self.enters.ghosts.retain(|ghost| {
            let elapsed = (now - ghost.start).max(0.0) as f32;
            ghost.parts.iter().any(|part| {
                part.enter
                    .is_some_and(|enter| enter.exit_progress(elapsed, reduce) > 0.0)
            })
        });
        for ghost in &self.enters.ghosts {
            let elapsed = (now - ghost.start).max(0.0) as f32;
            for part in &ghost.parts {
                let Some(enter) = part.enter else { continue };
                let alpha = enter.exit_fade_progress(elapsed, reduce);
                let motion = enter.exit_geometry_progress(elapsed, reduce);
                if alpha <= 0.0 && motion <= 0.0 {
                    continue;
                }
                moving = true;
                let mut copy = part.clone();
                Xf::of_exit(&enter, part.rect, alpha, motion).apply(&mut copy);
                self.scene.rects.append(&mut copy.rects);
                self.scene.texts.append(&mut copy.texts);
                self.scene.icons.append(&mut copy.icons);
                self.scene.images.append(&mut copy.images);
            }
        }
        self.enters.active = moving;
        self.enters.patched = moving;
        moving || was_patched
    }

    /// Whether any enter or exit is still moving: the host needs every frame.
    pub(super) fn entering(&self) -> bool {
        self.enters.active
    }

    /// Transform of the skeleton sweep at `index` this frame, when its element is entering.
    pub(super) fn sweep_xf(&self, index: usize) -> Option<Xf> {
        self.enters.sweep_xf.get(index).copied().flatten()
    }

    /// Transform of the shimmer at `index` this frame, when its element is entering.
    pub(super) fn shimmer_xf(&self, index: usize) -> Option<Xf> {
        self.enters.shimmer_xf.get(index).copied().flatten()
    }
}
