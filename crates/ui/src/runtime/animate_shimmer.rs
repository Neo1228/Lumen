//! Text shimmer: a highlight band sweeps across texts marked [`crate::El::shimmer`].
//!
//! The layout pushes three overlay copies of the text (rising mixes of the highlight colour);
//! each frame the runtime moves their clip so the brightest, narrowest band follows the centre of
//! the sweep: left to right, once per [`SHIMMER_PERIOD`], at constant speed, starting one
//! spread before the text and ending one spread after it. Reduced motion clips the overlays away.

use super::animate_spec::{SHIMMER_PERIOD, loop_phase};
use crate::geometry::Rect;
use crate::runtime::Runtime;
use crate::scene::SHIMMER_LAYERS;

/// Half-widths of the three bands, in spreads (widest first).
const BAND: [f32; SHIMMER_LAYERS] = [0.75, 0.5, 0.25];

/// The spread of the sweep for text of `size` px: three characters and 40 px.
fn spread(size: f32) -> f32 {
    size * 0.55 * 3.0 + 40.0
}

/// Clip of band `layer` when the sweep is `phase` (0..1) through, within `area` and `limit`.
pub(super) fn band_clip(
    area: Rect,
    limit: Option<Rect>,
    size: f32,
    phase: f32,
    layer: usize,
) -> Rect {
    let spread = spread(size);
    let centre = area.x - spread + phase * (area.w + 2.0 * spread);
    let half = spread * BAND[layer.min(SHIMMER_LAYERS - 1)];
    let left = (centre - half).max(area.x);
    let right = (centre + half).min(area.x + area.w);
    let mut clip = Rect::new(left, area.y, (right - left).max(0.0), area.h);
    if let Some(limit) = limit {
        let l = clip.x.max(limit.x);
        let t = clip.y.max(limit.y);
        let r = (clip.x + clip.w).min(limit.x + limit.w);
        let b = (clip.y + clip.h).min(limit.y + limit.h);
        clip = Rect::new(l, t, (r - l).max(0.0), (b - t).max(0.0));
    }
    if clip.w <= 0.0 || clip.h <= 0.0 {
        // Nothing of the band lies on the text: an empty clip the renderer skips.
        return Rect::new(area.x, area.y, 0.0, 0.0);
    }
    clip
}

impl<S: 'static> Runtime<S> {
    /// Move the bands to the clock. True when a clip changed.
    pub(super) fn apply_shimmer(&mut self) -> bool {
        let phase = loop_phase(self.time, SHIMMER_PERIOD, self.reduce_motion);
        let mut changed = false;
        let xfs: Vec<Option<super::animate_enter::Xf>> = (0..self.scene.shimmers.len())
            .map(|index| self.shimmer_xf(index))
            .collect();
        for (index, shimmer) in self.scene.shimmers.iter().enumerate() {
            let xf = xfs[index];
            let area = xf.map_or(shimmer.area, |xf| xf.rect(shimmer.area));
            let limit = shimmer.clip.map(|clip| xf.map_or(clip, |xf| xf.rect(clip)));
            let size = shimmer.size * xf.map_or(1.0, |xf| xf.scale());
            for layer in 0..SHIMMER_LAYERS {
                let clip = if self.reduce_motion {
                    Rect::new(area.x, area.y, 0.0, 0.0)
                } else {
                    band_clip(area, limit, size, phase, layer)
                };
                if let Some(text) = self.scene.texts.get_mut(shimmer.first as usize + layer) {
                    changed |= text.clip != Some(clip);
                    text.clip = Some(clip);
                }
            }
        }
        changed
    }

    /// Paint-only update between rebuilds. True when the scene changed.
    pub(super) fn sync_shimmer(&mut self) -> bool {
        if self.scene.shimmers.is_empty() || self.reduce_motion || !self.apply_shimmer() {
            return false;
        }
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        true
    }

    /// A shimmering text is on screen and moving: the host needs every frame.
    pub(super) fn shimmering(&self) -> bool {
        !self.reduce_motion && !self.scene.shimmers.is_empty()
    }
}
