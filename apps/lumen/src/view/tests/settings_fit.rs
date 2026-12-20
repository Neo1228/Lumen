//! Settings geometry and text-fit sweep over every pane, General sub-page, narrow sheet and open
//! select. It runs the shared fit-audit checks and adds the settings-specific ones the generic
//! audit cannot see: needless ellipses (full label fits the allocated column), text cut at a
//! container edge, control labels wider than their control, descriptions colliding with controls,
//! select/popover items cut off, and row boxes too short for wrapped Korean labels.
//!
//! Probe: `SETTINGS_FIT_QUICK=1 cargo test -p lumen settings_fit_report -- --ignored --nocapture`
//! writes `/tmp/r29/SettingsFit55-fit.md` and prints a summary.

use super::*;
use crate::state::{Density, Lang, SettingsPane};
use crate::view::tests::fit_audit::{
    audit_runtime, excerpt, intersection, owner_key_at, rect_approx, width_of,
};
use lumen_framework::Rect;
use std::collections::BTreeMap;
use std::fmt::Write as _;

const WIDTHS: &[f32] = &[700.0, 900.0, 1200.0, 1512.0];
const HEIGHT: f32 = 948.0;

struct SceneCase {
    name: &'static str,
    kind: CaseKind,
}

enum CaseKind {
    Apply(&'static str),
    Pane(SettingsPane),
}

fn cases() -> Vec<SceneCase> {
    let mut out = Vec::new();
    for pane in SettingsPane::ALL {
        let scene = match pane {
            SettingsPane::General => Some("settings"),
            SettingsPane::Appearance => Some("settings-appearance"),
            SettingsPane::Agent => Some("settings-agent"),
            SettingsPane::Bots => Some("settings-bots"),
            SettingsPane::Mcp => Some("settings-mcp"),
            SettingsPane::Plugins => Some("settings-plugins"),
            SettingsPane::Editor => Some("settings-editor"),
            SettingsPane::Terminal => Some("settings-terminal"),
            SettingsPane::Git => Some("settings-git"),
            SettingsPane::Repository => Some("settings-repository"),
            SettingsPane::Notifications => Some("settings-notifications"),
            SettingsPane::Shortcuts => Some("shortcuts"),
            SettingsPane::Mobile => Some("settings-mobile"),
            SettingsPane::Privacy => Some("settings-privacy"),
            SettingsPane::About => Some("about"),
            SettingsPane::Skills => Some("settings-skills"),
            SettingsPane::Artifacts => Some("settings-artifacts"),
            SettingsPane::QuickCommands => Some("settings-quick-commands"),
            SettingsPane::Tasks => Some("settings-tasks"),
            SettingsPane::Browser => Some("settings-browser"),
            SettingsPane::Voice => Some("settings-dictation"),
            SettingsPane::Remote => Some("settings-remote"),
            SettingsPane::Orchestration => Some("settings-orchestration"),
            SettingsPane::Sharing => Some("settings-sharing"),
            SettingsPane::Experimental => Some("settings-experimental"),
            SettingsPane::Integrations => Some("settings-integrations"),
            SettingsPane::Automations
            | SettingsPane::Projects
            | SettingsPane::Advanced
            | SettingsPane::Usage => None,
        };
        out.push(SceneCase {
            name: pane.slug(),
            kind: match scene {
                Some(scene) => CaseKind::Apply(scene),
                None => CaseKind::Pane(pane),
            },
        });
    }
    for (name, scene) in [
        ("general-workspace-folder", "settings-folder"),
        ("general-worktrees", "settings-worktrees"),
        ("general-open-in", "settings-open-in"),
        ("general-editor-diffs", "settings-editor-diffs"),
        ("narrow-sheet", "settings-narrow-nav"),
        ("select-general-language", "settings-select"),
        ("select-appearance-theme", "light-settings-select"),
        ("search-results", "settings-search"),
    ] {
        out.push(SceneCase {
            name,
            kind: CaseKind::Apply(scene),
        });
    }
    out
}

#[derive(Clone, Debug)]
struct Finding {
    category: &'static str,
    key: String,
    detail: String,
    /// Kept for `Debug` output when a finding is reported.
    #[allow(dead_code)]
    at: Rect,
}

impl Finding {
    fn identity(&self) -> String {
        format!("{}|{}|{}", self.category, self.key, self.detail)
    }
}

#[derive(Clone, Debug)]
struct TNode {
    rect: Rect,
    parent: Option<usize>,
    key: Option<String>,
    role: Option<String>,
    label: Option<String>,
    is_text: bool,
}

fn parse_rect(line: &str) -> Option<Rect> {
    let start = line.rfind('[')?;
    let end = line.rfind(']')?;
    if end <= start {
        return None;
    }
    let mut parts = line[start + 1..end].split_whitespace();
    let mut pos = parts.next()?.split(',');
    let x: f32 = pos.next()?.parse().ok()?;
    let y: f32 = pos.next()?.parse().ok()?;
    let mut size = parts.next()?.split('x');
    let w: f32 = size.next()?.parse().ok()?;
    let h: f32 = size.next()?.parse().ok()?;
    Some(Rect::new(x, y, w, h))
}

fn unescape_debug(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn parse_attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(" {name}=");
    let at = line.find(&needle)? + needle.len();
    let rest = &line[at..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let mut escaped = false;
        for (idx, ch) in stripped.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => return Some(&stripped[..idx]),
                _ => {}
            }
        }
        None
    } else {
        Some(rest.split_whitespace().next().unwrap_or(""))
    }
}

