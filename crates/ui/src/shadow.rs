//! CSS-like box shadows: a [`Shadow`] is a short stack of [`ShadowLayer`]s (offset, blur,
//! spread, colour, inset). The layout pass paints each layer as a stack of translucent rounded
//! rectangles, because the single-pass SDF renderer has no blur stage for point shapes; the
//! ring stack matches the reach of a gaussian edge over `blur` px.

use crate::geometry::{Color, Rect};

/// Deepest layer stack a [`Shadow`] holds (a CSS `box-shadow` list is short).
pub const MAX_SHADOW_LAYERS: usize = 4;
/// Fewest and most translucent rings approximating one blurred layer: one ring per blur px in
/// between, so no step is wide or tall enough to read as a band.
const BLUR_STEPS: usize = 6;
const MAX_BLUR_STEPS: usize = 32;

/// One layer of a CSS `box-shadow`: offset, blur, spread and colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShadowLayer {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    /// Draw inside the box instead of underneath it.
    pub inset: bool,
    pub color: Color,
}

impl ShadowLayer {
    /// An outer layer: `offset_x offset_y blur spread color`.
    #[must_use]
    pub const fn new(offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Color) -> Self {
        Self {
            offset_x,
            offset_y,
            blur,
            spread,
            inset: false,
            color,
        }
    }

    /// An inset layer, painted inside the box.
    #[must_use]
    pub const fn inset(offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Color) -> Self {
        Self {
            offset_x,
            offset_y,
            blur,
            spread,
            inset: true,
            color,
        }
    }
}

/// A stack of up to [`MAX_SHADOW_LAYERS`] box-shadow layers painted under (or inside, for inset
/// layers) an element's box. Token constructors mirror the reference elevation scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    layers: [ShadowLayer; MAX_SHADOW_LAYERS],
    len: u8,
}

impl Default for Shadow {
    fn default() -> Self {
        Self::NONE
    }
}

impl Shadow {
    /// No shadow.
    pub const NONE: Self = Self {
        layers: [ShadowLayer {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 0.0,
            inset: false,
            color: Color::TRANSPARENT,
        }; MAX_SHADOW_LAYERS],
        len: 0,
    };

    /// A shadow from `layers` (first is painted on top, as in CSS); extra layers past the
    /// maximum are ignored.
    #[must_use]
    pub fn new(layers: &[ShadowLayer]) -> Self {
        let mut shadow = Self::NONE;
        for layer in layers.iter().take(MAX_SHADOW_LAYERS) {
            shadow.layers[usize::from(shadow.len)] = *layer;
            shadow.len += 1;
        }
        shadow
    }

    /// A single-layer shadow.
    #[must_use]
    pub fn one(layer: ShadowLayer) -> Self {
        Self::new(&[layer])
    }

    /// The layers in paint order.
    #[must_use]
    pub fn layers(&self) -> &[ShadowLayer] {
        &self.layers[..usize::from(self.len)]
    }

    /// True when the shadow paints nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `shadow-xs`: `0 1px 2px 0 rgb(0 0 0 / 0.05)` — outline buttons and embedded cards.
    #[must_use]
    pub fn xs() -> Self {
        Self::one(ShadowLayer::new(
            0.0,
            1.0,
            2.0,
            0.0,
            Color::rgba(0, 0, 0, 13),
        ))
    }

    /// `shadow-sm`: `0 1px 3px 0 rgb(0 0 0 / 0.10), 0 1px 2px -1px rgb(0 0 0 / 0.10)`.
    #[must_use]
    pub fn sm() -> Self {
        Self::new(&[
            ShadowLayer::new(0.0, 1.0, 3.0, 0.0, Color::rgba(0, 0, 0, 26)),
            ShadowLayer::new(0.0, 1.0, 2.0, -1.0, Color::rgba(0, 0, 0, 26)),
        ])
    }

    /// `shadow-floating`: `0 10px 24px rgb(0 0 0 / 0.18)` — popovers and popups.
    #[must_use]
    pub fn floating() -> Self {
        Self::one(ShadowLayer::new(
            0.0,
            10.0,
            24.0,
            0.0,
            Color::rgba(0, 0, 0, 46),
        ))
    }

    /// The menu elevation: light `0 1px 2px 4% + 0 8px 24px 8%`, dark `0 12px 32px 45%`.
    #[must_use]
    pub fn menu(dark: bool) -> Self {
        if dark {
            Self::one(ShadowLayer::new(
                0.0,
                12.0,
                32.0,
                0.0,
                Color::rgba(0, 0, 0, 115),
            ))
        } else {
            Self::new(&[
                ShadowLayer::new(0.0, 1.0, 2.0, 0.0, Color::rgba(0, 0, 0, 10)),
                ShadowLayer::new(0.0, 8.0, 24.0, 0.0, Color::rgba(0, 0, 0, 20)),
            ])
        }
    }

