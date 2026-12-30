//! Ink bounds of an icon, and the placement that centres the ink in its box.
//!
//! Computed from the path data, stroke included, so it needs no pixels. The renderer keeps one
//! [`IconInk`] per source; only the placement, a few multiplications, depends on the size.

use roxmltree::Document;
use tiny_skia::{LineCap, Path, Stroke, Transform};

use super::node::{MITER_LIMIT, walk};
use super::style::{PaintKind, Style};
use super::transform::{Mat, parse_transform};
use super::{DEFAULT_VIEWBOX, parse_view_box};

/// Root attribute of a glyph whose authored position is already the optical centre (a play
/// triangle sits right of its bounding box centre so that it looks centred).
pub const OPTICAL_ATTRIBUTE: &str = "data-optical";

/// Flattening scale of the stroke outline: fine enough for icons on a 24 unit grid.
const STROKE_RESOLUTION: f32 = 16.0;

/// What a box does with an icon: scale about the box centre, then shift, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Below 1 only when the authored ink is larger than the viewBox.
    pub scale: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Placement {
    /// The authored position.
    pub const AUTHORED: Self = Self {
        scale: 1.0,
        dx: 0.0,
        dy: 0.0,
    };
}

/// Where an icon's ink is, relative to its viewBox.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconInk {
    /// Ink width and height as fractions of the viewBox.
    width: f32,
    height: f32,
    /// Ink centre minus viewBox centre, as fractions of the viewBox.
    off_x: f32,
    off_y: f32,
    /// Keep the authored position: optical glyphs, and dashed arcs, which turn about the middle.
    anchored: bool,
}

impl IconInk {
    /// Whether the glyph stays where it was authored.
    #[must_use]
    pub fn is_anchored(&self) -> bool {
        self.anchored
    }

    /// The placement in a `width` x `height` pixel box.
    ///
    /// The ink is centred, and shrunk only if it does not fit. The shift is a whole number of
    /// pixels, so strokes stay on the pixel grid, unless rounding would push ink out of the box.
    #[must_use]
    pub fn placement(&self, width: f32, height: f32) -> Placement {
        let scale = (1.0 / self.width.max(self.height)).min(1.0);
        if self.anchored {
            return Placement {
                scale,
                ..Placement::AUTHORED
            };
        }
        let shift = |off: f32, ink: f32, side: f32| {
            let exact = -off * scale * side;
            let margin = (1.0 - ink * scale) * 0.5 * side;
            // A tie stays where it was authored: half a pixel either way is no better.
            let whole = (exact.abs() - 0.501).ceil().max(0.0).copysign(exact);
            if (whole - exact).abs() <= margin {
                whole
            } else {
                exact
            }
        };
        Placement {
            scale,
            dx: shift(self.off_x, self.width, width),
            dy: shift(self.off_y, self.height, height),
        }
    }
}

/// The ink of `svg`; `None` when it is not an SVG document or draws nothing.
#[must_use]
pub fn icon_ink(svg: &str) -> Option<IconInk> {
    let doc = Document::parse(svg).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }
    let (vb_x, vb_y, vb_w, vb_h) =
        parse_view_box(root.attribute("viewBox")).unwrap_or(DEFAULT_VIEWBOX);
    if !(vb_w > 0.0 && vb_h > 0.0) {
        return None;
    }
    let root_style = Style::default().apply_node(root);
    let root_mat = parse_transform(root.attribute("transform")).compose(Mat::IDENTITY);
    let mut bounds: Option<[f32; 4]> = None;
    let mut dashed = false;
    for child in root.children() {
        walk(
            child,
            &root_style,
            root_mat,
            &mut |_, tag, style, mat, path| {
                dashed |= style.dash.is_some();
                let transform = mat.to_skia();
                if style.fill != PaintKind::None && tag != "line" && style.fill_opacity > 0.0 {
                    extend(&mut bounds, &path, transform);
                }
                if style.stroke != PaintKind::None
                    && style.stroke_width > 0.0
                    && style.stroke_opacity > 0.0
                {
                    let stroke = Stroke {
                        width: style.stroke_width,
                        miter_limit: MITER_LIMIT,
                        line_cap: style.line_cap,
                        line_join: style.line_join,
                        dash: None,
                    };
                    if let Some(outline) = path.stroke(&stroke, STROKE_RESOLUTION) {
                        extend(&mut bounds, &outline, transform);
                    } else if style.line_cap != LineCap::Butt {
                        // A zero-length stroke (`h.01` and shorter) still paints its cap.
                        let r = style.stroke_width * 0.5;
                        let b = path.bounds();
                        if let Some(dot) = tiny_skia::Rect::from_ltrb(
                            b.left() - r,
                            b.top() - r,
                            b.right() + r,
                            b.bottom() + r,
                        ) {
                            extend(
                                &mut bounds,
                                &tiny_skia::PathBuilder::from_rect(dot),
                                transform,
                            );
                        }
                    }
                }
            },
        );
    }
    let [left, top, right, bottom] = bounds?;
    Some(IconInk {
        width: (right - left) / vb_w,
        height: (bottom - top) / vb_h,
        off_x: ((left + right) * 0.5 - vb_x) / vb_w - 0.5,
        off_y: ((top + bottom) * 0.5 - vb_y) / vb_h - 0.5,
        anchored: dashed || root.has_attribute(OPTICAL_ATTRIBUTE),
    })
}

fn extend(bounds: &mut Option<[f32; 4]>, path: &Path, transform: Transform) {
    let Some(path) = path.clone().transform(transform) else {
        return;
    };
    let tight = path.compute_tight_bounds().unwrap_or_else(|| path.bounds());
    let next = [tight.left(), tight.top(), tight.right(), tight.bottom()];
    *bounds = Some(bounds.map_or(next, |[l, t, r, b]| {
        [
            l.min(next[0]),
            t.min(next[1]),
            r.max(next[2]),
            b.max(next[3]),
        ]
    }));
}