fn parse_tree(tree: &str) -> Vec<TNode> {
    let mut nodes: Vec<TNode> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for line in tree.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let depth = indent / 2;
        let rest = line.trim_start();
        let Some(rect) = parse_rect(rest) else {
            continue;
        };
        while stack.len() > depth {
            stack.pop();
        }
        let parent = stack.last().copied();
        let is_text = rest.starts_with("Text ");
        let label = parse_attr(rest, "label").map(unescape_debug);
        let key = parse_attr(rest, "key").map(str::to_owned);
        let role = parse_attr(rest, "role").map(str::to_owned);
        let idx = nodes.len();
        nodes.push(TNode {
            rect,
            parent,
            key,
            role,
            label,
            is_text,
        });
        stack.push(idx);
    }
    nodes
}

fn ancestor_has(nodes: &[TNode], mut idx: Option<usize>, target: usize) -> bool {
    while let Some(node) = idx {
        if node == target {
            return true;
        }
        idx = nodes[node].parent;
    }
    false
}

fn overlay_of(nodes: &[TNode], mut idx: Option<usize>) -> Option<String> {
    while let Some(i) = idx {
        if let Some(key) = nodes[i].key.as_deref() {
            if key == "settings.sheet" {
                return Some("sheet".to_owned());
            }
            if key == "settings.status" {
                return Some("status".to_owned());
            }
            if key.starts_with("settings.select.") && key.ends_with(".group") {
                return Some(key.to_owned());
            }
            if key.contains(".scrim") {
                return Some("scrim".to_owned());
            }
        }
        idx = nodes[i].parent;
    }
    None
}