    /// The dialog elevation: light `0 20px 60px 28%`, dark `0 24px 72px 55%`.
    #[must_use]
    pub fn dialog(dark: bool) -> Self {
        if dark {
            Self::one(ShadowLayer::new(
                0.0,
                24.0,
                72.0,
                0.0,
                Color::rgba(0, 0, 0, 140),
            ))
        } else {
            Self::one(ShadowLayer::new(
                0.0,
                20.0,
                60.0,
                0.0,
                Color::rgba(0, 0, 0, 71),
            ))
        }
    }

    /// The notification elevation (`--notice-shadow`, light or dark).
    #[must_use]
    pub fn notice(dark: bool) -> Self {
        if dark {
            Self::new(&[
                ShadowLayer::new(0.0, 18.0, 48.0, -8.0, Color::rgba(0, 0, 0, 179)),
                ShadowLayer::new(0.0, 4.0, 12.0, 0.0, Color::rgba(0, 0, 0, 89)),
                ShadowLayer::inset(0.0, 1.0, 0.0, 0.0, Color::rgba(255, 255, 255, 20)),
            ])
        } else {
            Self::new(&[
                ShadowLayer::new(0.0, 16.0, 40.0, -8.0, Color::rgba(0, 0, 0, 71)),
                ShadowLayer::new(0.0, 3.0, 8.0, 0.0, Color::rgba(0, 0, 0, 31)),
            ])
        }
    }
}

/// One painted shadow rectangle in absolute coordinates. Inset shapes carry the rounded outline
/// of the owning box so the paint pass can clip the strips to its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowRect {
    pub rect: Rect,
    pub radii: [f32; 4],
    pub color: Color,
    /// Rounded outline to clip inset strips to; `None` for outer layers.
    pub inset_clip: Option<([f32; 4], Rect)>,
}

/// Append the rectangles that paint `shadow` for a box `rect` with corner `radii`, last CSS
/// layer first so the first layer lands on top.
pub fn shadow_rects(rect: Rect, radii: [f32; 4], shadow: &Shadow, out: &mut Vec<ShadowRect>) {
    if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    for layer in shadow.layers().iter().rev() {
        if layer.inset {
            push_inset(rect, radii, *layer, out);
        } else {
            push_outer(rect, radii, *layer, out);
        }
    }
}

fn alpha_steps(color: Color, steps: usize) -> u8 {
    if steps <= 1 {
        return color.a;
    }
    let total = f32::from(color.a) / 255.0;
    let per_layer = 1.0 - (1.0 - total).powf(1.0 / steps as f32);
    (per_layer * 255.0).round().clamp(1.0, 255.0) as u8
}

fn widened(radii: [f32; 4], grow: f32) -> [f32; 4] {
    radii.map(|r| (r + grow).max(0.0))
}

