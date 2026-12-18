//! Native SVG icon rasterizer.
//!
//! Renders a subset of SVG sufficient for Lucide-style icons into a
//! premultiplied RGBA8 buffer using `tiny-skia`.

mod node;
mod number;
mod path;
mod shape;
mod style;
mod transform;

#[cfg(test)]
mod tests;

use lumen_ui::Color;
use roxmltree::Document;
use tiny_skia::Pixmap;

use node::render_node;
use number::NumberScanner;
use style::Style;
use transform::{Mat, parse_transform};

#[cfg(test)]
thread_local! {
    /// `rasterize` calls on this thread (negative-cache tests).
    pub(crate) static RASTERIZE_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

const MAX_SIDE: u32 = 1024;
const DEFAULT_VIEWBOX: (f32, f32, f32, f32) = (0.0, 0.0, 24.0, 24.0);

/// Rasterize an SVG document into premultiplied RGBA8 bytes (`width * height * 4`).
///
/// Returns `None` for zero/excessive dimensions, malformed XML, or a non-`svg` root.
pub(crate) fn rasterize(svg: &str, width: u32, height: u32, color: Color) -> Option<Vec<u8>> {
    #[cfg(test)]
    RASTERIZE_CALLS.with(|calls| calls.set(calls.get() + 1));
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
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

    let sx = width as f32 / vb_w;
    let sy = height as f32 / vb_h;
    let view = Mat {
        a: sx,
        b: 0.0,
        c: 0.0,
        d: sy,
        e: -vb_x * sx,
        f: -vb_y * sy,
    };

    let mut pixmap = Pixmap::new(width, height)?;
    let root_style = Style::default().apply_node(root);
    let root_mat = parse_transform(root.attribute("transform")).compose(Mat::IDENTITY);
    let mat = root_mat;

    // Render the root's children using the root style/matrix. The root itself is
    // not a drawable shape, so only groups/shapes inside are visited.
    for child in root.children() {
        render_node(child, root_style, mat, view, color, &mut pixmap);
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