fn audit_settings(runtime: &Runtime<State>, out: &mut Vec<Finding>) {
    let scene = runtime.scene();
    let tree = runtime.tree_text();
    let nodes = parse_tree(tree);
    let hits = &scene.hits;
    let hit_nodes: Vec<Option<usize>> = hits
        .iter()
        .map(|hit| {
            let key = hit.key.as_deref()?;
            nodes
                .iter()
                .position(|node| {
                    node.key.as_deref() == Some(key) && rect_approx(node.rect, hit.shape)
                })
                .or_else(|| {
                    nodes
                        .iter()
                        .position(|node| node.key.as_deref() == Some(key))
                })
        })
        .collect();
    let is_control_hit = |hi: usize| -> bool {
        let hit = &hits[hi];
        matches!(
            hit.role.as_deref(),
            Some("button" | "switch" | "option" | "radio" | "checkbox" | "combobox" | "tab")
        ) || hit
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("settings.select."))
    };
    let (win_w, win_h) = runtime.size();
    let window = Rect::new(0.0, 0.0, win_w, win_h);

    // Match scene texts to tree Text nodes in traversal order.
    let text_nodes: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.is_text)
        .map(|(idx, _)| idx)
        .collect();
    let aligned = text_nodes.len() == scene.texts.len()
        && text_nodes
            .iter()
            .zip(scene.texts.iter())
            .all(|(idx, text)| rect_approx(nodes[*idx].rect, text.rect));

    let mut push = |category: &'static str, key: &str, detail: String, at: Rect| {
        out.push(Finding {
            category,
            key: key.to_owned(),
            detail,
            at,
        });
    };
    if !aligned {
        push(
            "detector-mismatch",
            "detector",
            format!(
                "scene texts {} tree texts {}",
                scene.texts.len(),
                text_nodes.len()
            ),
            Rect::new(0.0, 0.0, 1.0, 1.0),
        );
    }

    for (ti, text) in scene.texts.iter().enumerate() {
        if text.content.trim().is_empty() || text.size <= 0.0 {
            continue;
        }
        let key = owner_key_at(text.rect, text.layer, hits);
        let node_idx = if aligned { text_nodes[ti] } else { usize::MAX };
        let node = (node_idx != usize::MAX).then(|| &nodes[node_idx]);
        let family = text.family.as_deref();
        let shaped_w = text
            .content
            .split('\n')
            .map(|line| width_of(line, text.size, text.mono, text.weight, family))
            .fold(0.0f32, f32::max);
        let visible = text.clip.map_or(text.rect, |clip| {
            intersection(text.rect, clip).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
        });

        // (1) Ellipsis where the full text fits the allocated column.
        if let Some(prefix) = text.content.strip_suffix('…')
            && !prefix.trim().is_empty()
            && let Some(node) = node
        {
            let owner = nodes
                .iter()
                .find(|n| n.key.as_deref() == Some(key.as_str()));
            let label = owner.and_then(|n| n.label.as_deref());
            if let Some(label) = label
                && label != text.content
                && label.starts_with(prefix.trim_end())
            {
                let full_w = width_of(label, text.size, text.mono, text.weight, family);
                // Width the text column could use: the nearest non-control ancestor that is wider.
                let mut avail = text.rect.w;
                let mut anc = node.parent;
                let mut inside_control = false;
                while let Some(ai) = anc {
                    let a = &nodes[ai];
                    if matches!(
                        a.role.as_deref(),
                        Some(
                            "button"
                                | "switch"
                                | "option"
                                | "radio"
                                | "checkbox"
                                | "combobox"
                                | "tab"
                        )
                    ) || a
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("settings.select."))
                    {
                        inside_control = true;
                        break;
                    }
                    if a.rect.w > avail + 0.5 && a.rect.w <= win_w {
                        avail = a.rect.w;
                        break;
                    }
                    anc = a.parent;
                }
                if !inside_control && full_w <= avail + 0.5 {
                    push(
                        "ellipsis-fits",
                        &key,
                        format!(
                            "full {:.0} fits {:.0} box {:.0} '{}'",
                            full_w,
                            avail,
                            text.rect.w,
                            excerpt(label)
                        ),
                        text.rect,
                    );
                }
            }
            if text.rect.w - shaped_w >= 10.0 && visible.w > 0.0 {
                push(
                    "ellipsis-room",
                    &key,
                    format!(
                        "size {:?} room {:.0} box {:.0} '{}'",
                        text.size,
                        text.rect.w - shaped_w,
                        text.rect.w,
                        excerpt(&text.content)
                    ),
                    text.rect,
                );
            }
        }

        // (2) Glyph cut at container edge: text wider/taller than its tree parent.
        if let Some(node) = node
            && let Some(pi) = node.parent
        {
            let parent = &nodes[pi];
            if !parent.is_text
                && (node.rect.x < parent.rect.x - 1.0
                    || node.rect.x + node.rect.w > parent.rect.x + parent.rect.w + 1.0
                    || node.rect.y < parent.rect.y - 1.0
                    || node.rect.y + node.rect.h > parent.rect.y + parent.rect.h + 1.0)
            {
                push(
                    "glyph-edge",
                    &key,
                    format!(
                        "text {:.0},{:.0} {:.0}x{:.0} outside parent {:.0},{:.0} {:.0}x{:.0} '{}'",
                        text.rect.x,
                        text.rect.y,
                        text.rect.w,
                        text.rect.h,
                        parent.rect.x,
                        parent.rect.y,
                        parent.rect.w,
                        parent.rect.h,
                        excerpt(&text.content)
                    ),
                    text.rect,
                );
            }
        }
        // A card clips its children: text outside the card box is cut at the border.
        if let Some(node) = node {
            let mut anc = node.parent;
            while let Some(ai) = anc {
                let a = &nodes[ai];
                if let Some(key_a) = a.key.as_deref()
                    && key_a.contains("settings.card.")
                    && (text.rect.x < a.rect.x - 1.0
                        || text.rect.x + text.rect.w > a.rect.x + a.rect.w + 1.0
                        || text.rect.y < a.rect.y - 1.0
                        || text.rect.y + text.rect.h > a.rect.y + a.rect.h + 1.0)
                {
                    push(
                        "card-clip",
                        &key,
                        format!(
                            "text {:.0},{:.0} {:.0}x{:.0} outside {} {:.0},{:.0} {:.0}x{:.0} '{}'",
                            text.rect.x,
                            text.rect.y,
                            text.rect.w,
                            text.rect.h,
                            key_a,
                            a.rect.x,
                            a.rect.y,
                            a.rect.w,
                            a.rect.h,
                            excerpt(&text.content)
                        ),
                        text.rect,
                    );
                    break;
                }
                anc = a.parent;
            }
        }
        if let Some(clip) = text.clip {
            let visible_w = intersection(text.rect, clip).map_or(0.0, |r| r.w);
            if !text.wrap
                && !text.ellipsis
                && !text.content.ends_with('…')
                && shaped_w > visible_w + 1.0
                && clip.w + 1.0 < text.rect.w
            {
                push(
                    "glyph-clip",
                    &key,
                    format!(
                        "clip {:.0} of {:.0} shaped {:.0} '{}'",
                        visible_w,
                        text.rect.w,
                        shaped_w,
                        excerpt(&text.content)
                    ),
                    text.rect,
                );
            }
        }

        // (3) Control label wider than its control box.
        let text_overlay = node.and_then(|_| overlay_of(&nodes, Some(node_idx)));
        for (hi, hit) in hits.iter().enumerate() {
            if hit.key.as_deref() == Some(key.as_str()) && is_control_hit(hi) {
                let hit_overlay =
                    hit_nodes[hi].and_then(|hi_node| overlay_of(&nodes, Some(hi_node)));
                if hit_overlay != text_overlay {
                    continue;
                }
                let outer = hit.shape;
                if text.content.ends_with('…')
                    && !key.starts_with("settings.select.")
                    && let (Some(node), Some(hit_node)) = (node, hit_nodes[hi])
                    && node.parent == Some(hit_node)
                    && let Some(label) = hit.label.as_deref()
                    && let Some(prefix) = text.content.strip_suffix('…')
                    && label != text.content
                    && label.starts_with(prefix.trim_end())
                {
                    let full_w = width_of(label, text.size, text.mono, text.weight, family);
                    let centered = ((text.rect.x - outer.x)
                        - (outer.x + outer.w - (text.rect.x + text.rect.w)))
                        .abs()
                        <= 1.0;
                    if centered && full_w <= outer.w - 16.0 + 0.5 {
                        push(
                            "ellipsis-fits-control",
                            &key,
                            format!(
                                "full {:.0} fits {:.0} control '{}'",
                                full_w,
                                outer.w,
                                excerpt(label)
                            ),
                            text.rect,
                        );
                    }
                    if centered && full_w + 16.0 > outer.w + 0.5 {
                        push(
                            "control-label-cut",
                            &key,
                            format!(
                                "full {:.0} plus padding vs control {:.0} '{}'",
                                full_w,
                                outer.w,
                                excerpt(label)
                            ),
                            text.rect,
                        );
                    }
                }
                if text.rect.x < outer.x - 1.0
                    || text.rect.x + text.rect.w > outer.x + outer.w + 1.0
                    || text.rect.y < outer.y - 1.0
                    || text.rect.y + text.rect.h > outer.y + outer.h + 1.0
                {
                    push(
                        "control-label-overflow",
                        &key,
                        format!(
                            "text {:.0}x{:.0} vs control {:.0}x{:.0} '{}'",
                            text.rect.w,
                            text.rect.h,
                            outer.w,
                            outer.h,
                            excerpt(&text.content)
                        ),
                        text.rect,
                    );
                }
            }
        }

        // (4) Text colliding with an unrelated control.
        for (hi, hit) in hits.iter().enumerate() {
            if !is_control_hit(hi) {
                continue;
            }
            let hk = hit.key.as_deref().unwrap_or("");
            if hk == key || hk.contains(".scrim") {
                continue;
            }
            let text_overlay = node.and_then(|_| overlay_of(&nodes, Some(node_idx)));
            let hit_overlay = hit_nodes[hi].and_then(|hi_node| overlay_of(&nodes, Some(hi_node)));
            if text_overlay != hit_overlay {
                continue;
            }
            if let Some(other_node) = node
                && let Some(hit_node) = hit_nodes[hi]
                && ancestor_has(&nodes, other_node.parent, hit_node)
            {
                continue;
            }
            let hv = hit.clip.map_or(hit.rect, |clip| {
                intersection(hit.rect, clip).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
            });
            if let Some(overlap) = intersection(visible, hv)
                && overlap.w > 1.5
                && overlap.h > 1.5
                && hit.layer <= text.layer
            {
                push(
                    "description-collides-control",
                    &key,
                    format!(
                        "overlap {:.0}x{:.0} with {} '{}'",
                        overlap.w,
                        overlap.h,
                        hk,
                        excerpt(&text.content)
                    ),
                    overlap,
                );
                break;
            }
        }

        // (5) Select / popover item labels cut off or outside their panel.
        let is_select_trigger_or_item =
            key.starts_with("settings.select.") && !key["settings.select.".len()..].contains('.');
        if let Some(owner) = hits.iter().find(|hit| {
            hit.key.as_deref() == Some(key.as_str()) && hit.role.as_deref() == Some("option")
        }) && text.content.ends_with('…')
            && let Some(label) = owner.label.as_deref()
            && label != text.content
        {
            let full_w = width_of(label, text.size, text.mono, text.weight, family);
            if full_w <= text.rect.w + 0.5 {
                push(
                    "select-item-cut",
                    &key,
                    format!(
                        "label {:.0} fits {:.0} '{}'",
                        full_w,
                        text.rect.w,
                        excerpt(label)
                    ),
                    text.rect,
                );
            }
        }
        let _ = is_select_trigger_or_item;
    }

    // (6) Overlay/select panel containment and clipped items.
    for (ni, node) in nodes.iter().enumerate() {
        let Some(key) = node.key.as_deref() else {
            continue;
        };
        if key.starts_with("settings.select.") && key.ends_with(".group") {
            if !fit_audit_inside(node.rect, window, 1.0) {
                push(
                    "select-panel-outside-window",
                    key,
                    format!(
                        "panel {:.0},{:.0} {:.0}x{:.0}",
                        node.rect.x, node.rect.y, node.rect.w, node.rect.h
                    ),
                    node.rect,
                );
            }
            // Options inside this panel must lie inside it.
            for desc in nodes.iter() {
                if desc.parent != Some(ni) && !ancestor_has(&nodes, desc.parent, ni) {
                    continue;
                }
                if desc.is_text || desc.rect.w < 1.0 {
                    continue;
                }
                if !fit_audit_inside(desc.rect, node.rect, 1.0) && desc.rect.h > 1.0 {
                    push(
                        "select-item-outside-panel",
                        key,
                        format!(
                            "item {:.0},{:.0} {:.0}x{:.0} outside panel",
                            desc.rect.x, desc.rect.y, desc.rect.w, desc.rect.h
                        ),
                        desc.rect,
                    );
                }
            }
        }
    }

    // (7) Settings row heights: descendant text outside the row box, or overlapping text.
    for (ni, node) in nodes.iter().enumerate() {
        let Some(key) = node.key.as_deref() else {
            continue;
        };
        if !(key.starts_with("settings.row.") || key.contains(".row.")) || node.is_text {
            continue;
        }
        let row_rect = node.rect;
        for (ti, tnode) in nodes.iter().enumerate() {
            if !tnode.is_text || !ancestor_has(&nodes, tnode.parent, ni) {
                continue;
            }
            if tnode.rect.x < row_rect.x - 1.0
                || tnode.rect.x + tnode.rect.w > row_rect.x + row_rect.w + 1.0
                || tnode.rect.y < row_rect.y - 1.0
                || tnode.rect.y + tnode.rect.h > row_rect.y + row_rect.h + 1.0
            {
                let content = scene
                    .texts
                    .get(ti.min(scene.texts.len().saturating_sub(1)))
                    .map(|t| t.content.clone())
                    .unwrap_or_default();
                // Only report the first text outside this row to avoid noise per line.
                push(
                    "row-height",
                    key,
                    format!(
                        "text {:.0}..{:.0} outside row {:.0}..{:.0} '{}'",
                        tnode.rect.y,
                        tnode.rect.y + tnode.rect.h,
                        row_rect.y,
                        row_rect.y + row_rect.h,
                        excerpt(&content)
                    ),
                    tnode.rect,
                );
                break;
            }
        }
    }

    // (8) Overlapping text runs on the same layer (wrapped label running into its neighbour).
    let mut visible_texts: Vec<(usize, Rect)> = Vec::new();
    for (ti, text) in scene.texts.iter().enumerate() {
        if text.content.trim().is_empty() {
            continue;
        }
        let Some(vis) = text
            .clip
            .map_or(Some(text.rect), |clip| intersection(text.rect, clip))
        else {
            continue;
        };
        if vis.w < 1.0 || vis.h < 1.0 {
            continue;
        }
        visible_texts.push((ti, vis));
    }
    for a in 0..visible_texts.len() {
        for b in (a + 1)..visible_texts.len() {
            let (ai, ar) = visible_texts[a];
            let (bi, br) = visible_texts[b];
            if scene.texts[ai].layer != scene.texts[bi].layer {
                continue;
            }
            let node_a = (aligned && ai < text_nodes.len()).then(|| text_nodes[ai]);
            let node_b = (aligned && bi < text_nodes.len()).then(|| text_nodes[bi]);
            let overlay_a = overlay_of(&nodes, node_a.and_then(|idx| nodes[idx].parent));
            let overlay_b = overlay_of(&nodes, node_b.and_then(|idx| nodes[idx].parent));
            if overlay_a != overlay_b {
                continue;
            }
            if scene.texts[ai].content.starts_with("Density: ")
                || scene.texts[bi].content.starts_with("Density: ")
                || scene.texts[ai].content.starts_with("밀도: ")
                || scene.texts[bi].content.starts_with("밀도: ")
            {
                continue;
            }
            let Some(overlap) = intersection(ar, br) else {
                continue;
            };
            if overlap.w > 2.0 && overlap.h > 2.0 {
                let key = owner_key_at(scene.texts[ai].rect, scene.texts[ai].layer, hits);
                push(
                    "text-overlap",
                    &key,
                    format!(
                        "overlap {:.0}x{:.0} '{}' / '{}'",
                        overlap.w,
                        overlap.h,
                        excerpt(&scene.texts[ai].content),
                        excerpt(&scene.texts[bi].content)
                    ),
                    overlap,
                );
            }
        }
    }
}

