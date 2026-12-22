//! Android `uiautomator dump` XML to a JSON tree.
//!
//! The dump is a nest of `<node … bounds="[x1,y1][x2,y2]" …/>` elements. Only the attributes an
//! agent needs are kept, and each node gets a `frame` normalised to 0..1 when the screen size is
//! known (top-left origin), matching the coordinates `lumen emulator tap` takes.

use serde_json::{Map, Value, json};

const MAX_NODES: usize = 5_000;
const KEPT: &[(&str, &str)] = &[
    ("class", "class"),
    ("text", "text"),
    ("content-desc", "label"),
    ("resource-id", "id"),
    ("package", "package"),
];
const FLAGS: &[(&str, &str)] = &[
    ("clickable", "clickable"),
    ("enabled", "enabled"),
    ("focused", "focused"),
    ("checked", "checked"),
    ("scrollable", "scrollable"),
    ("selected", "selected"),
];

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..end];
        let replacement = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix('#')
                .and_then(|num| {
                    num.strip_prefix(['x', 'X']).map_or_else(
                        || num.parse::<u32>().ok(),
                        |hex| u32::from_str_radix(hex, 16).ok(),
                    )
                })
                .and_then(char::from_u32),
        };
        match replacement {
            Some(ch) => out.push(ch),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `name="value"` pairs of one tag body.
fn attributes(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq]
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default()
            .trim();
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else {
            break;
        };
        if !name.is_empty() {
            out.push((name.to_owned(), unescape(&after[..end])));
        }
        rest = &after[end + 1..];
    }
    out
}

fn bounds(text: &str) -> Option<[i64; 4]> {
    let nums: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    (nums.len() == 4).then(|| [nums[0], nums[1], nums[2], nums[3]])
}

fn node_value(attrs: &[(String, String)], size: Option<(u32, u32)>) -> Map<String, Value> {
    let mut node = Map::new();
    for (from, to) in KEPT {
        if let Some((_, value)) = attrs.iter().find(|(name, _)| name == from)
            && !value.is_empty()
        {
            node.insert((*to).to_owned(), json!(value));
        }
    }
    for (from, to) in FLAGS {
        if let Some((_, value)) = attrs.iter().find(|(name, _)| name == from)
            && value == "true"
        {
            node.insert((*to).to_owned(), json!(true));
        }
    }
    if let Some(rect) = attrs
        .iter()
        .find(|(name, _)| name == "bounds")
        .and_then(|(_, text)| bounds(text))
    {
        node.insert("bounds".to_owned(), json!(rect));
        if let Some((w, h)) = size.filter(|(w, h)| *w > 0 && *h > 0) {
            let (w, h) = (f64::from(w), f64::from(h));
            let frac = |value: i64, dim: f64| ((value as f64 / dim) * 10_000.0).round() / 10_000.0;
            node.insert(
                "frame".to_owned(),
                json!({
                    "x": frac(rect[0], w),
                    "y": frac(rect[1], h),
                    "width": frac(rect[2] - rect[0], w),
                    "height": frac(rect[3] - rect[1], h),
                }),
            );
        }
    }
    node
}

/// Parse a `uiautomator dump` into `{ "children": [...] }`. Text that is not a dump yields an
/// empty tree.
pub(super) fn parse_ui_dump(xml: &str, size: Option<(u32, u32)>) -> Value {
    let mut stack: Vec<Map<String, Value>> = vec![Map::new()];
    let mut count = 0_usize;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if name.trim() == "node" && stack.len() > 1 {
                attach_top(&mut stack);
            }
            continue;
        }
        let self_closing = tag.ends_with('/');
        let body = tag.trim_end_matches('/');
        let name = body.split_whitespace().next().unwrap_or_default();
        if name != "node" {
            continue;
        }
        count += 1;
        if count > MAX_NODES {
            break;
        }
        stack.push(node_value(&attributes(body), size));
        if self_closing {
            attach_top(&mut stack);
        }
    }
    while stack.len() > 1 {
        attach_top(&mut stack);
    }
    let mut root = stack.pop().unwrap_or_default();
    root.entry("children".to_owned())
        .or_insert_with(|| json!([]));
    Value::Object(root)
}

fn attach_top(stack: &mut Vec<Map<String, Value>>) {
    let Some(node) = stack.pop() else {
        return;
    };
    if let Some(parent) = stack.last_mut() {
        let children = parent
            .entry("children".to_owned())
            .or_insert_with(|| json!([]));
        if let Some(list) = children.as_array_mut() {
            list.push(Value::Object(node));
        }
    }
}
