//! Presentation attributes (`fill`, `stroke`, opacity, ...) and their inheritance.

use roxmltree::Node;
use tiny_skia::{LineCap, LineJoin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PaintKind {
    None,
    Current,
    Rgb(u8, u8, u8),
}

#[derive(Clone, Debug)]
pub(super) struct Style {
    pub(super) fill: PaintKind,
    pub(super) stroke: PaintKind,
    /// Paint server id of `fill="url(#id)"`; `fill` then holds the fallback.
    pub(super) fill_url: Option<String>,
    /// Paint server id of `stroke="url(#id)"`.
    pub(super) stroke_url: Option<String>,
    pub(super) stroke_width: f32,
    pub(super) line_cap: LineCap,
    pub(super) line_join: LineJoin,
    /// Group opacity, multiplied down the tree.
    pub(super) opacity: f32,
    pub(super) fill_opacity: f32,
    pub(super) stroke_opacity: f32,
    pub(super) dash: Option<Vec<f32>>,
    pub(super) dash_offset: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: PaintKind::Current,
            stroke: PaintKind::None,
            fill_url: None,
            stroke_url: None,
            stroke_width: 1.0,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            opacity: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            dash: None,
            dash_offset: 0.0,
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
            "stroke-dasharray",
            "stroke-dashoffset",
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
            "fill" => (self.fill, self.fill_url) = parse_paint_ref(value),
            "stroke" => (self.stroke, self.stroke_url) = parse_paint_ref(value),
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
            "stroke-dasharray" => {
                if value.eq_ignore_ascii_case("none") {
                    self.dash = None;
                } else {
                    let mut scanner = super::number::NumberScanner::new(value);
                    let mut list = Vec::new();
                    while let Some(n) = scanner.next() {
                        if n.is_finite() && n >= 0.0 {
                            list.push(n);
                        }
                    }
                    if list.len() >= 2 && list.len() % 2 == 0 && list.iter().any(|n| *n > 0.0) {
                        self.dash = Some(list);
                    }
                }
            }
            "stroke-dashoffset" => {
                if let Some(offset) = parse_length(value).filter(|n| n.is_finite()) {
                    self.dash_offset = offset;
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

/// A paint and, for `url(#id) fallback`, the referenced id.
fn parse_paint_ref(value: &str) -> (PaintKind, Option<String>) {
    let parsed = value
        .strip_prefix("url(")
        .and_then(|rest| rest.split_once(')'));
    let Some((target, fallback)) = parsed else {
        return (parse_paint(value), None);
    };
    let id = target.trim_matches(['"', '\'', ' ']).strip_prefix('#');
    let fallback = match fallback.trim() {
        "" => PaintKind::Current,
        other => parse_paint(other),
    };
    (fallback, id.map(str::to_owned))
}

fn parse_paint(value: &str) -> PaintKind {
    let v = value.trim().to_ascii_lowercase();
    if let Some(rgb) = parse_color(&v) {
        return PaintKind::Rgb(rgb.0, rgb.1, rgb.2);
    }
    match v.as_str() {
        "" | "none" | "transparent" => PaintKind::None,
        _ => PaintKind::Current,
    }
}

/// Parse `#rgb`, `#rrggbb`, `rgb(r,g,b)` or the CSS basic named colours.
pub(super) fn parse_color(v: &str) -> Option<(u8, u8, u8)> {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#') {
        let digit = |at: usize| u8::from_str_radix(&hex[at..at + 1], 16).ok();
        let pair = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        return match hex.len() {
            3 => Some((digit(0)? * 17, digit(1)? * 17, digit(2)? * 17)),
            6 => Some((pair(0)?, pair(2)?, pair(4)?)),
            _ => None,
        };
    }
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split([',', ' ']).filter(|p| !p.is_empty()).collect();
        if parts.len() == 3 {
            let channel = |p: &str| {
                p.trim()
                    .parse::<f32>()
                    .ok()
                    .map(|n| n.clamp(0.0, 255.0) as u8)
            };
            return Some((channel(parts[0])?, channel(parts[1])?, channel(parts[2])?));
        }
        return None;
    }
    let named = match v {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "lime" => (0, 255, 0),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "silver" => (192, 192, 192),
        _ => return None,
    };
    Some(named)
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