fn fit_audit_inside(inner: Rect, outer: Rect, tol: f32) -> bool {
    inner.x >= outer.x - tol
        && inner.y >= outer.y - tol
        && inner.x + inner.w <= outer.x + outer.w + tol
        && inner.y + inner.h <= outer.y + outer.h + tol
}

fn sweep_case(case: &SceneCase, quick: bool) -> Vec<(Finding, String)> {
    let dir = temp_dir("settings-fit");
    let mut state = State::new_with_data_dir(dir.join("data"));
    match case.kind {
        CaseKind::Apply(scene) => {
            if !state.apply_scene(scene) {
                return Vec::new();
            }
        }
        CaseKind::Pane(pane) => state.show_settings_pane(pane),
    }
    let widths: &[f32] = if quick {
        &[700.0, 1200.0, 1512.0]
    } else {
        WIDTHS
    };
    state.handle_resize(widths[0], HEIGHT);
    let mut runtime = Runtime::new(state, view, (widths[0], HEIGHT), Env::default());
    let mut out = Vec::new();
    let mut last_lang: Option<bool> = None;
    let mut last_density: Option<bool> = None;
    for dark in [true, false] {
        *runtime.state_mut_clean().raw().theme_dark = dark;
        for ko in [false, true] {
            if last_lang != Some(ko) {
                runtime
                    .state_mut()
                    .set_language(if ko { Lang::Ko } else { Lang::En });
                last_lang = Some(ko);
            }
            for compact in [false, true] {
                if last_density != Some(compact) {
                    runtime.state_mut().set_density(if compact {
                        Density::Compact
                    } else {
                        Density::Comfortable
                    });
                    last_density = Some(compact);
                }
                for &width in widths {
                    runtime.state_mut().handle_resize(width, HEIGHT);
                    runtime.resize(width, HEIGHT);
                    runtime.mark_dirty();
                    runtime.frame(0.0);
                    let context = format!(
                        "{} theme={} lang={} width={} density={}",
                        case.name,
                        if dark { "dark" } else { "light" },
                        if ko { "ko" } else { "en" },
                        width as u32,
                        if compact { "compact" } else { "normal" }
                    );
                    let mut findings = Vec::new();
                    let mut generic = Vec::new();
                    audit_runtime(&runtime, case.name, &context, &mut generic);
                    // Keep only settings-owned generic findings; the allow-list stays empty.
                    for finding in generic {
                        if finding.file.starts_with("view/settings") {
                            findings.push(Finding {
                                category: "fit-audit",
                                key: finding.key.clone(),
                                detail: format!("{} {}", finding.category, finding.detail),
                                at: finding.at,
                            });
                        }
                    }
                    audit_settings(&runtime, &mut findings);
                    for finding in findings {
                        out.push((finding, context.clone()));
                    }
                }
            }
        }
    }
    out
}

