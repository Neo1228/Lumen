//! Tree walk: group inheritance, drawable elements, fill and stroke.

use lumen_ui::Color;
use roxmltree::{Document, Node};
use tiny_skia::{FillRule, Paint, Path, Pixmap, Stroke};

use super::gradient;
use super::shape::build_shape;
use super::style::{PaintKind, Style};
use super::transform::{Mat, parse_transform};

/// SVG default `stroke-miterlimit`.
pub(super) const MITER_LIMIT: f32 = 4.0;

// Tree rendering
// ---------------------------------------------------------------------------

/// What every node of one document shares.
#[derive(Clone, Copy)]
pub(super) struct Frame<'a, 'd> {
    pub(super) view: Mat,
    pub(super) doc: &'a Document<'d>,
    pub(super) viewport: (f32, f32),
    pub(super) color: Color,
}

/// Visit every drawable shape under `node` with its resolved style and its matrix in viewBox
/// units.
pub(super) fn walk<'a, 'd>(
    node: Node<'a, 'd>,
    parent_style: &Style,
    parent_mat: Mat,
    visit: &mut dyn FnMut(Node<'a, 'd>, &str, &Style, Mat, Path),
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
                walk(child, &style, user, visit);
            }
            return;
        }
        "path" | "line" | "polyline" | "polygon" | "circle" | "ellipse" | "rect" => {}
        _ => return,
    }

    let style = parent_style.clone().apply_node(node);
    let mat = parent_mat.compose(parse_transform(node.attribute("transform")));
    let Some(path) = build_shape(node, tag) else {
        return;
    };
    visit(node, tag, &style, mat, path);
}

pub(super) fn render_node(
    node: Node<'_, '_>,
    parent_style: &Style,
    parent_mat: Mat,
    frame: Frame<'_, '_>,
    pixmap: &mut Pixmap,
) {
    walk(
        node,
        parent_style,
        parent_mat,
        &mut |_, tag, style, mat, path| {
            paint_shape(tag, style, mat, &path, frame, pixmap);
        },
    );
}

fn paint_shape(
    tag: &str,
    style: &Style,
    user: Mat,
    path: &Path,
    frame: Frame<'_, '_>,
    pixmap: &mut Pixmap,
) {
    let Frame {
        view,
        doc,
        viewport,
        color,
    } = frame;
    // Device = viewBox * root/group transforms * local transform: local transforms operate in
    // user space before the viewBox scales to pixels.
    let mat = view.compose(user);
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

    let bbox = path.compute_tight_bounds().unwrap_or_else(|| path.bounds());
    let paint_for = |kind: PaintKind, url: Option<&str>, opacity: f32| -> Option<Paint<'static>> {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if let Some(id) = url
            && let Some(shader) = gradient::shader(doc, id, bbox, viewport, color, opacity)
        {
            paint.shader = shader;
            return Some(paint);
        }
        let (r, g, b, alpha) = paint_rgba(kind, color, opacity)?;
        paint.set_color_rgba8(r, g, b, alpha);
        (alpha > 0).then_some(paint)
    };

    // Fills.
    if style.fill != PaintKind::None
        && tag != "line"
        && let Some(paint) = paint_for(
            style.fill,
            style.fill_url.as_deref(),
            style.opacity * style.fill_opacity,
        )
    {
        pixmap.fill_path(path, &paint, FillRule::Winding, transform, None);
    }

    // Strokes.
    if style.stroke != PaintKind::None
        && style.stroke_width > 0.0
        && let Some(paint) = paint_for(
            style.stroke,
            style.stroke_url.as_deref(),
            style.opacity * style.stroke_opacity,
        )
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
        pixmap.stroke_path(path, &paint, &stroke, transform, None);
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
