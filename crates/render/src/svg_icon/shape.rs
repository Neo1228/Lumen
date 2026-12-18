//! Basic shapes (`rect`, `circle`, `ellipse`, `line`, `poly*`, `path`) as `tiny-skia` paths.

use roxmltree::Node;
use tiny_skia::{Path, PathBuilder};

use super::number::NumberScanner;
use super::path::parse_path_data;
use super::style::{parse_length, property};

pub(super) fn build_shape(node: Node<'_, '_>, tag: &str) -> Option<Path> {
    let mut builder = PathBuilder::new();
    match tag {
        "path" => {
            let d = property(node, "d")?;
            if !parse_path_data(d, &mut builder) {
                return None;
            }
        }
        "line" => {
            let x1 = attr_num(node, "x1", 0.0);
            let y1 = attr_num(node, "y1", 0.0);
            let x2 = attr_num(node, "x2", 0.0);
            let y2 = attr_num(node, "y2", 0.0);
            builder.move_to(x1, y1);
            builder.line_to(x2, y2);
        }
        "polyline" | "polygon" => {
            let raw = property(node, "points")?;
            let mut scanner = NumberScanner::new(raw);
            let mut first = true;
            let mut count = 0usize;
            while let Some(x) = scanner.next() {
                let y = scanner.next()?;
                if first {
                    builder.move_to(x, y);
                    first = false;
                } else {
                    builder.line_to(x, y);
                }
                count += 1;
            }
            if count == 0 {
                return None;
            }
            if tag == "polygon" {
                builder.close();
            }
        }
        "circle" => {
            let cx = attr_num(node, "cx", 0.0);
            let cy = attr_num(node, "cy", 0.0);
            let r = attr_num(node, "r", 0.0);
            if r <= 0.0 {
                return None;
            }
            push_ellipse(&mut builder, cx, cy, r, r);
        }
        "ellipse" => {
            let cx = attr_num(node, "cx", 0.0);
            let cy = attr_num(node, "cy", 0.0);
            let rx = attr_num(node, "rx", 0.0);
            let ry = attr_num(node, "ry", 0.0);
            if rx <= 0.0 || ry <= 0.0 {
                return None;
            }
            push_ellipse(&mut builder, cx, cy, rx, ry);
        }
        "rect" => {
            let x = attr_num(node, "x", 0.0);
            let y = attr_num(node, "y", 0.0);
            let w = attr_num(node, "width", 0.0);
            let h = attr_num(node, "height", 0.0);
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let rx_attr = node
                .attribute("rx")
                .and_then(parse_length)
                .filter(|v| *v >= 0.0);
            let ry_attr = node
                .attribute("ry")
                .and_then(parse_length)
                .filter(|v| *v >= 0.0);
            let rx = match (rx_attr, ry_attr) {
                (Some(rx), Some(_)) => rx.min(w / 2.0),
                (Some(rx), None) => rx.min(w / 2.0).min(h / 2.0),
                (None, Some(ry)) => ry.min(w / 2.0).min(h / 2.0),
                (None, None) => 0.0,
            };
            let ry = match (rx_attr, ry_attr) {
                (Some(_), Some(ry)) => ry.min(h / 2.0),
                (Some(rx), None) => rx.min(w / 2.0).min(h / 2.0),
                (None, Some(ry)) => ry.min(w / 2.0).min(h / 2.0),
                (None, None) => 0.0,
            };
            push_rect(&mut builder, x, y, w, h, rx, ry);
        }
        _ => return None,
    }
    builder.finish()
}

fn attr_num(node: Node<'_, '_>, name: &str, default: f32) -> f32 {
    property(node, name)
        .and_then(parse_length)
        .unwrap_or(default)
}

const KAPPA: f32 = 0.552_284_8;

fn push_rect(builder: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) {
    if rx <= 0.0 || ry <= 0.0 {
        builder.move_to(x, y);
        builder.line_to(x + w, y);
        builder.line_to(x + w, y + h);
        builder.line_to(x, y + h);
        builder.close();
        return;
    }
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    builder.move_to(x + rx, y);
    builder.line_to(x + w - rx, y);
    builder.cubic_to(x + w - rx + kx, y, x + w, y + ry - ky, x + w, y + ry);
    builder.line_to(x + w, y + h - ry);
    builder.cubic_to(
        x + w,
        y + h - ry + ky,
        x + w - rx + kx,
        y + h,
        x + w - rx,
        y + h,
    );
    builder.line_to(x + rx, y + h);
    builder.cubic_to(x + rx - kx, y + h, x, y + h - ry + ky, x, y + h - ry);
    builder.line_to(x, y + ry);
    builder.cubic_to(x, y + ry - ky, x + rx - kx, y, x + rx, y);
    builder.close();
}

fn push_ellipse(builder: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32) {
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    builder.move_to(cx, cy - ry);
    builder.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    builder.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    builder.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    builder.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    builder.close();
}