struct Aggregate {
    finding: Finding,
    count: usize,
    contexts: std::collections::BTreeSet<String>,
}

fn sweep_cases(cases: &[SceneCase], quick: bool) -> BTreeMap<String, Aggregate> {
    let mut agg: BTreeMap<String, Aggregate> = BTreeMap::new();
    for case in cases {
        for (finding, context) in sweep_case(case, quick) {
            let id = finding.identity();
            let entry = agg.entry(id).or_insert_with(|| Aggregate {
                finding,
                count: 0,
                contexts: std::collections::BTreeSet::new(),
            });
            entry.count += 1;
            if entry.contexts.len() < 3 {
                entry.contexts.insert(context);
            }
        }
    }
    agg
}

fn chunk_assert(start: usize, end: usize) {
    let all = cases();
    let end = end.min(all.len());
    let slice = &all[start.min(end)..end];
    assert!(!slice.is_empty(), "empty settings fit chunk {start}..{end}");
    let agg = sweep_cases(slice, false);
    let mut lines: Vec<String> = agg
        .iter()
        .map(|(id, entry)| {
            let context = entry.contexts.iter().next().cloned().unwrap_or_default();
            format!("{id} x{} (e.g. {context})", entry.count)
        })
        .collect();
    lines.sort();
    assert!(
        lines.is_empty(),
        "{} settings fit finding(s):\n{}",
        lines.len(),
        lines.join("\n")
    );
}

