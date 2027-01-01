//! Geometry invariants of every headless scene's layout tree, in English and
//! Korean at three window sizes.
//!
//! `layout_allow.txt` ratchets the reviewed remainder: one `identity` per line.
//! A finding outside the list fails its shard. Set `LUMEN_LAYOUT_REPORT=<dir>`
//! to write every finding of a shard to that directory.

use super::*;
use crate::state::Lang;
use lumen_framework::{Align, Direction, Justify, LayoutKind, LayoutNode, Position, Size};
use std::collections::{BTreeMap, BTreeSet};

const SIZES: &[(f32, f32)] = &[(600.0, 400.0), (960.0, 640.0), (1512.0, 982.0)];
const LINE_RATIO: f32 = lumen_framework::TEXT_LINE_HEIGHT_RATIO;
const SHARDS: usize = 12;

struct Tree {
    nodes: Vec<LayoutNode>,
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
}

impl Tree {
    fn new(nodes: Vec<LayoutNode>) -> Self {
        let mut parent = vec![None; nodes.len()];
        let mut children = vec![Vec::new(); nodes.len()];
        let mut stack: Vec<usize> = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            stack.truncate(node.depth);
            if let Some(&p) = stack.last() {
                parent[i] = Some(p);
                children[p].push(i);
            }
            stack.push(i);
        }
        Self {
            nodes,
            parent,
            children,
        }
    }

    fn ancestors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.parent[i], |&p| self.parent[p])
    }

    /// Nearest key of the node or an ancestor, with generated ids folded.
    fn owner(&self, i: usize) -> String {
        std::iter::once(i)
            .chain(self.ancestors(i))
            .find_map(|n| self.nodes[n].key.as_deref())
            .map_or_else(|| "unkeyed".to_owned(), family)
    }

    fn flow(&self, i: usize) -> Vec<usize> {
        self.children[i]
            .iter()
            .copied()
            .filter(|&c| matches!(self.nodes[c].style.position, Position::Flow))
            .filter(|&c| self.nodes[c].rect.w > 0.0 && self.nodes[c].rect.h > 0.0)
            .collect()
    }

    fn any_wraps(&self, i: usize) -> bool {
        matches!(self.nodes[i].kind, LayoutKind::Text { wrap: true, .. })
            || self.children[i].iter().any(|&c| self.any_wraps(c))
    }

    fn painted(&self, i: usize) -> bool {
        let style = &self.nodes[i].style;
        style.fill.is_some_and(|f| f.a > 0) || style.border_width > 0.0
    }
}

