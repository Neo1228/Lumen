//! `linearGradient` and `radialGradient` paint servers referenced by `url(#id)`.

use lumen_ui::Color;
use roxmltree::{Document, Node};
use tiny_skia::{
    GradientStop, LinearGradient, Point, RadialGradient, Rect, Shader, SpreadMode, Transform,
};

use super::style::{parse_color, property};
use super::transform::parse_transform;

/// `href` chains longer than this are treated as cycles.
const MAX_HREF_DEPTH: usize = 8;

fn find<'a, 'input>(doc: &'a Document<'input>, id: &str) -> Option<Node<'a, 'input>> {
    doc.descendants().find(|n| {
        n.attribute("id") == Some(id)
            && matches!(n.tag_name().name(), "linearGradient" | "radialGradient")
    })
}

/// The gradient followed by the gradients it inherits from, nearest first.
fn chain<'a, 'input>(doc: &'a Document<'input>, first: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    let mut nodes = vec![first];
    let mut current = first;
    while nodes.len() < MAX_HREF_DEPTH {
        let href = current
            .attribute("href")
            .or_else(|| current.attribute(("http://www.w3.org/1999/xlink", "href")));
        let Some(next) = href
            .and_then(|h| h.strip_prefix('#'))
            .and_then(|id| find(doc, id))
        else {
            break;
        };
        nodes.push(next);
        current = next;
    }
    nodes
}

/// A number or percentage; `100%` is `whole`.
fn number(value: &str, whole: f32) -> Option<f32> {
    let v = value.trim();
    let n = match v.strip_suffix('%') {
        Some(p) => p.trim().parse::<f32>().ok()? / 100.0 * whole,
        None => v.trim_end_matches("px").parse::<f32>().ok()?,
    };
    n.is_finite().then_some(n)
}

fn stops(nodes: &[Node<'_, '_>], tint: Color, factor: f32) -> Vec<(f32, [u8; 4])> {
    let Some(owner) = nodes
        .iter()
        .find(|n| n.children().any(|c| c.tag_name().name() == "stop"))
    else {
        return Vec::new();
    };
    let mut last = 0.0f32;
    owner
        .children()
        .filter(|c| c.tag_name().name() == "stop")
        .map(|stop| {
            let offset = stop
                .attribute("offset")
                .and_then(|v| number(v, 1.0))
                .unwrap_or(0.0)
                .clamp(0.0, 1.0)
                .max(last);
            last = offset;
            let raw = property(stop, "stop-color")
                .unwrap_or("black")
                .trim()
                .to_ascii_lowercase();
            let (r, g, b) = if raw == "currentcolor" {
                (tint.r, tint.g, tint.b)
            } else {
                parse_color(&raw).unwrap_or((0, 0, 0))
            };
            let opacity = property(stop, "stop-opacity")
                .and_then(|v| number(v, 1.0))
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let alpha = (opacity * factor.clamp(0.0, 1.0) * 255.0).round() as u8;
            (offset, [r, g, b, alpha])
        })
        .collect()
}

fn solid([r, g, b, a]: [u8; 4]) -> Shader<'static> {
    Shader::SolidColor(tiny_skia::Color::from_rgba8(r, g, b, a))
}

/// Shader for the gradient `id` painting a shape with bounding box `bbox` (user space).
/// `None` when the id names no gradient or the gradient paints nothing.
pub(super) fn shader(
    doc: &Document<'_>,
    id: &str,
    bbox: Rect,
    viewport: (f32, f32),
    tint: Color,
    factor: f32,
) -> Option<Shader<'static>> {
    let first = find(doc, id)?;
    let nodes = chain(doc, first);
    let attr = |name: &str| nodes.iter().find_map(|n| n.attribute(name));
    let stops = stops(&nodes, tint, factor);
    let last = stops.last()?.1;
    if stops.len() == 1 {
        return Some(solid(last));
    }
    let user_space = attr("gradientUnits") == Some("userSpaceOnUse");
    let (width, height) = if user_space { viewport } else { (1.0, 1.0) };
    let diagonal = ((width * width + height * height) / 2.0).sqrt();
    let coord = |name: &str, whole: f32, default: f32| {
        attr(name)
            .and_then(|v| number(v, whole))
            .unwrap_or(default * whole)
    };
    let mut transform: Transform = parse_transform(attr("gradientTransform")).to_skia();
    if !user_space {
        if bbox.width() <= 0.0 || bbox.height() <= 0.0 {
            return None;
        }
        transform = transform
            .post_scale(bbox.width(), bbox.height())
            .post_translate(bbox.x(), bbox.y());
    }
    let mode = match attr("spreadMethod") {
        Some("reflect") => SpreadMode::Reflect,
        Some("repeat") => SpreadMode::Repeat,
        _ => SpreadMode::Pad,
    };
    let skia_stops = stops
        .iter()
        .map(|&(offset, [r, g, b, a])| {
            GradientStop::new(offset, tiny_skia::Color::from_rgba8(r, g, b, a))
        })
        .collect();
    let built = if first.tag_name().name() == "linearGradient" {
        LinearGradient::new(
            Point::from_xy(coord("x1", width, 0.0), coord("y1", height, 0.0)),
            Point::from_xy(coord("x2", width, 1.0), coord("y2", height, 0.0)),
            skia_stops,
            mode,
            transform,
        )
    } else {
        let cx = coord("cx", width, 0.5);
        let cy = coord("cy", height, 0.5);
        let focus = Point::from_xy(
            attr("fx").and_then(|v| number(v, width)).unwrap_or(cx),
            attr("fy").and_then(|v| number(v, height)).unwrap_or(cy),
        );
        RadialGradient::new(
            focus,
            0.0,
            Point::from_xy(cx, cy),
            coord("r", diagonal, 0.5),
            skia_stops,
            mode,
            transform,
        )
    };
    Some(built.unwrap_or_else(|| solid(last)))
}