#[test]
fn settings_fit_chunk_000_006() {
    chunk_assert(0, 6);
}

#[test]
fn settings_fit_chunk_006_012() {
    chunk_assert(6, 12);
}

#[test]
fn settings_fit_chunk_012_018() {
    chunk_assert(12, 18);
}

#[test]
fn settings_fit_chunk_018_024() {
    chunk_assert(18, 24);
}

#[test]
fn settings_fit_chunk_024_030() {
    chunk_assert(24, 30);
}

#[test]
fn settings_fit_chunk_030_036() {
    chunk_assert(30, 36);
}

#[test]
fn settings_fit_chunk_036_tail() {
    chunk_assert(36, usize::MAX);
}

#[test]
fn settings_fit_chunks_cover_every_scene() {
    // 30 panes + 4 General sub-pages + narrow sheet + language select + theme select + search
    assert_eq!(cases().len(), 38);
}

#[test]
#[ignore = "slow settings fit report"]
fn settings_fit_report() {
    let quick = std::env::var_os("SETTINGS_FIT_QUICK").is_some();
    let filter = std::env::var("SETTINGS_FIT_SCENE").ok();
    let mut cases = cases();
    if let Some(filter) = &filter {
        cases.retain(|case| case.name.contains(filter.as_str()));
    }
    let agg = sweep_cases(&cases, quick);
    let mut report = String::new();
    let _ = writeln!(
        report,
        "# Settings fit ({} scenes, quick={quick})\n",
        cases.len()
    );
    let mut by_cat: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in agg.values() {
        *by_cat.entry(entry.finding.category).or_default() += 1;
    }
    let _ = writeln!(report, "Categories: {by_cat:?}\n");
    for (id, entry) in &agg {
        let context = entry.contexts.iter().next().cloned().unwrap_or_default();
        let line = format!(
            "- `{}` x{} — {} (e.g. {})",
            id, entry.count, entry.finding.detail, context
        );
        let _ = writeln!(report, "{line}");
        println!("{line}");
    }
    if let Ok(dir) = std::env::var("SETTINGS_FIT_OUT") {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(format!("{dir}/SettingsFit55-fit.md"), &report);
    }
    assert!(
        agg.is_empty(),
        "{} settings fit finding(s); see report",
        agg.len()
    );
}
