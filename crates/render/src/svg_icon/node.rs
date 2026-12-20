//! Tree walk: group inheritance, drawable elements, fill and stroke.

use lumen_ui::Color;
use roxmltree::Node;
use tiny_skia::{FillRule, Paint, Pixmap, Stroke};

use super::shape::build_shape;
use super::style::{PaintKind, Style};
use super::transform::{Mat, parse_transform};

/// SVG default `stroke-miterlimit`.
const MITER_LIMIT: f32 = 4.0;

// Tree rendering
// ---------------------------------------------------------------------------

pub(super) fn render_node(
    node: Node<'_, '_>,
    parent_style: &Style,
    parent_mat: Mat,
    view: Mat,
    color: Color,
    pixmap: &mut Pixmap,
) {
    if !node.is_element() {
        return;
    }
    let tag = node.tag_name().name();
    match tag {
        "defs" | "clipPath" | "mask" | "symbol" | "marker" | "pattern" | "title" | "desc"
        | "metadata" | "style" | "linearGradient" | "radialGradient" | "filter" => return,
        "g" | "svg" => {
            let style = parent_style.clone().apply_node(node);
            let user = parent_mat.compose(parse_transform(node.attribute("transform")));
            for child in node.children() {
                render_node(child, &style, user, view, color, pixmap);
            }
            return;
        }
        "path" | "line" | "polyline" | "polygon" | "circle" | "ellipse" | "rect" => {}
        _ => return,
    }

    let style = parent_style.clone().apply_node(node);
    let local = parse_transform(node.attribute("transform"));
    // Device = viewBox * root/group transforms * local transform: local transforms operate in
    // user space before the viewBox scales to pixels.
    let mat = view.compose(parent_mat).compose(local);
    if !mat.a.is_finite()
        || !mat.b.is_finite()
        || !mat.c.is_finite()
        || !mat.d.is_finite()
        || !mat.e.is_finite()
        || !mat.f.is_finite()
    {
        return;
    }
    let transform = mat.to_skia();
    if !transform.is_valid() {
        return;
    }

    let Some(path) = build_shape(node, tag) else {
        return;
    };

    // Fills.
    if style.fill != PaintKind::None
        && tag != "line"
        && let Some((r, g, b, alpha)) =
            paint_rgba(style.fill, color, style.opacity * style.fill_opacity)
        && alpha > 0
    {
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, alpha);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }

    // Strokes.
    if style.stroke != PaintKind::None
        && style.stroke_width > 0.0
        && let Some((r, g, b, alpha)) =
            paint_rgba(style.stroke, color, style.opacity * style.stroke_opacity)
        && alpha > 0
    {
        let stroke = Stroke {
            width: style.stroke_width,
            miter_limit: MITER_LIMIT,
            line_cap: style.line_cap,
            line_join: style.line_join,
            dash: style
                .dash
                .as_ref()
                .and_then(|array| tiny_skia::StrokeDash::new(array.clone(), style.dash_offset)),
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, alpha);
        paint.anti_alias = true;
        pixmap.stroke_path(&path, &paint, &stroke, transform, None);
    }
}

/// Resolve a paint to non-premultiplied RGBA channels before the pixmap premultiplies them.
fn paint_rgba(paint: PaintKind, tint: Color, factor: f32) -> Option<(u8, u8, u8, u8)> {
    match paint {
        PaintKind::None => None,
        PaintKind::Current => {
            let alpha = tint_alpha(tint, factor);
            Some((tint.r, tint.g, tint.b, alpha))
        }
        PaintKind::Rgb(r, g, b) => {
            let alpha = (factor.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8;
            Some((r, g, b, alpha))
        }
    }
}

fn tint_alpha(color: Color, factor: f32) -> u8 {
    let a = (f32::from(color.a) * factor).round();
    if a.is_finite() {
        a.clamp(0.0, 255.0) as u8
    } else {
        0
    }
}
