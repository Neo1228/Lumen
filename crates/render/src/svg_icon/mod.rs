//! Native SVG icon rasterizer.
//!
//! Renders a subset of SVG sufficient for Lucide-style icons into a
//! premultiplied RGBA8 buffer using `tiny-skia`.

mod gradient;
mod ink;
mod node;
mod number;
mod path;
mod shape;
mod style;
mod transform;

#[cfg(test)]
mod tests;

pub use ink::{IconInk, OPTICAL_ATTRIBUTE, Placement, icon_ink};

use lumen_ui::Color;
use roxmltree::Document;
use tiny_skia::Pixmap;

use node::{Frame, render_node};
use number::NumberScanner;
use style::Style;
use transform::{Mat, parse_transform};

#[cfg(test)]
thread_local! {
    /// `rasterize` calls on this thread (negative-cache tests).
    pub(crate) static RASTERIZE_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

const MAX_SIDE: u32 = 1024;
/// Longest side of a whole document shown in the viewer, which is far larger than an icon.
const MAX_DOCUMENT_SIDE: u32 = 2048;
const DEFAULT_VIEWBOX: (f32, f32, f32, f32) = (0.0, 0.0, 24.0, 24.0);

/// Rasterize a document for the SVG viewer, keeping its own fill and stroke colours.
///
/// `fallback` tints `currentColor` and shapes that name no paint; icons pass their theme colour.
#[must_use]
pub fn rasterize_colored(svg: &str, width: u32, height: u32, fallback: Color) -> Option<Vec<u8>> {
    rasterize_within(
        svg,
        width,
        height,
        fallback,
        MAX_DOCUMENT_SIDE,
        Placement::AUTHORED,
    )
}

/// Natural pixel size declared by the root `width`/`height` attributes, else the viewBox.
#[must_use]
pub fn document_dimensions(svg: &str) -> Option<(u32, u32)> {
    let doc = Document::parse(svg).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }
    let length = |name: &str| -> Option<f32> {
        let raw = root.attribute(name)?.trim();
        let raw = raw.strip_suffix("px").unwrap_or(raw);
        raw.parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0)
    };
    if let (Some(w), Some(h)) = (length("width"), length("height")) {
        return Some((
            w.round().clamp(1.0, 8192.0) as u32,
            h.round().clamp(1.0, 8192.0) as u32,
        ));
    }
    let (_, _, vb_w, vb_h) = parse_view_box(root.attribute("viewBox"))?;
    Some((
        vb_w.round().clamp(1.0, 8192.0) as u32,
        vb_h.round().clamp(1.0, 8192.0) as u32,
    ))
}

/// Rasterize an SVG document into premultiplied RGBA8 bytes (`width * height * 4`).
///
/// Returns `None` for zero/excessive dimensions, malformed XML, or a non-`svg` root.
#[cfg(test)]
pub(crate) fn rasterize(svg: &str, width: u32, height: u32, color: Color) -> Option<Vec<u8>> {
    rasterize_within(svg, width, height, color, MAX_SIDE, Placement::AUTHORED)
}

/// [`rasterize`] with the glyph moved as `placement` says: how icons are painted.
pub(crate) fn rasterize_icon(
    svg: &str,
    width: u32,
    height: u32,
    color: Color,
    placement: Placement,
) -> Option<Vec<u8>> {
    rasterize_within(svg, width, height, color, MAX_SIDE, placement)
}

fn rasterize_within(
    svg: &str,
    width: u32,
    height: u32,
    color: Color,
    max_side: u32,
    placement: Placement,
) -> Option<Vec<u8>> {
    #[cfg(test)]
    RASTERIZE_CALLS.with(|calls| calls.set(calls.get() + 1));
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let doc = Document::parse(svg).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }

    let (vb_x, vb_y, vb_w, vb_h) =
        parse_view_box(root.attribute("viewBox")).unwrap_or(DEFAULT_VIEWBOX);
    if !vb_w.is_finite() || !vb_h.is_finite() || vb_w <= 0.0 || vb_h <= 0.0 {
        return None;
    }

    let Placement { scale, dx, dy } = placement;
    let sx = width as f32 / vb_w * scale;
    let sy = height as f32 / vb_h * scale;
    let view = Mat {
        a: sx,
        b: 0.0,
        c: 0.0,
        d: sy,
        e: -vb_x * sx + width as f32 * (1.0 - scale) * 0.5 + dx,
        f: -vb_y * sy + height as f32 * (1.0 - scale) * 0.5 + dy,
    };

    let mut pixmap = Pixmap::new(width, height)?;
    let root_style = Style::default().apply_node(root);
    let root_mat = parse_transform(root.attribute("transform")).compose(Mat::IDENTITY);
    let mat = root_mat;

    let frame = Frame {
        view,
        doc: &doc,
        viewport: (vb_w, vb_h),
        color,
    };

    // Render the root's children using the root style/matrix. The root itself is
    // not a drawable shape, so only groups/shapes inside are visited.
    for child in root.children() {
        render_node(child, &root_style, mat, frame, &mut pixmap);
    }

    let data = pixmap.data().to_vec();
    if data.len() != width as usize * height as usize * 4 {
        return None;
    }
    Some(data)
}

fn parse_view_box(attr: Option<&str>) -> Option<(f32, f32, f32, f32)> {
    let raw = attr?;
    let mut nums = NumberScanner::new(raw);
    let x = nums.next()?;
    let y = nums.next()?;
    let w = nums.next()?;
    let h = nums.next()?;
    Some((x, y, w, h))
}
