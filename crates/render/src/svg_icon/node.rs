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
    parent_style: Style,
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
            let style = parent_style.apply_node(node);
            let mat = parent_mat.compose(parse_transform(node.attribute("transform")));
            for child in node.children() {
                render_node(child, style, mat, view, color, pixmap);
            }
            return;
        }
        "path" | "line" | "polyline" | "polygon" | "circle" | "ellipse" | "rect" => {}
        _ => return,
    }

    let style = parent_style.apply_node(node);
    let local = parse_transform(node.attribute("transform"));
    let mat = parent_mat.compose(local).compose(view);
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
    if style.fill == PaintKind::Current && tag != "line" {
        let alpha = tint_alpha(color, style.opacity * style.fill_opacity);
        if alpha > 0 {
            let mut paint = Paint::default();
            paint.set_color_rgba8(color.r, color.g, color.b, alpha);
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
        }
    }

    // Strokes.
    if style.stroke == PaintKind::Current && style.stroke_width > 0.0 {
        let alpha = tint_alpha(color, style.opacity * style.stroke_opacity);
        if alpha > 0 {
            let stroke = Stroke {
                width: style.stroke_width,
                miter_limit: MITER_LIMIT,
                line_cap: style.line_cap,
                line_join: style.line_join,
                dash: None,
            };
            let mut paint = Paint::default();
            paint.set_color_rgba8(color.r, color.g, color.b, alpha);
            paint.anti_alias = true;
            pixmap.stroke_path(&path, &paint, &stroke, transform, None);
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
