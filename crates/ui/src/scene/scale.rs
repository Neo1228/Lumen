//! Scaling a scene to device pixels.

use super::*;

impl Scene {
    /// The whole scene (hits and tree text included) projected by `factor`.
    #[must_use]
    pub fn scaled(&self, factor: f32) -> Self {
        let mut out = Self::default();
        self.scaled_into(factor, &mut out);
        out
    }

    /// Project only render primitives into `out` for a given scale factor.
    ///
    /// Reuses `out`'s allocations (including text strings) so a live window
    /// can rescale on hover/animation without reallocating the whole scene.
    /// Hit targets and the debug tree are omitted; use [`Scene::scaled_into`]
    /// when they are needed.
    pub fn scaled_for_render_into(&self, factor: f32, out: &mut Self) {
        self.scaled_into_inner(factor, out, false);
    }

    /// Project render primitives for `factor` into a fresh scene.
    #[must_use]
    pub fn scaled_for_render(&self, factor: f32) -> Self {
        let mut out = Self::default();
        self.scaled_for_render_into(factor, &mut out);
        out
    }

    /// Project the full scene (including hits and tree text) into `out`,
    /// reusing existing allocations where possible.
    pub fn scaled_into(&self, factor: f32, out: &mut Self) {
        self.scaled_into_inner(factor, out, true);
    }

    pub(super) fn scaled_into_inner(&self, factor: f32, out: &mut Self, include_hits: bool) {
        let factor = if factor.is_finite() && factor > 0.0 {
            factor
        } else {
            1.0
        };
        self.scale_rects(factor, out);
        self.scale_texts(factor, out);
        self.scale_icons(factor, out);
        self.scale_images(factor, out);
        if include_hits {
            self.scale_targets(factor, out);
            out.tree.clear();
            out.tree.push_str(&self.tree);
        } else {
            out.hits.clear();
            out.scrolls.clear();
            out.inputs.clear();
            out.tree.clear();
        }
        out.has_access_tree = self.has_access_tree;
    }

    pub(super) fn scale_rects(&self, factor: f32, out: &mut Self) {
        out.rects.clear();
        out.rects.reserve(self.rects.len());
        let snap = !is_whole(factor);
        for item in &self.rects {
            out.rects.push(RectPrimitive {
                rect: if snap {
                    snap_rect(item.rect, factor)
                } else {
                    scale_rect(item.rect, factor)
                },
                radius: item.radius * factor,
                radii: item.radii.map(|r| r.map(|v| v * factor)),
                fill: item.fill,
                border_width: if snap {
                    snap_border(item.border_width, factor)
                } else {
                    item.border_width * factor
                },
                border_color: item.border_color,
                backdrop: item.backdrop,
                glass: item.glass,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
            });
        }
    }

    pub(super) fn scale_texts(&self, factor: f32, out: &mut Self) {
        let text_count = self.texts.len();
        if out.texts.len() > text_count {
            out.texts.truncate(text_count);
        }
        for (index, item) in self.texts.iter().enumerate() {
            let rect = scale_rect(item.rect, factor);
            let clip = item.clip.map(|c| scale_rect(c, factor));
            let clip_round = item.clip_round.map(|c| c.scaled(factor));
            let size = item.size * factor;
            if let Some(target) = out.texts.get_mut(index) {
                if target.content != item.content {
                    target.content.clear();
                    target.content.push_str(&item.content);
                }
                target.rect = rect;
                target.size = size;
                target.color = item.color;
                target.mono = item.mono;
                target.no_ligatures = item.no_ligatures;
                target.family = item.family.clone();
                target.weight = item.weight;
                target.italic = item.italic;
                target.wrap = item.wrap;
                target.max_lines = item.max_lines;
                target.ellipsis = item.ellipsis;
                target.ink_slack = item.ink_slack * factor;
                target.clip = clip;
                target.clip_round = clip_round;
                target.layer = item.layer;
            } else {
                out.texts.push(TextPrimitive {
                    rect,
                    content: item.content.clone(),
                    size,
                    color: item.color,
                    mono: item.mono,
                    no_ligatures: item.no_ligatures,
                    family: item.family.clone(),
                    weight: item.weight,
                    italic: item.italic,
                    wrap: item.wrap,
                    max_lines: item.max_lines,
                    ellipsis: item.ellipsis,
                    ink_slack: item.ink_slack * factor,
                    clip,
                    clip_round,
                    layer: item.layer,
                });
            }
        }
    }

