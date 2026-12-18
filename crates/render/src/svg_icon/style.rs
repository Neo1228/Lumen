//! Presentation attributes (`fill`, `stroke`, opacity, ...) and their inheritance.

use roxmltree::Node;
use tiny_skia::{LineCap, LineJoin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PaintKind {
    None,
    Current,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    pub(super) fill: PaintKind,
    pub(super) stroke: PaintKind,
    pub(super) stroke_width: f32,
    pub(super) line_cap: LineCap,
    pub(super) line_join: LineJoin,
    /// Group opacity, multiplied down the tree.
    pub(super) opacity: f32,
    pub(super) fill_opacity: f32,
    pub(super) stroke_opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: PaintKind::Current,
            stroke: PaintKind::None,
            stroke_width: 1.0,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            opacity: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
        }
    }
}

impl Style {
    pub(super) fn apply_node(mut self, node: Node<'_, '_>) -> Self {
        for prop in [
            "fill",
            "stroke",
            "stroke-width",
            "stroke-linecap",
            "stroke-linejoin",
            "opacity",
            "fill-opacity",
            "stroke-opacity",
        ] {
            if let Some(value) = property(node, prop) {
                self.apply_property(prop, value);
            }
        }
        self
    }

    fn apply_property(&mut self, name: &str, raw: &str) {
        let value = raw.trim();
        if value.is_empty() {
            return;
        }
        match name {
            "fill" => self.fill = parse_paint(value),
            "stroke" => self.stroke = parse_paint(value),
            "stroke-width" => {
                if let Some(w) = parse_length(value).filter(|w| w.is_finite() && *w >= 0.0) {
                    self.stroke_width = w;
                }
            }
            "stroke-linecap" => {
                self.line_cap = match value.to_ascii_lowercase().as_str() {
                    "round" => LineCap::Round,
                    "square" => LineCap::Square,
                    _ => LineCap::Butt,
                };
            }
            "stroke-linejoin" => {
                self.line_join = match value.to_ascii_lowercase().as_str() {
                    "round" => LineJoin::Round,
                    "bevel" => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                };
            }
            "opacity" => {
                if let Some(o) = parse_opacity(value) {
                    self.opacity *= o;
                }
            }
            "fill-opacity" => {
                if let Some(o) = parse_opacity(value) {
                    self.fill_opacity = o;
                }
            }
            "stroke-opacity" => {
                if let Some(o) = parse_opacity(value) {
                    self.stroke_opacity = o;
                }
            }
            _ => {}
        }
    }
}

pub(super) fn property<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    if let Some(style) = node.attribute("style") {
        for decl in style.split(';') {
            if let Some((key, value)) = decl.split_once(':') {
                let value = value.trim();
                if key.trim().eq_ignore_ascii_case(name) && !value.is_empty() {
                    return Some(value);
                }
            }
        }
    }
    node.attribute(name)
}

fn parse_paint(value: &str) -> PaintKind {
    let v = value.trim().to_ascii_lowercase();
    match v.as_str() {
        "" | "none" | "transparent" => PaintKind::None,
        _ => PaintKind::Current,
    }
}

pub(super) fn parse_length(value: &str) -> Option<f32> {
    let v = value.trim();
    let v = v
        .strip_suffix("px")
        .or_else(|| v.strip_suffix("PX"))
        .unwrap_or(v);
    v.trim().parse::<f32>().ok().filter(|n| n.is_finite())
}

fn parse_opacity(value: &str) -> Option<f32> {
    let v = value.trim();
    let n = if let Some(p) = v.strip_suffix('%') {
        p.trim().parse::<f32>().ok()? / 100.0
    } else {
        v.parse::<f32>().ok()?
    };
    if n.is_finite() {
        Some(n.clamp(0.0, 1.0))
    } else {
        None
    }
}