/// A key with indexes, ids and hashes folded to `#`.
fn family(key: &str) -> String {
    key.split('.')
        .map(|part| {
            let digits = part.chars().filter(char::is_ascii_digit).count();
            let generated =
                (part.len() >= 8 && digits >= 4) || (digits > 0 && digits == part.len());
            if generated || part.contains('/') {
                "#"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn line_height(size: f32) -> f32 {
    (size * LINE_RATIO).ceil()
}

/// Vertical centre of what a node visibly draws. The renderer centres a single
/// line in its box, so its optical centre is the capital-height centre of the line box.
fn ink_center_y(node: &LayoutNode) -> f32 {
    let pad = node.style.padding;
    match &node.kind {
        LayoutKind::Text { size, wrap, .. } if !wrap => {
            let inner = node.rect.h - pad.top - pad.bottom;
            let spare = ((inner - line_height(*size)) * 0.5).ceil().max(0.0);
            node.rect.y + pad.top + spare + lumen_framework::render::cap_center(*size)
        }
        _ => node.rect.y + pad.top + (node.rect.h - pad.top - pad.bottom) * 0.5,
    }
}

fn is_content(node: &LayoutNode) -> bool {
    matches!(
        node.kind,
        LayoutKind::Text { wrap: false, .. } | LayoutKind::Icon | LayoutKind::Image
    )
}

/// A button, chip or compact row: a single control line.
fn is_control(tree: &Tree, i: usize) -> bool {
    let node = &tree.nodes[i];
    matches!(node.kind, LayoutKind::Container)
        && node.rect.h <= 40.0
        && node.rect.h >= 14.0
        && (node.press || node.role.as_deref() == Some("button") || tree.painted(i))
}

#[derive(Clone)]
struct Finding {
    category: &'static str,
    key: String,
    detail: String,
}

fn undersized(node: &LayoutNode) -> bool {
    node.rect.w < 24.0 || node.rect.h < 24.0
}

/// Whether the 24px circle on an undersized target reaches another target, or
/// the circle of another undersized one.
/// This is the spacing exception of WCAG 2.2 "Target Size (Minimum)".
fn crowded(tree: &Tree, i: usize) -> bool {
    let node = &tree.nodes[i];
    let centre = |r: lumen_framework::Rect| (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let (x, y) = centre(node.rect);
    tree.nodes.iter().enumerate().any(|(j, other)| {
        if j == i
            || !other.press
            || other.style.layer != node.style.layer
            || other.rect.w <= 0.0
            || other.rect.h <= 0.0
            || tree.ancestors(i).any(|a| a == j)
            || tree.ancestors(j).any(|a| a == i)
        {
            return false;
        }
        let o = other.rect;
        let dx = (o.x - x).max(x - o.x - o.w).max(0.0);
        let dy = (o.y - y).max(y - o.y - o.h).max(0.0);
        let (ox, oy) = centre(o);
        dx.hypot(dy) < 12.0 || (undersized(other) && (ox - x).hypot(oy - y) < 24.0)
    })
}

fn audit(tree: &Tree, window: (f32, f32), out: &mut Vec<Finding>) {
    for i in 0..tree.nodes.len() {
        let node = &tree.nodes[i];
        let r = node.rect;
        if r.w <= 0.0 || r.h <= 0.0 {
            continue;
        }
        let mut push = |category: &'static str, detail: String| {
            out.push(Finding {
                category,
                key: tree.owner(i),
                detail,
            });
        };
        // Whole logical pixels.
        if [r.x, r.y, r.w, r.h]
            .iter()
            .any(|v| (v - v.round()).abs() > 0.01)
        {
            push(
                "fractional",
                format!("{:.2},{:.2} {:.2}x{:.2}", r.x, r.y, r.w, r.h),
            );
        }
        // Flow children stay inside their parent unless something clips them.
        if let Some(p) = tree.parent[i]
            && matches!(node.style.position, Position::Flow)
            && !std::iter::once(p)
                .chain(tree.ancestors(p))
                .any(|a| tree.nodes[a].style.clip_children)
            && tree.nodes[p].style.overflow_x == lumen_framework::Overflow::default()
        {
            let q = tree.nodes[p].rect;
            let over = (q.x - r.x)
                .max(q.y - r.y)
                .max(r.x + r.w - q.x - q.w)
                .max(r.y + r.h - q.y - q.h);
            if over > 0.5 {
                push("outside-parent", format!("by {over:.1}"));
            }
        }
        // Hit targets (WCAG 2.2 SC 2.5.8, including its spacing exception).
        if node.press {
            let key = node.key.as_deref().unwrap_or("");
            if undersized(node) && !key.starts_with("resize.") && crowded(tree, i) {
                push("small-target", format!("{:.0}x{:.0}", r.w, r.h));
            }
        }
        // Dialogs: inside the window and horizontally centred.
        if node.role.as_deref() == Some("dialog") {
            if r.x < 0.0 || r.y < 0.0 || r.x + r.w > window.0 + 0.5 || r.y + r.h > window.1 + 0.5 {
                push(
                    "dialog-outside",
                    format!("{:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.w, r.h),
                );
            }
            let skew = r.x - (window.0 - r.x - r.w);
            // Modal dialogs sit on a centring scrim; popovers, sheets and pages do not.
            let modal = tree.parent[i].is_some_and(|p| {
                let scrim = &tree.nodes[p];
                scrim.rect.w >= window.0
                    && scrim.rect.h >= window.1
                    && (scrim.style.justify == Justify::Center
                        || scrim.style.align == Align::Center)
            });
            if modal && skew.abs() > 1.5 {
                push("dialog-off-centre", format!("x skew {skew:.0}"));
            }
        }
        audit_spacing(node, &mut push);
        audit_radius(tree, i, &mut push);
        if matches!(node.kind, LayoutKind::Container) {
            audit_container(tree, i, &mut push);
            audit_empty_state(tree, i, &mut push);
            audit_count_gap(tree, i, &mut push);
        }
    }
}

fn audit_spacing(node: &LayoutNode, push: &mut impl FnMut(&'static str, String)) {
    let s = &node.style;
    let pad = s.padding;
    for (name, value) in [
        ("gap", s.gap),
        ("pad-l", pad.left),
        ("pad-r", pad.right),
        ("pad-t", pad.top),
        ("pad-b", pad.bottom),
    ] {
        // Borders take no layout space here, so padding may include them.
        let border = if name == "gap" { 0.0 } else { s.border_width };
        let on_grid = |v: f32| (v % 2.0).abs() < 0.01;
        if value > 1.0 && !on_grid(value) && !on_grid(value - border) {
            push("off-scale", format!("{name} {value}"));
        }
    }
}

/// A child nested in a rounded box, inset equally from a corner, shares its
/// centre of curvature: outer radius = inner radius + inset.
fn audit_radius(tree: &Tree, i: usize, push: &mut impl FnMut(&'static str, String)) {
    let node = &tree.nodes[i];
    let inner = node.style.radius;
    let Some(p) = tree.parent[i] else { return };
    let parent = &tree.nodes[p];
    let outer = parent.style.radius;
    if inner <= 0.0 || outer <= 0.0 || !tree.painted(i) || !tree.painted(p) {
        return;
    }
    let (r, q) = (node.rect, parent.rect);
    // Pills and discs are their own shape.
    if inner >= r.h.min(r.w) * 0.5 - 0.5 || outer >= q.h.min(q.w) * 0.5 - 0.5 {
        return;
    }
    let (left, top) = (r.x - q.x, r.y - q.y);
    if (left - top).abs() > 0.5 || !(0.5..=8.0).contains(&left) {
        return;
    }
    if (outer - (inner + left)).abs() > 2.0 {
        push(
            "radius",
            format!("outer {outer} inner {inner} inset {left:.0}"),
        );
    }
}

/// Left edge and width of the ink of a single-line text run, as the renderer places it.
fn ink_span(node: &LayoutNode) -> Option<(f32, f32)> {
    let LayoutKind::Text {
        content,
        size,
        mono,
        weight,
        wrap: false,
        ink_slack,
    } = &node.kind
    else {
        return None;
    };
    let ink = lumen_framework::render::measure_text_weight(content, *size, *mono, *weight)
        .min(node.rect.w);
    let slack = node.rect.w - ink;
    let shift = if slack <= *ink_slack {
        (slack * 0.5).round()
    } else {
        0.0
    };
    Some((node.rect.x + shift, ink))
}

/// An empty state (a centred column of an icon over its message) is one block: every
/// glyph and every line of it shares the column's centre.
fn audit_empty_state(tree: &Tree, i: usize, push: &mut impl FnMut(&'static str, String)) {
    let node = &tree.nodes[i];
    let flow = tree.flow(i);
    let is_icon = |c: usize| matches!(tree.nodes[c].kind, LayoutKind::Icon | LayoutKind::Image);
    if node.style.direction == Direction::Row
        || node.style.align != Align::Center
        || !flow.first().is_some_and(|&c| is_icon(c))
    {
        return;
    }
    let pad = node.style.padding;
    let centre = node.rect.x + pad.left + (node.rect.w - pad.left - pad.right) * 0.5;
    for &c in &flow[1..] {
        let child = &tree.nodes[c];
        let (left, width) = ink_span(child).unwrap_or((child.rect.x, child.rect.w));
        let off = left + width * 0.5 - centre;
        if off.abs() > 1.5 {
            push("empty-off-centre", format!("by {off:+.0}"));
        }
    }
}

/// A count belongs to its label: it follows at a small gap, not after an over-wide box.
fn audit_count_gap(tree: &Tree, i: usize, push: &mut impl FnMut(&'static str, String)) {
    let node = &tree.nodes[i];
    if node.style.direction != Direction::Row || node.style.justify != Justify::Start {
        return;
    }
    for pair in tree.flow(i).windows(2) {
        let (label, count) = (&tree.nodes[pair[0]], &tree.nodes[pair[1]]);
        let LayoutKind::Text { content, .. } = &count.kind else {
            continue;
        };
        if content.is_empty()
            || !content.bytes().all(|b| b.is_ascii_digit())
            // A growing label right-aligns its count on purpose.
            || matches!(label.style.width, Size::Grow(_))
        {
            continue;
        }
        // A value in a column shared with the neighbouring rows is a table cell, not a count.
        let column = tree.parent[i].is_some_and(|p| {
            tree.children[p].iter().any(|&other| {
                other != i
                    && tree.flow(other).iter().any(|&c| {
                        let cell = &tree.nodes[c];
                        matches!(cell.kind, LayoutKind::Text { .. })
                            && (cell.rect.x - count.rect.x).abs() < 0.5
                    })
            })
        });
        if column {
            continue;
        }
        let (Some((left, width)), Some((next, _))) = (ink_span(label), ink_span(count)) else {
            continue;
        };
        let gap = next - (left + width);
        // Half a pixel of box rounding on each side.
        if gap > 9.0 {
            push("count-gap", format!("{gap:.0}px"));
        }
    }
}

fn audit_container(tree: &Tree, i: usize, push: &mut impl FnMut(&'static str, String)) {
    let node = &tree.nodes[i];
    let row = node.style.direction == Direction::Row;
    let flow = tree.flow(i);
    let r = node.rect;
    // Flow siblings never overlap (a negative gap stacks avatars on purpose).
    for pair in flow.windows(2) {
        let (a, b) = (tree.nodes[pair[0]].rect, tree.nodes[pair[1]].rect);
        let overlap = if row {
            a.x + a.w - b.x
        } else {
            a.y + a.h - b.y
        };
        if overlap > 0.5 && node.style.gap >= 0.0 {
            push("sibling-overlap", format!("by {overlap:.1}"));
        }
    }
    let content: Vec<usize> = flow
        .iter()
        .copied()
        .filter(|&c| is_content(&tree.nodes[c]))
        .collect();
    if is_control(tree, i) {
        // Glyphs and icons sit on the control's centre line.
        // A two-line item aligns its icon with the first line instead.
        let stacked = flow
            .iter()
            .any(|&c| tree.nodes[c].style.direction == Direction::Column && tree.flow(c).len() > 1);
        if (row && !stacked) || flow.len() == 1 {
            let pad = node.style.padding;
            let centre = r.y + pad.top + (r.h - pad.top - pad.bottom) * 0.5;
            for &c in &content {
                let off = ink_center_y(&tree.nodes[c]) - centre;
                if off.abs() > 1.0 {
                    let kind = match tree.nodes[c].kind {
                        LayoutKind::Text { .. } => "text",
                        _ => "icon",
                    };
                    push("off-centre-y", format!("{kind} {off:+.1} in h{:.0}", r.h));
                }
            }
        }
        // A lone glyph in a square-ish button is centred horizontally too.
        if let [c] = flow[..]
            && r.w <= 48.0
            && r.h >= 20.0
            && node.style.justify == Justify::Center
        {
            let child = &tree.nodes[c];
            let mut shift = 0.0;
            let width = match &child.kind {
                LayoutKind::Text {
                    content,
                    size,
                    mono,
                    weight,
                    ink_slack,
                    ..
                } => {
                    let ink = lumen_framework::render::measure_text_weight(
                        content, *size, *mono, *weight,
                    )
                    .min(child.rect.w);
                    let slack = child.rect.w - ink;
                    // The renderer moves a slightly loose centred label by half.
                    if slack <= *ink_slack {
                        shift = (slack * 0.5).round();
                    }
                    Some(ink)
                }
                LayoutKind::Icon => Some(child.rect.w),
                _ => None,
            };
            if let Some(width) = width {
                let left = child.rect.x + shift - r.x;
                let right = r.x + r.w - child.rect.x - shift - width;
                // Text boxes keep up to a pixel of slack after the ink.
                if (left - right).abs() > 2.5 {
                    push("off-centre-x", format!("left {left:.0} right {right:.0}"));
                }
            }
        }
        // Centred content needs equal side padding. Start-aligned rows may
        // indent or keep a tighter edge for a trailing action.
        let pad = node.style.padding;
        if row && node.style.justify == Justify::Center && (pad.left - pad.right).abs() > 0.5 {
            push("padding-asymmetry", format!("l{} r{}", pad.left, pad.right));
        }
    }
    // One centre line across a toolbar.
    // Bottom-aligned bars (underline tabs) share a baseline instead.
    if row && (20.0..=56.0).contains(&r.h) && flow.len() > 1 && node.style.align != Align::End {
        audit_center_line(tree, &flow, push);
    }
    // Icon to label.
    if row && (node.press || tree.painted(i)) {
        for pair in flow.windows(2) {
            let (a, b) = (&tree.nodes[pair[0]], &tree.nodes[pair[1]]);
            if matches!(a.kind, LayoutKind::Icon) && matches!(b.kind, LayoutKind::Text { .. }) {
                let gap = b.rect.x + b.style.padding.left - (a.rect.x + a.rect.w);
                if ![4.0, 6.0, 8.0, 10.0].iter().any(|v| (gap - v).abs() <= 0.5) {
                    push("icon-gap", format!("{gap:.1}"));
                }
            }
        }
    }
    // Rows of one list share their left edge, width and height.
    if !row {
        let mut lists: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &c in &flow {
            let child = &tree.nodes[c];
            if let Some(key) = child.key.as_deref()
                && child.press
                && !tree.any_wraps(c)
            {
                lists.entry(family(key)).or_default().push(c);
            }
        }
        for rows in lists.values() {
            let first = tree.nodes[rows[0]].rect;
            for &c in &rows[1..] {
                let other = tree.nodes[c].rect;
                if (other.x - first.x).abs() > 0.5
                    || (other.w - first.w).abs() > 0.5
                    || (other.h - first.h).abs() > 0.5
                {
                    push(
                        "list-row",
                        format!(
                            "{:.0}+{:.0}x{:.0} vs {:.0}+{:.0}x{:.0}",
                            other.x, other.w, other.h, first.x, first.w, first.h
                        ),
                    );
                }
            }
        }
    }
}

/// Controls, icons and labels of a bar share one centre line.
fn audit_center_line(tree: &Tree, flow: &[usize], push: &mut impl FnMut(&'static str, String)) {
    let items: Vec<(f32, f32)> = flow
        .iter()
        .filter(|&&c| {
            let n = &tree.nodes[c];
            (is_content(n) || is_control(tree, c))
                && !matches!(n.style.height, Size::Grow(_))
                && !tree.any_wraps(c)
        })
        .map(|&c| {
            let n = &tree.nodes[c];
            (ink_center_y(n), n.rect.h)
        })
        .collect();
    let Some(&(first, _)) = items.first() else {
        return;
    };
    let spread = items
        .iter()
        .map(|(y, _)| (y - first).abs())
        .fold(0.0_f32, f32::max);
    if spread > 1.5 {
        push("centre-line", format!("spread {spread:.1}"));
    }
}

fn sweep_scene(name: &str, out: &mut Vec<(Finding, String)>) {
    let dir = temp_dir("layout-geometry");
    let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
    if name == "skills" || name == "artifacts" {
        state.set_workspace(&dir);
    }
    if !state.apply_scene(name) {
        return;
    }
    lumen_framework::install_renderer_measure();
    let first = SIZES[0];
    state.handle_resize(first.0, first.1);
    let mut runtime = Runtime::new(state, view, first, Env::default());
    for ko in [false, true] {
        runtime
            .state_mut()
            .set_language(if ko { Lang::Ko } else { Lang::En });
        for &(w, h) in SIZES {
            runtime.state_mut().handle_resize(w, h);
            runtime.resize(w, h);
            runtime.mark_dirty();
            runtime.frame(0.0);
            let tree = Tree::new(runtime.layout_nodes());
            let mut found = Vec::new();
            audit(&tree, (w, h), &mut found);
            let context = format!("scene={name} lang={} {w}x{h}", if ko { "ko" } else { "en" });
            out.extend(found.into_iter().map(|f| (f, context.clone())));
        }
    }
}

fn allow_list() -> BTreeSet<&'static str> {
    include_str!("layout_allow.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// The identity with its owner replaced by `*`.
fn any_owner(identity: &str) -> String {
    let mut parts = identity.splitn(3, '|');
    let category = parts.next().unwrap_or("");
    let detail = parts.nth(1).unwrap_or("");
    format!("{category}|*|{detail}")
}

fn shard(index: usize) {
    // Text metrics depend on the platform font stack.
    if !pixel_checks_run("LUMEN_LAYOUT_REPORT") {
        return;
    }
    let mut found = Vec::new();
    for (name, _) in crate::state::scenes().iter().skip(index).step_by(SHARDS) {
        sweep_scene(name, &mut found);
    }
    let mut unique: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for (finding, context) in &found {
        // Positions vary with the window; everything else names the defect.
        let detail = match finding.category {
            "fractional" | "list-row" | "dialog-outside" => "",
            _ => finding.detail.as_str(),
        };
        let identity = format!("{}|{}|{detail}", finding.category, finding.key);
        unique
            .entry(identity)
            .or_insert_with(|| (format!("{context}; {}", finding.detail), 0))
            .1 += 1;
    }
    if let Some(dir) = lumen_common::proc::login_env::var_os("LUMEN_LAYOUT_REPORT") {
        let text: String = unique
            .iter()
            .map(|(id, (context, n))| format!("{id}\t{n}\t{context}\n"))
            .collect();
        std::fs::create_dir_all(&dir).expect("layout report directory");
        let path = std::path::Path::new(&dir).join(format!("layout-{index}.tsv"));
        std::fs::write(path, text).expect("layout report is writable");
    }
    // A report run outside macOS renders and records every scene; only a crash fails it.
    if !pixel_checks_run("LUMEN_STRICT_FIT") {
        return;
    }
    let allow = allow_list();
    let new: Vec<String> = unique
        .iter()
        .filter(|(id, _)| !allow.contains(id.as_str()) && !allow.contains(any_owner(id).as_str()))
        .map(|(id, (context, _))| format!("{id} (e.g. {context})"))
        .collect();
    assert!(
        new.is_empty(),
        "{} new layout finding(s); fix them or review them into layout_allow.txt:\n{}",
        new.len(),
        new.join("\n")
    );
}

macro_rules! layout_shards {
    ($($name:ident => $index:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                shard($index);
            }
        )*
    };
}

layout_shards!(
    layout_invariants_0 => 0,
    layout_invariants_1 => 1,
    layout_invariants_2 => 2,
    layout_invariants_3 => 3,
    layout_invariants_4 => 4,
    layout_invariants_5 => 5,
    layout_invariants_6 => 6,
    layout_invariants_7 => 7,
    layout_invariants_8 => 8,
    layout_invariants_9 => 9,
    layout_invariants_10 => 10,
    layout_invariants_11 => 11,
);