    pub(super) fn scale_icons(&self, factor: f32, out: &mut Self) {
        out.icons.clear();
        out.icons.reserve(self.icons.len());
        for item in &self.icons {
            out.icons.push(IconPrimitive {
                rect: scale_rect(item.rect, factor),
                source: item.source,
                color: item.color,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
                rotation: item.rotation,
            });
        }
    }

    pub(super) fn scale_images(&self, factor: f32, out: &mut Self) {
        out.images.clear();
        for item in &self.images {
            out.images.push(ImagePrimitive {
                rect: scale_rect(item.rect, factor),
                image: Arc::clone(&item.image),
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
            });
        }
    }

    pub(super) fn scale_targets(&self, factor: f32, out: &mut Self) {
        out.hits.clear();
        out.hits.reserve(self.hits.len());
        for item in &self.hits {
            out.hits.push(HitTarget {
                key: item.key.clone(),
                rect: scale_rect(item.rect, factor),
                shape: scale_rect(item.shape, factor),
                radii: item.radii.map(|v| v * factor),
                outline: item.outline.map(|r| scale_rect(r, factor)),
                press: item.press,
                focusable: item.focusable,
                role: item.role.clone(),
                label: item.label.clone(),
                checked: item.checked,
                layer: item.layer,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                parent: item.parent,
                access: item.access.clone(),
                access_tree: item.access_tree,
                modeless: item.modeless,
                control: item.control,
            });
        }
        out.inputs.clear();
        for item in &self.inputs {
            let mut region = item.clone();
            region.rect = scale_rect(item.rect, factor);
            region.scroll_x *= factor;
            region.caret = scale_rect(item.caret, factor);
            region.preedit = item.preedit.map(|r| scale_rect(r, factor));
            region.size *= factor;
            out.inputs.push(region);
        }
        out.scrolls.clear();
        for item in &self.scrolls {
            let mut region = item.clone();
            region.rect = scale_rect(item.rect, factor);
            region.port = scale_rect(item.port, factor);
            region.content_width *= factor;
            region.offset_x *= factor;
            region.max_offset_x *= factor;
            region.track = item.track.map(|t| scale_rect(t, factor));
            region.thumb = item.thumb.map(|t| scale_rect(t, factor));
            region.clip = item.clip.map(|c| scale_rect(c, factor));
            region.clip_round = item.clip_round.map(|c| c.scaled(factor));
            out.scrolls.push(region);
        }
    }
}

/// A whole-number scale keeps logical px edges on device px (1x, 2x, 3x).
pub(super) fn is_whole(factor: f32) -> bool {
    (factor - factor.round()).abs() < 1e-3
}

/// Scale a rect and put its four edges on device pixels, so a fill ends and a
/// border starts on a pixel boundary (1.25x / 1.5x would blur both). A
/// non-empty rect stays at least one device pixel wide and high.
pub(super) fn snap_rect(rect: Rect, factor: f32) -> Rect {
    let edge = |logical: f32| (logical * factor).round();
    let (x0, y0) = (edge(rect.x), edge(rect.y));
    let (x1, y1) = (edge(rect.x + rect.w), edge(rect.y + rect.h));
    let span = |from: f32, to: f32, logical: f32| {
        if logical > 0.0 {
            (to - from).max(1.0)
        } else {
            0.0
        }
    };
    Rect::new(x0, y0, span(x0, x1, rect.w), span(y0, y1, rect.h))
}

/// A border is a whole number of device pixels, never thinner than one.
pub(super) fn snap_border(width: f32, factor: f32) -> f32 {
    if width > 0.0 {
        (width * factor).round().max(1.0)
    } else {
        0.0
    }
}

pub(super) fn scale_rect(rect: Rect, factor: f32) -> Rect {
    Rect::new(
        rect.x * factor,
        rect.y * factor,
        rect.w * factor,
        rect.h * factor,
    )
}
