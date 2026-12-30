//! Skeleton bar highlight sweep: fills marked [`crate::El::sweep`] carry strips the runtime moves
//! across the bar once per [`crate::SKELETON_PERIOD`] (1.45 s) with CSS ease-in-out, from one bar
//! width left of the box to one bar width right of it (the reference palette skeleton bar's
//! `translateX(-100%) -> translateX(100%)` pseudo-element). The strips are clipped to the bar's
//! rounded outline. Reduced motion paints the plain fill.

use super::animate_enter::Xf;
use super::animate_spec::{Easing, SKELETON_PERIOD, SWEEP_LAYERS, loop_phase};
use crate::geometry::Rect;
use crate::runtime::Runtime;
use crate::scroll::RoundedClip;

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let r = (a.x + a.w).min(b.x + b.w);
    let btm = (a.y + a.h).min(b.y + b.h);
    Rect::new(x, y, (r - x).max(0.0), (btm - y).max(0.0))
}

impl<S: 'static> Runtime<S> {
    /// Place the sweep strips for the current clock. True when a strip changed.
    pub(super) fn apply_sweep(&mut self) -> bool {
        let reduce = self.reduce_motion;
        let phase = loop_phase(self.time, SKELETON_PERIOD, reduce);
        let eased = Easing::CssEaseInOut.apply(phase);
        // Strip edges are fractions of the bar width; keep them on the device pixel grid.
        let device = self.env.scale;
        let snap = |v: f32| (v * device).round() / device;
        let sweeps = self.scene.sweeps.clone();
        let mut changed = false;
        for (index, sweep) in sweeps.iter().enumerate() {
            let xf: Option<Xf> = self.sweep_xf(index);
            let bar = xf.map_or(sweep.rect, |xf| xf.rect(sweep.rect));
            let scale = xf.map_or(1.0, |xf| xf.scale());
            let alpha_mul = xf.map_or(1.0, |xf| xf.alpha());
            let radii = sweep.radii.unwrap_or([sweep.radius; 4]).map(|r| r * scale);
            let clip_base = sweep.clip.map(|c| xf.map_or(c, |xf| xf.rect(c)));
            let clip = clip_base.map_or(bar, |c| intersect(c, bar));
            let round = RoundedClip { rect: bar, radii };
            let band_w = bar.w.max(0.0);
            // translateX(-100%) .. translateX(100%) of a band as wide as the bar.
            let base_x = bar.x - band_w + eased * 2.0 * band_w;
            let n = SWEEP_LAYERS;
            for layer in 0..n {
                let frac = layer as f32 / n as f32;
                let left = snap(base_x + band_w * frac);
                let right = snap(base_x + band_w * (frac + 1.0 / n as f32));
                let centre = frac + 0.5 / n as f32;
                // Linear gradient: transparent 0%, highlight 50%, transparent 100%. The strip
                // centres never reach the very peak, so scale the triangle to reach full alpha.
                let peak = (1.0 - 1.0 / n as f32).max(f32::EPSILON);
                let weight = ((1.0 - (2.0 * centre - 1.0).abs()) / peak).clamp(0.0, 1.0);
                let alpha = if reduce {
                    0
                } else {
                    (f32::from(sweep.highlight.a) * weight * alpha_mul)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                let strip = Rect::new(left, bar.y, (right - left).max(0.0), bar.h);
                let fill = sweep.highlight.alpha(alpha);
                if let Some(p) = self.scene.rects.get_mut(sweep.first as usize + layer) {
                    changed |= p.rect != strip
                        || p.fill != fill
                        || p.clip != Some(clip)
                        || p.clip_round != Some(round);
                    p.rect = strip;
                    p.fill = fill;
                    p.clip = Some(clip);
                    p.clip_round = Some(round);
                }
            }
        }
        changed
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_sweep(&mut self) -> bool {
        if self.scene.sweeps.is_empty() || self.reduce_motion || !self.apply_sweep() {
            return false;
        }
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    /// A skeleton sweep is on screen and moving: the host needs every frame.
    pub(super) fn sweeping(&self) -> bool {
        !self.reduce_motion && !self.scene.sweeps.is_empty()
    }
}