fn push_outer(rect: Rect, radii: [f32; 4], layer: ShadowLayer, out: &mut Vec<ShadowRect>) {
    if layer.color.a == 0 {
        return;
    }
    let blur = layer.blur.max(0.0);
    let x = rect.x + layer.offset_x;
    let y = rect.y + layer.offset_y;
    if blur <= 0.0 {
        let grow = layer.spread;
        out.push(ShadowRect {
            rect: Rect::new(x - grow, y - grow, rect.w + 2.0 * grow, rect.h + 2.0 * grow),
            radii: widened(radii, grow),
            color: layer.color,
            inset_clip: None,
        });
        return;
    }
    let steps = (blur.ceil() as usize).clamp(BLUR_STEPS, MAX_BLUR_STEPS);
    let total = f32::from(layer.color.a) / 255.0;
    // Coverage already painted by the rings so far; carrying it over keeps the u8 rounding of
    // one ring from accumulating into the next.
    let mut painted = 0.0_f32;
    // As a CSS blur does, the soft edge straddles the outline: rings run from blur/2 outside it
    // to (all but 1px of) blur/2 inside it, so an offset shadow ends in no solid slab.
    let outer = blur * 0.5;
    let inner = -(outer - 1.0).max(0.0);
    let width = (outer - inner) / steps as f32;
    for index in 0..steps {
        let ring = inner + width * (steps - index) as f32;
        let grow = layer.spread + ring;
        // Smoothstep across the blur: half strength on the outline, none at its outer end.
        let coverage = if index + 1 == steps {
            1.0
        } else {
            let u = (0.5 - (ring - width * 0.5) / blur).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let target = total * coverage;
        let needed = ((target - painted) / (1.0 - painted).max(f32::EPSILON)).max(0.0);
        let alpha = (needed * 255.0).round().clamp(0.0, 255.0) as u8;
        painted += (1.0 - painted) * f32::from(alpha) / 255.0;
        // A faint shadow has fewer visible steps than rings: draw no invisible rect.
        if alpha == 0 {
            continue;
        }
        out.push(ShadowRect {
            rect: Rect::new(
                x - grow,
                y - grow,
                (rect.w + 2.0 * grow).max(0.0),
                (rect.h + 2.0 * grow).max(0.0),
            ),
            radii: widened(radii, grow),
            color: layer.color.alpha(alpha),
            inset_clip: None,
        });
    }
}

fn push_inset(rect: Rect, radii: [f32; 4], layer: ShadowLayer, out: &mut Vec<ShadowRect>) {
    if layer.color.a == 0 {
        return;
    }
    let blur = layer.blur.max(0.0);
    let steps = if blur <= 0.0 { 1 } else { BLUR_STEPS };
    let alpha = alpha_steps(layer.color, steps);
    let color = layer.color.alpha(alpha);
    let clip = Some((radii, rect));
    for step in 1..=steps {
        let ring = if blur <= 0.0 {
            0.0
        } else {
            blur * 0.5 * step as f32 / steps as f32
        };
        let inset = layer.spread + ring;
        let inner = Rect::new(
            rect.x + layer.offset_x + inset,
            rect.y + layer.offset_y + inset,
            rect.w - 2.0 * inset,
            rect.h - 2.0 * inset,
        );
        let ix0 = inner.x.max(rect.x);
        let iy0 = inner.y.max(rect.y);
        let ix1 = (inner.x + inner.w).min(rect.x + rect.w);
        let iy1 = (inner.y + inner.h).min(rect.y + rect.h);
        let mut strip = |x: f32, y: f32, w: f32, h: f32| {
            if w > 0.0 && h > 0.0 {
                out.push(ShadowRect {
                    rect: Rect::new(x, y, w, h),
                    radii: [0.0; 4],
                    color,
                    inset_clip: clip,
                });
            }
        };
        if ix0 >= ix1 || iy0 >= iy1 {
            strip(rect.x, rect.y, rect.w, rect.h);
            continue;
        }
        strip(rect.x, rect.y, rect.w, iy0 - rect.y);
        strip(rect.x, iy1, rect.w, rect.y + rect.h - iy1);
        strip(rect.x, iy0, ix0 - rect.x, iy1 - iy0);
        strip(ix1, iy0, rect.x + rect.w - ix1, iy1 - iy0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_() -> (Rect, [f32; 4]) {
        (Rect::new(10.0, 20.0, 100.0, 40.0), [8.0; 4])
    }

    #[test]
    fn xs_is_one_small_outer_layer() {
        let (rect, radii) = box_();
        let mut out = Vec::new();
        shadow_rects(rect, radii, &Shadow::xs(), &mut out);
        // Faint rings that round to nothing are dropped.
        assert!((1..=BLUR_STEPS).contains(&out.len()));
        assert!(out.iter().all(|r| r.inset_clip.is_none() && r.color.a > 0));
        let widest = out.iter().map(|r| r.rect.w).fold(0.0, f32::max);
        // The outermost ring is invisible, so the painted edge stays inside the 1px reach.
        assert!(widest > rect.w && widest < rect.w + 2.01);
        let narrowest = out.iter().map(|r| r.rect.w).fold(f32::MAX, f32::min);
        assert!(narrowest > rect.w);
    }

    #[test]
    fn spread_expands_and_offset_moves_outer_layer() {
        let (rect, radii) = box_();
        let layer = ShadowLayer::new(2.0, 4.0, 0.0, 3.0, Color::rgba(0, 0, 0, 40));
        let mut out = Vec::new();
        shadow_rects(rect, radii, &Shadow::one(layer), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].rect,
            Rect::new(rect.x + 2.0 - 3.0, rect.y + 4.0 - 3.0, 106.0, 46.0)
        );
        assert_eq!(out[0].radii, [11.0; 4]);
    }

    #[test]
    fn layers_paint_last_first() {
        let (rect, radii) = box_();
        let first = ShadowLayer::new(0.0, 1.0, 0.0, 0.0, Color::rgba(1, 2, 3, 10));
        let second = ShadowLayer::new(0.0, 2.0, 0.0, 0.0, Color::rgba(4, 5, 6, 20));
        let mut out = Vec::new();
        shadow_rects(rect, radii, &Shadow::new(&[first, second]), &mut out);
        assert_eq!(out[0].color, second.color);
        assert_eq!(out[1].color, first.color);
    }

    #[test]
    fn extra_layers_are_ignored() {
        let layer = ShadowLayer::new(0.0, 1.0, 0.0, 0.0, Color::rgba(0, 0, 0, 10));
        assert_eq!(Shadow::new(&[layer; 7]).layers().len(), MAX_SHADOW_LAYERS);
    }

    #[test]
    fn inset_layer_paints_the_top_strip() {
        let (rect, radii) = box_();
        let layer = ShadowLayer::inset(0.0, 1.0, 0.0, 0.0, Color::rgba(255, 255, 255, 20));
        let mut out = Vec::new();
        shadow_rects(rect, radii, &Shadow::one(layer), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect, Rect::new(10.0, 20.0, 100.0, 1.0));
        assert_eq!(out[0].inset_clip, Some((radii, rect)));
    }
}
