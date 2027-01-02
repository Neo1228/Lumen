//! Automated geometry, text-fit and token-conformance sweep over every headless scene.
//!
//! The sweep renders each scene as dark English and light Korean (the icon rules also as light
//! English and dark Korean), two desktop
//! widths, walks the presented scene and reports:
//!
//! * text whose shaped width or height exceeds its box (overflow, height deficit, clipped runs and
//!   ellipsised runs flagged with `Ellipsis` on the node),
//! * boxes, icons and images partly outside their owner card or the window,
//! * pressable icon targets smaller than 24×24,
//! * rects and bordered boxes off the half-pixel grid (integer physical pixels at 1× and 2×),
//! * odd inset steps that leave the 4/8 px spacing scale,
//! * icons, circles, images and same-family sibling cards whose aspect ratios disagree,
//! * single-line and wrapped line-height ratios outside 1.3–1.7,
//! * font sizes outside the type scale.
//!
//! `fit_allow.txt` holds the reviewed allow-list; a new unallowed finding
//! identity fails the shard test.
//! Stacked drop-shadow layers (translucent black, rounded, borderless) sit outside their panel on
//! fractional offsets by design, so the grid and card-bounds checks skip them.

use super::*;
use crate::state::Lang;
use lumen_framework::{FontWeight, HitTarget, Rect};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Font sizes accepted by the interface type scale.
const TYPE_SCALE: &[f32] = &[11.0, 12.0, 13.0, 14.0, 18.0, 24.0];

/// Inset values that sit off the 4/8 px rhythm when they appear as a direct parent-to-child step.
const ODD_INSETS: &[f32] = &[
    7.0, 9.0, 11.0, 13.0, 15.0, 17.0, 19.0, 21.0, 23.0, 25.0, 27.0, 29.0,
];

const WIDTHS: &[f32] = &[700.0, 1512.0];

/// Matrix widths, overridable for quick narrow sweeps: LUMEN_FIT_WIDTHS=480,700,960.
fn widths() -> Vec<f32> {
    lumen_common::proc::login_env::var("LUMEN_FIT_WIDTHS")
        .ok()
        .map(|v| {
            v.split(',')
                .filter_map(|x| x.trim().parse::<f32>().ok())
                .collect()
        })
        .filter(|w: &Vec<f32>| !w.is_empty())
        .unwrap_or_else(|| WIDTHS.to_vec())
}
const HEIGHT: f32 = 948.0;

#[derive(Clone, Debug)]
pub(super) struct Finding {
    pub(super) category: &'static str,
    pub(super) file: &'static str,
    pub(super) key: String,
    pub(super) detail: String,
    /// Box the finding is about, for the single-cell probe.
    pub(super) at: Rect,
}

impl Finding {
    /// Stable allow-list identity, independent of appearance, language and width.
    pub(super) fn identity(&self) -> String {
        let detail = match self.category {
            "off-pixel" => "grid".to_owned(),
            "odd-inset" => self
                .detail
                .split_once('=')
                .map(|(side, _)| side.to_owned())
                .unwrap_or_default(),
            "sibling-aspect" => "aspect".to_owned(),
            "line-height" | "text-height" | "font-size" => self
                .detail
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" "),
            _ => self.detail.clone(),
        };
        format!(
            "{}|{}|{}|{}",
            self.category,
            self.file,
            stable_key(&self.key),
            detail
        )
    }
}

/// A key with generated ids (session ids, content hashes) and row indexes replaced by `#`, so an
/// identity is neither unstable between runs nor repeated for every row of a list.
fn stable_key(key: &str) -> String {
    key.split('.')
        .map(|part| {
            let digits = part.chars().filter(char::is_ascii_digit).count();
            let generated =
                (part.len() >= 8 && digits >= 6) || (!part.is_empty() && digits == part.len());
            if generated { "#" } else { part }
        })
        .collect::<Vec<_>>()
        .join(".")
}

pub(super) fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.75
}

/// A stacked drop-shadow layer: translucent black, rounded, borderless. Its spread layers sit
/// outside the panel by design and on fractional offsets, so the grid and card-bounds checks skip them.
pub(super) fn is_drop_shadow(rect: &lumen_framework::RectPrimitive) -> bool {
    rect.fill.r == 0
        && rect.fill.g == 0
        && rect.fill.b == 0
        && rect.fill.a > 0
        && rect.fill.a <= 140
        && rect.border_width == 0.0
        && rect.radius > 0.0
}

pub(super) fn rect_approx(a: Rect, b: Rect) -> bool {
    approx(a.x, b.x) && approx(a.y, b.y) && approx(a.w, b.w) && approx(a.h, b.h)
}

pub(super) fn contains_point(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h
}

/// Whether `inner` lies inside `outer` with at most `tol` px overhang on each edge.
pub(super) fn inside(inner: Rect, outer: Rect, tol: f32) -> bool {
    inner.x >= outer.x - tol
        && inner.y >= outer.y - tol
        && inner.x + inner.w <= outer.x + outer.w + tol
        && inner.y + inner.h <= outer.y + outer.h + tol
}

pub(super) fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    (x1 > x0 && y1 > y0).then_some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

pub(super) fn half_grid(value: f32) -> bool {
    let doubled = value * 2.0;
    (doubled - doubled.round()).abs() <= 0.02
}

pub(super) fn width_of(
    text: &str,
    size: f32,
    mono: bool,
    weight: FontWeight,
    family: Option<&str>,
) -> f32 {
    match family {
        Some(family) => {
            let bold = matches!(
                weight,
                FontWeight::Medium | FontWeight::SemiBold | FontWeight::Bold
            );
            lumen_framework::render::measure_text_in_family(text, size, mono, bold, family)
        }
        None => lumen_framework::render::measure_text_weight(text, size, mono, weight),
    }
}

/// Greedy line count for a wrapped run, matching the renderer's line-height rule.
pub(super) fn wrapped_lines(
    text: &str,
    width: f32,
    size: f32,
    mono: bool,
    weight: FontWeight,
    family: Option<&str>,
) -> (usize, f32) {
    let width = width.max(1.0);
    let mut lines = 0usize;
    let mut widest_token = 0.0f32;
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines += 1;
            continue;
        }
        let mut used = 0.0f32;
        lines += 1;
        for word in paragraph.split_whitespace() {
            let word_w = width_of(word, size, mono, weight, family);
            widest_token = widest_token.max(word_w);
            let space = if used > 0.0 {
                width_of(" ", size, mono, weight, family)
            } else {
                0.0
            };
            if used > 0.0 && used + space + word_w > width {
                lines += 1;
                used = word_w;
            } else {
                used += space + word_w;
            }
            // A token wider than the line breaks by character inside the renderer.
            if used > width && word_w > width {
                let mut fit = 0.0f32;
                let mut rest = 0.0f32;
                let mut split = 0usize;
                for (idx, ch) in word.char_indices() {
                    let mut ch_buf = [0u8; 4];
                    let s = ch.encode_utf8(&mut ch_buf);
                    let w = width_of(s, size, mono, weight, family);
                    if fit + w > width && split > 0 {
                        rest = word[idx..].chars().count() as f32;
                        break;
                    }
                    fit += w;
                    split = idx + 1;
                }
                if rest > 0.0 {
                    lines += 1;
                    used = width_of(&word[split.min(word.len())..], size, mono, weight, family);
                }
            }
        }
    }
    (lines.max(1), widest_token)
}

pub(super) fn excerpt(text: &str) -> String {
    let clean: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(40)
        .collect();
    if clean.is_empty() {
        "(blank)".to_owned()
    } else {
        clean
    }
}

/// Innermost keyed target whose shape or clipped rect covers `rect`'s centre.
pub(super) fn owner_key(rect: Rect, hits: &[HitTarget]) -> String {
    owner_key_at(rect, u8::MAX, hits)
}

/// `owner_key` for a primitive painted on `layer`: an overlay above it (scrim, dialog) never
/// owns what it covers.
pub(super) fn owner_key_at(rect: Rect, layer: u8, hits: &[HitTarget]) -> String {
    if let Some(key) = contained_owner(rect, layer, hits) {
        return key;
    }
    // Overlapping without covering the centre: pick the largest overlap.
    let mut best_overlap = 0.0f32;
    let mut best_key = "unkeyed".to_owned();
    for hit in hits {
        let Some(key) = hit.key.as_deref() else {
            continue;
        };
        if hit.layer > layer {
            continue;
        }
        if let Some(overlap) = intersection(rect, hit.rect) {
            let area = overlap.w * overlap.h;
            if area > best_overlap {
                best_overlap = area;
                best_key = key.to_owned();
            }
        }
    }
    best_key
}

/// Innermost keyed target that is, or contains the centre of, `rect`.
pub(super) fn contained_owner(rect: Rect, layer: u8, hits: &[HitTarget]) -> Option<String> {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    if let Some(hit) = hits.iter().rev().find(|hit| {
        hit.layer <= layer
            && hit.key.is_some()
            && (rect_approx(hit.shape, rect) || rect_approx(hit.rect, rect))
    }) {
        return Some(hit.key.clone().unwrap_or_default().to_string());
    }
    let mut best: Option<(u8, f32, String)> = None;
    for hit in hits {
        let Some(key) = hit.key.as_deref() else {
            continue;
        };
        if hit.layer > layer {
            continue;
        }
        // `rect` is the shape after ancestor clips: a scrolled-out part of a list is not an owner.
        if contains_point(hit.rect, cx, cy) {
            let area = hit.shape.w * hit.shape.h;
            let better = match &best {
                None => true,
                Some((best_layer, best_area, _)) => {
                    hit.layer > *best_layer || (hit.layer == *best_layer && area < *best_area)
                }
            };
            if better {
                best = Some((hit.layer, area, key.to_owned()));
            }
        }
    }
    best.map(|(_, _, key)| key)
}

/// Map a key prefix to the view module that owns the element.
fn file_for(key: &str) -> &'static str {
    let k = key.trim_start_matches('|');
    let first = k.split(['.', '|', '/']).next().unwrap_or("");
    match first {
        "settings" => "view/settings/**",
        "chat" | "msg" => "view/chat/**",
        "titlebar" | "nav" => "view/shell/rail.rs",
        "appmenu" => "view/app_menu.rs",
        "ctrl" => "view/composer.rs",
        "newws" | "cleanup" | "ports" | "board" | "addrepo" | "setup" => "view/shell/dialogs.rs",
        "table" => "view/inspector/viewer_table.rs",
        "viewline" => "view/inspector/viewer.rs",
        "worker" => "view/worker.rs",
        "dock" => "view/shell/panes.rs",
        "history" => "view/history.rs",
        "inbox" => "view/inbox.rs",
        "page" => "view/pages.rs",
        "composer" => "view/composer.rs",
        "approval" => "view/approval.rs",
        "onboarding" => "view/onboarding.rs",
        "about" => "view/about_dialog.rs",
        "toast" | "toasts" => "view/toasts.rs",
        "context" => "view/context_menu.rs",
        "picker" | "quick" | "jump" | "slash" | "command" => "view/pickers/**",
        "scm" | "diff" | "conflict" | "source" | "git" => "view/inspector/source_control*.rs",
        "viewer" | "editor" | "lsp" | "debug" => "view/inspector/viewer*.rs",
        "files" | "file" | "tree" | "search" => "view/inspector/files.rs",
        "inspector"
            if key.starts_with("inspector.header.") || key.starts_with("inspector.wide") =>
        {
            "view/shell/header.rs"
        }
        "inspector" | "notes" | "outline" => "view/inspector/**",
        "tab" | "tabs" | "shell" | "status" | "rail" | "header" | "sidebar" | "workspace"
        | "workspaces" | "window" | "menu" | "menubar" => "view/shell/**",
        "stats" | "artifacts" | "skills" | "pages" => "view/pages.rs",
        "browser" => "view/browser.rs",
        "terminal" | "term" => "view/terminal.rs",
        "forge" | "checks" | "pull" | "pr" => "view/forge_pages.rs",
        "agents" => "view/agents_catalog.rs",
        "widget" | "section" | "scroll" => "view/widgets/mod.rs",
        _ => "view/other.rs",
    }
}

fn normalize_family(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut last_digit = false;
    for ch in key.chars() {
        if ch.is_ascii_digit() {
            if !last_digit {
                out.push('#');
            }
            last_digit = true;
        } else {
            last_digit = false;
            out.push(ch);
        }
    }
    out
}

/// Audit one rendered scene. `context` labels the matrix cell for the report.
pub(super) fn audit_runtime(
    runtime: &Runtime<State>,
    scene_name: &str,
    context: &str,
    out: &mut Vec<Finding>,
) {
    let scene = runtime.scene();
    let hits = &scene.hits;
    let (win_w, win_h) = runtime.size();
    let window = Rect::new(0.0, 0.0, win_w, win_h);
    let at = std::cell::Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0));
    let mut push = |category: &'static str, key: &str, detail: String| {
        out.push(Finding {
            category,
            file: file_for(key),
            key: key.to_owned(),
            detail,
            at: at.get(),
        });
    };

    // The shimmer overlays repeat their base text under a moving clip: the base is audited.
    let overlays: std::collections::HashSet<usize> = scene
        .shimmers
        .iter()
        .flat_map(|s| s.first as usize..s.first as usize + lumen_framework::SHIMMER_LAYERS)
        .collect();
    // (a) Text fit, clipping, line height and font scale.
    for (index, text) in scene.texts.iter().enumerate() {
        if overlays.contains(&index) || text.content.trim().is_empty() || text.size <= 0.0 {
            continue;
        }
        at.set(text.rect);
        let key = owner_key(text.rect, hits);
        // Live shell output (prompt, host name, working directory) depends on the machine
        // running the audit, so its text is not audited; the grid rect still is.
        if key.contains("terminal.grid") {
            continue;
        }
        let family = text.family.as_deref();
        let size = text.size;
        let line_h = lumen_framework::scale::line_height(size).max(size);
        let shaped_w = text
            .content
            .split('\n')
            .map(|line| width_of(line, size, text.mono, text.weight, family))
            .fold(0.0f32, f32::max);
        let (lines, widest_token) = if text.wrap {
            wrapped_lines(
                &text.content,
                text.rect.w,
                size,
                text.mono,
                text.weight,
                family,
            )
        } else {
            (text.content.split('\n').count(), shaped_w)
        };
        let shaped_h = lines as f32 * line_h;

        if !text.wrap && shaped_w > text.rect.w + 1.0 {
            let category = if text.ellipsis {
                "text-ellipsis"
            } else {
                "text-overflow"
            };
            push(
                category,
                &key,
                format!(
                    "size {:?} w{:.0}>{:.0} '{}'",
                    size,
                    shaped_w,
                    text.rect.w,
                    excerpt(&text.content)
                ),
            );
        }
        if text.wrap && widest_token > text.rect.w + 1.0 {
            push(
                "text-overflow",
                &key,
                format!(
                    "size {:?} token{:.0}>{:.0} '{}'",
                    size,
                    widest_token,
                    text.rect.w,
                    excerpt(&text.content)
                ),
            );
        }
        if let Some(clip) = text.clip {
            let visible = intersection(text.rect, clip);
            let visible_w = visible.map_or(0.0, |r| r.w);
            // A line inside a sideways scroller is read by scrolling, not cut off, as long as
            // the scroll range reaches its end.
            let scrollable = scene.scrolls.iter().any(|region| {
                region.overflows()
                    && region.layer == text.layer
                    && inside(clip, region.visible(), 0.5)
                    && text.rect.x + shaped_w
                        <= region.port.x - region.offset_x + region.content_width + 1.0
            });
            if !text.wrap
                && clip.w + 1.0 < text.rect.w
                && visible_w > 0.5
                && shaped_w > visible_w + 1.0
                && !text.ellipsis
                && !scrollable
            {
                push(
                    "text-clipped",
                    &key,
                    format!(
                        "size {:?} clip{:.0} w{:.0} '{}'",
                        size,
                        visible_w,
                        shaped_w,
                        excerpt(&text.content)
                    ),
                );
            }
        }
        if shaped_h > text.rect.h + 1.5 {
            push(
                "text-height",
                &key,
                format!(
                    "size {:?} h{:.0}>{:.0} lines {} '{}'",
                    size,
                    shaped_h,
                    text.rect.h,
                    lines,
                    excerpt(&text.content)
                ),
            );
        }
        let per_line = text.rect.h / (lines as f32 * size);
        if !(1.3..=1.7).contains(&per_line) {
            push(
                "line-height",
                &key,
                format!(
                    "size {:?} ratio {:.2} '{}'",
                    size,
                    per_line,
                    excerpt(&text.content)
                ),
            );
        }
        // 10 px is the text of the miniature windows of Settings > Agents, and of nothing else.
        // Scrolled above the window of that page, the miniature has no hit target to name it.
        let scrolled_out = text.rect.y + text.rect.h <= 0.0
            && key == "unkeyed"
            && hits.iter().any(|hit| {
                hit.key
                    .as_deref()
                    .is_some_and(|key| key.contains("settings.agents."))
            });
        let miniature = (size - 10.0).abs() < 0.05
            && (scrolled_out || key.contains("settings.agents.surface."));
        if !miniature
            && !TYPE_SCALE
                .iter()
                .any(|allowed| (allowed - size).abs() < 0.05)
        {
            push(
                "font-size",
                &key,
                format!("size {size:?} '{}'", excerpt(&text.content)),
            );
        }
    }

    // (b) Hit targets outside their parent card or the window.
    for hit in hits {
        at.set(hit.rect);
        let key = hit.key.as_deref().unwrap_or("unkeyed");
        if !inside(hit.rect, window, 1.0) {
            push(
                "outside-window",
                key,
                format!(
                    "{:.0}x{:.0} at {:.0},{:.0}",
                    hit.rect.w, hit.rect.h, hit.rect.x, hit.rect.y
                ),
            );
        }
        if let Some(parent_index) = hit.parent {
            let parent = &hits[parent_index as usize];
            let resize = key.starts_with("resize.") || hit.role.as_deref() == Some("separator");
            if hit.layer <= parent.layer
                && !resize
                && hit.clip.is_none()
                && parent.clip.is_none()
                && !inside(hit.rect, parent.rect, 1.0)
            {
                let mut edges = Vec::new();
                if hit.rect.x < parent.rect.x - 1.0 {
                    edges.push("left");
                }
                if hit.rect.y < parent.rect.y - 1.0 {
                    edges.push("top");
                }
                if hit.rect.x + hit.rect.w > parent.rect.x + parent.rect.w + 1.0 {
                    edges.push("right");
                }
                if hit.rect.y + hit.rect.h > parent.rect.y + parent.rect.h + 1.0 {
                    edges.push("bottom");
                }
                push(
                    "outside-parent",
                    key,
                    format!(
                        "{} of {}",
                        edges.join(","),
                        parent.key.as_deref().unwrap_or("unkeyed")
                    ),
                );
            }
            // (d2) Direct parent-to-child insets on the odd steps.
            if hit.layer <= parent.layer && inside(hit.shape, parent.shape, 0.5) {
                let insets = [
                    ("left", hit.shape.x - parent.shape.x),
                    ("top", hit.shape.y - parent.shape.y),
                    (
                        "right",
                        parent.shape.x + parent.shape.w - (hit.shape.x + hit.shape.w),
                    ),
                    (
                        "bottom",
                        parent.shape.y + parent.shape.h - (hit.shape.y + hit.shape.h),
                    ),
                ];
                let symmetric = (insets[0].1 - insets[2].1).abs() <= 0.5;
                for (side, value) in insets {
                    let horizontal = side == "left" || side == "right";
                    if horizontal
                        && symmetric
                        && value > 1.5
                        && value <= 11.5
                        && ODD_INSETS.iter().any(|odd| (odd - value).abs() <= 0.25)
                    {
                        push(
                            "odd-inset",
                            key,
                            format!(
                                "{side}={:.0} in {}",
                                value,
                                parent.key.as_deref().unwrap_or("unkeyed")
                            ),
                        );
                    }
                }
            }
        }
    }

    // (c) Icon buttons below the 24x24 pointer target floor.
    for hit in hits {
        if !(hit.press || hit.role.as_deref() == Some("button")) {
            continue;
        }
        let pressable_button = hit.role.as_deref() == Some("button") || hit.press;
        if !pressable_button || (hit.rect.w >= 23.5 && hit.rect.h >= 23.5) {
            continue;
        }
        // A full-size control scrolled half under the bottom of its viewport is not small.
        let scrolled_out = hit.clip.is_some_and(|clip| {
            hit.shape.w >= 23.5
                && hit.shape.h >= 23.5
                && hit.rect.h < hit.shape.h
                && (hit.rect.y + hit.rect.h - (clip.y + clip.h)).abs() < 0.5
        });
        if scrolled_out {
            continue;
        }
        at.set(hit.rect);
        let cx = hit.rect.x + hit.rect.w * 0.5;
        let cy = hit.rect.y + hit.rect.h * 0.5;
        let has_icon = scene.icons.iter().any(|icon| {
            let ix = icon.rect.x + icon.rect.w * 0.5;
            let iy = icon.rect.y + icon.rect.h * 0.5;
            // An icon scrolled out of its pane is not drawn over what lies there.
            let drawn = icon.clip.is_none_or(|clip| contains_point(clip, ix, iy));
            icon.layer == hit.layer
                && drawn
                && contains_point(hit.rect, ix, iy)
                && icon.rect.w >= 6.0
        });
        let has_text = scene.texts.iter().any(|text| {
            !text.content.trim().is_empty()
                && contains_point(
                    hit.rect,
                    text.rect.x + text.rect.w * 0.5,
                    text.rect.y + text.rect.h * 0.5,
                )
        });
        // Pane resize strips are drag lanes, not icon buttons.
        let is_resize_lane = hit
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("resize."));
        if has_icon && !has_text && (cx > 0.0 || cy > 0.0) && !is_resize_lane {
            let key = hit.key.as_deref().unwrap_or("unkeyed");
            push(
                "small-icon-target",
                key,
                format!("{:.0}x{:.0}", hit.rect.w, hit.rect.h),
            );
        }
    }

    // (d1) Half-pixel grid for painted rects and borders.
    for rect in &scene.rects {
        if is_drop_shadow(rect) {
            continue;
        }
        at.set(rect.rect);
        let key = owner_key_at(rect.rect, rect.layer, hits);
        let off_xy = !half_grid(rect.rect.x) || !half_grid(rect.rect.y);
        let off_size = (rect.border_width > 0.0 || rect.radius > 0.0)
            && (!half_grid(rect.rect.w) || !half_grid(rect.rect.h));
        if off_xy || off_size {
            push(
                "off-pixel",
                &key,
                format!(
                    "x{:.1} y{:.1} w{:.1} h{:.1}{}{}",
                    rect.rect.x,
                    rect.rect.y,
                    rect.rect.w,
                    rect.rect.h,
                    if off_xy { " xy" } else { "" },
                    if off_size { " size" } else { "" }
                ),
            );
        }
    }

    // (b2) Painted boxes, icons and images outside their owning card or the window.
    let mut primitives: Vec<(Rect, &'static str, u8, bool)> = Vec::new();
    for rect in scene.rects.iter().filter(|rect| !is_drop_shadow(rect)) {
        primitives.push((rect.rect, "rect", rect.layer, rect.clip.is_some()));
    }
    for icon in &scene.icons {
        primitives.push((icon.rect, "icon", icon.layer, icon.clip.is_some()));
    }
    for image in &scene.images {
        primitives.push((image.rect, "image", image.layer, image.clip.is_some()));
    }
    for (rect, kind, layer, clipped) in primitives {
        if rect.w < 20.0 || rect.h < 20.0 || clipped {
            continue;
        }
        at.set(rect);
        // A box no keyed element contains (window chrome, strip fills) has no card to leave.
        let owner = contained_owner(rect, layer, hits).unwrap_or_else(|| "unkeyed".to_owned());
        if owner.starts_with("resize.") {
            continue;
        }
        let owner_hit = hits.iter().rev().find(|hit| {
            hit.key.as_deref() == Some(owner.as_str())
                && (rect_approx(hit.shape, rect) || rect_approx(hit.rect, rect))
        });
        if owner_hit.is_some() {
            // The element's own box is checked against its parent through the hit pass.
            continue;
        }
        if let Some(owner_hit) = hits
            .iter()
            .rev()
            .find(|hit| hit.key.as_deref() == Some(owner.as_str()))
        {
            let rect_area = rect.w * rect.h;
            let owner_area = owner_hit.rect.w * owner_hit.rect.h;
            // A box that encloses the owner is its wrapper (strip fill, scrim), not a part of it.
            if rect_area <= owner_area * 1.25
                && !inside(owner_hit.rect, rect, 1.0)
                && layer == owner_hit.layer
                && !inside(rect, owner_hit.shape, 1.0)
            {
                push(
                    "outside-parent",
                    &owner,
                    format!("{kind} {:.0}x{:.0} outside card", rect.w, rect.h),
                );
            }
        } else if layer == 0 && !inside(rect, window, 1.0) {
            push(
                "outside-window",
                &owner,
                format!("{kind} {:.0}x{:.0}", rect.w, rect.h),
            );
        }
    }

    // (d3) Icon and circle aspect ratios, sibling images and same-family card boxes.
    for icon in &scene.icons {
        if (icon.rect.w - icon.rect.h).abs() > 0.5 {
            at.set(icon.rect);
            let key = owner_key_at(icon.rect, icon.layer, hits);
            push(
                "icon-aspect",
                &key,
                format!("{:.1}x{:.1}", icon.rect.w, icon.rect.h),
            );
        }
    }
    for rect in &scene.rects {
        at.set(rect.rect);
        let key = owner_key_at(rect.rect, rect.layer, hits);
        // Whole key words only: `discard-hunk` is a button, not a disc, and a source-control
        // row for a file named `bot_avatar.rs` is a row, not an avatar.
        let roundish = !key.contains('/')
            && rect.rect.w <= 200.0
            && rect.rect.h <= 200.0
            && key
                .split(['.', '-', '_'])
                .any(|word| matches!(word, "avatar" | "dot" | "disc"));
        if roundish && (rect.rect.w - rect.rect.h).abs() > 0.5 {
            push(
                "avatar-aspect",
                &key,
                format!("{:.1}x{:.1}", rect.rect.w, rect.rect.h),
            );
        }
    }
    // Sibling images under the same parent.
    let mut images_by_parent: HashMap<String, Vec<(Rect, String)>> = HashMap::new();
    for image in &scene.images {
        let key = owner_key_at(image.rect, image.layer, hits);
        images_by_parent
            .entry(key.clone())
            .or_default()
            .push((image.rect, key));
    }
    for (parent, group) in &images_by_parent {
        if group.len() < 2 {
            continue;
        }
        let aspects: Vec<f32> = group.iter().map(|(r, _)| r.w / r.h.max(1.0)).collect();
        let min = aspects.iter().copied().fold(f32::INFINITY, f32::min);
        let max = aspects.iter().copied().fold(0.0f32, f32::max);
        if min > 0.0 && max / min > 1.5 {
            for (rect, key) in group {
                at.set(*rect);
                push(
                    "sibling-aspect",
                    key,
                    format!("image {:.0}x{:.0} under {parent}", rect.w, rect.h),
                );
            }
        }
    }
    // Same-family bordered sibling boxes (cards) under one parent.
    let mut cards: HashMap<(String, String), Vec<(Rect, String)>> = HashMap::new();
    for rect in &scene.rects {
        if rect.border_width <= 0.0 || rect.rect.w < 40.0 || rect.rect.h < 24.0 {
            continue;
        }
        if let Some(hit) = hits
            .iter()
            .rev()
            .find(|hit| hit.key.is_some() && rect_approx(hit.shape, rect.rect))
        {
            let key = hit.key.as_deref().unwrap_or("unkeyed");
            let parent_key = hit
                .parent
                .and_then(|index| hits.get(index as usize))
                .and_then(|parent| parent.key.as_deref())
                .unwrap_or("root")
                .to_owned();
            cards
                .entry((parent_key, normalize_family(key)))
                .or_default()
                .push((rect.rect, key.to_owned()));
        }
    }
    for ((parent, family), group) in &cards {
        let mut unique: BTreeMap<&str, Rect> = BTreeMap::new();
        for (rect, key) in group {
            unique.entry(key.as_str()).or_insert(*rect);
        }
        if unique.len() < 2 {
            continue;
        }
        let rects: Vec<(&str, Rect)> = unique.into_iter().collect();
        let median_area = {
            let mut areas: Vec<f32> = rects.iter().map(|(_, r)| r.w * r.h).collect();
            areas.sort_by(|a, b| a.total_cmp(b));
            areas[areas.len() / 2]
        };
        let near: Vec<(&str, Rect, f32)> = rects
            .iter()
            .filter(|(_, r)| {
                let area = r.w * r.h;
                area >= median_area * 0.55 && area <= median_area * 1.8
            })
            .map(|(key, rect)| (*key, *rect, rect.w / rect.h.max(1.0)))
            .collect();
        if near.len() < 2 {
            continue;
        }
        let mut aspects: Vec<f32> = near.iter().map(|(_, _, aspect)| *aspect).collect();
        aspects.sort_by(|a, b| a.total_cmp(b));
        let mid = aspects[aspects.len() / 2];
        for (key, rect, aspect) in near {
            if (aspect - mid).abs() / mid.max(0.01) > 0.35 {
                at.set(rect);
                push(
                    "sibling-aspect",
                    key,
                    format!(
                        "card {:.0}x{:.0} aspect {:.2} vs {:.2} in {parent}/{family}",
                        rect.w, rect.h, aspect, mid
                    ),
                );
            }
        }
    }

    // (e) Text inside a small rounded surface (badge, chip, pill, button) keeps air on every
    // side, and a lone label sits in its middle. (f) Text runs do not print over each other.
    let runs: Vec<(Rect, &str, u8, Option<Rect>)> = scene
        .texts
        .iter()
        .enumerate()
        .filter(|(index, text)| {
            !overlays.contains(index) && !text.content.trim().is_empty() && text.size > 0.0
        })
        .map(|(_, text)| {
            let shaped = width_of(
                &text.content,
                text.size,
                text.mono,
                text.weight,
                text.family.as_deref(),
            );
            let slack = text.rect.w - shaped;
            let left = if slack > 0.0 && slack <= text.ink_slack {
                text.rect.x + slack * 0.5
            } else {
                text.rect.x
            };
            // A wrapped or cut run fills its box; a single line may be shorter or spill.
            let width = if text.wrap || text.ellipsis {
                text.rect.w
            } else {
                shaped
            };
            let ink = Rect::new(left, text.rect.y, width, text.rect.h);
            (ink, text.content.as_str(), text.layer, text.clip)
        })
        .collect();
    for &(ink, content, layer, clip) in &runs {
        // Cut off by a scroller: not all of it is on screen to judge.
        if clip.is_some_and(|clip| !inside(ink, clip, 0.5)) {
            continue;
        }
        let (cx, cy) = (ink.x + ink.w * 0.5, ink.y + ink.h * 0.5);
        let owner = scene
            .rects
            .iter()
            .filter(|r| {
                r.layer == layer
                    && r.clip.is_some() == clip.is_some()
                    && (r.radius > 0.0 || r.radii.is_some())
                    && (r.fill.a > 0 || r.border_width > 0.0)
                    && (12.0..=32.0).contains(&r.rect.h)
                    && r.rect.w <= 200.0
                    && !is_drop_shadow(r)
                    && contains_point(r.rect, cx, cy)
            })
            .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)));
        let Some(owner) = owner.map(|r| r.rect) else {
            continue;
        };
        at.set(owner);
        let key = owner_key_at(owner, layer, hits);
        if key.contains("terminal.grid") {
            continue;
        }
        // A run mostly outside the surface only crosses it; it is not its label.
        let shared = intersection(ink, owner).map_or(0.0, |r| r.w);
        if shared < ink.w * 0.8 || ink.y < owner.y - 1.0 || ink.y + ink.h > owner.y + owner.h + 1.0
        {
            continue;
        }
        let left = ink.x - owner.x;
        let right = owner.x + owner.w - (ink.x + ink.w);
        // A highlight as tall as its line has no padding to keep; a box around a label does.
        let spills = left < -0.5 || right < -0.5;
        let crowded = owner.h >= ink.h + 2.0 && (left < 1.0 || right < 1.0);
        if spills || crowded {
            push(
                "badge-crowded",
                &key,
                format!(
                    "l{left:.1} r{right:.1} in {:.0}x{:.0} '{}'",
                    owner.w,
                    owner.h,
                    excerpt(content)
                ),
            );
        }
        let alone = runs
            .iter()
            .filter(|run| run.2 == layer && inside(run.0, owner, 2.0))
            .count()
            == 1
            && !scene
                .icons
                .iter()
                .any(|icon| icon.layer == layer && inside(icon.rect, owner, 0.5))
            && !scene
                .images
                .iter()
                .any(|image| image.layer == layer && inside(image.rect, owner, 0.5));
        if !alone || owner.h > 24.0 {
            continue;
        }
        let top = ink.y - owner.y;
        let bottom = owner.y + owner.h - (ink.y + ink.h);
        if owner.w <= 40.0 && (left - right).abs() > 1.5 || (top - bottom).abs() > 1.5 {
            push(
                "badge-off-centre",
                &key,
                format!(
                    "l{left:.1} r{right:.1} t{top:.1} b{bottom:.1} '{}'",
                    excerpt(content)
                ),
            );
        }
    }
    for (index, &(a, first, layer, clip)) in runs.iter().enumerate() {
        for &(b, second, other_layer, other_clip) in &runs[index + 1..] {
            if layer != other_layer || clip != other_clip {
                continue;
            }
            let Some(overlap) = intersection(a, b) else {
                continue;
            };
            if overlap.w <= 1.0 || overlap.h <= 4.0 {
                continue;
            }
            at.set(overlap);
            let key = owner_key_at(a, layer, hits);
            if key.contains("terminal.grid") {
                continue;
            }
            push(
                "text-overlap",
                &key,
                format!("'{}' over '{}'", excerpt(first), excerpt(second)),
            );
        }
    }

    // (g) Icon ink: nothing of a glyph falls outside its box or its clip, and it sits in the
    // middle of its box. (h) Icons in one toolbar row share a vertical centre and, on icon-only
    // buttons, a size.
    // The vertical edges of tall clips: scroll viewports and panes, not a box too small for
    // its glyph.
    let viewport_edges: Vec<f32> = scene
        .rects
        .iter()
        .filter_map(|r| r.clip)
        .chain(scene.texts.iter().filter_map(|t| t.clip))
        .filter(|clip| clip.h >= 48.0)
        .flat_map(|clip| [clip.y, clip.y + clip.h])
        .collect();
    let turning: std::collections::HashSet<usize> = scene
        .spinners
        .iter()
        .map(|&(index, _)| index as usize)
        .collect();
    for (index, icon) in scene.icons.iter().enumerate() {
        let Some(ink) = ink_of(icon.source) else {
            continue;
        };
        at.set(icon.rect);
        let key = owner_key_at(icon.rect, icon.layer, hits);
        let unit = icon.rect.w.min(icon.rect.h);
        if ink.overflow > INK_OVERFLOW {
            push(
                "icon-ink",
                &key,
                format!("ink {:.2} of the box past the viewBox", ink.overflow),
            );
        }
        // A spinner and a progress arc are part of a ring by design.
        let arc = turning.contains(&index) || icon.source.contains("stroke-dasharray");
        if ink.off_centre > INK_OFF_CENTRE && unit > 0.0 && !arc {
            push(
                "icon-ink-off-centre",
                &key,
                format!("ink centre {:.2} of the box off", ink.off_centre),
            );
        }
        // What is painted, which a spinner takes as authored.
        let [left, top, right, bottom] = if turning.contains(&index) {
            [ink.x, ink.y, ink.x + ink.w, ink.y + ink.h]
        } else {
            ink.painted
        };
        let painted_off = ((left + right) * 0.5 - 0.5)
            .abs()
            .max(((top + bottom) * 0.5 - 0.5).abs());
        if !arc && !ink.anchored && painted_off > PAINTED_OFF_CENTRE {
            push(
                "icon-ink-off-centre",
                &key,
                format!("painted ink centre {painted_off:.3} of the box off"),
            );
        }
        let spill = (-left).max(-top).max(right - 1.0).max(bottom - 1.0);
        if spill > INK_OVERFLOW {
            push(
                "icon-ink",
                &key,
                format!("painted ink {spill:.2} of the box outside it"),
            );
        }
        let Some(clip) = icon.clip else {
            continue;
        };
        let painted = Rect::new(
            icon.rect.x + left * icon.rect.w,
            icon.rect.y + top * icon.rect.h,
            (right - left) * icon.rect.w,
            (bottom - top) * icon.rect.h,
        );
        // Half scrolled out of a list is not a clipped glyph.
        let scrolled = scene.scrolls.iter().any(|region| {
            region.overflows()
                && region.layer == icon.layer
                && intersection(region.visible(), painted).is_some()
                && !inside(painted, region.visible(), 0.5)
        });
        let cut_by_viewport = viewport_edges.iter().any(|&edge| {
            (approx(edge, clip.y) && painted.y < clip.y)
                || (approx(edge, clip.y + clip.h) && painted.y + painted.h > clip.y + clip.h)
        });
        if icon.rotation == 0.0
            && !scrolled
            && !cut_by_viewport
            && intersection(painted, clip).is_some()
            && !inside(painted, clip, 0.5)
        {
            push(
                "icon-ink",
                &key,
                format!(
                    "clipped: ink {:.0}x{:.0} clip {:.0}x{:.0}",
                    painted.w, painted.h, clip.w, clip.h
                ),
            );
        }
    }
    for (category, key, detail, rect) in toolbar_row_faults(hits, &scene.icons, &scene.texts) {
        at.set(rect);
        push(category, &key, detail);
    }

    let _ = scene_name;
    let _ = context;
}

/// A long sentence of every language through the shared widgets, at three column widths.
fn widget_gallery(state: &State, _cx: &mut lumen_framework::Cx<State>) -> El {
    use crate::view::widgets::chip::Chip;
    use crate::view::widgets::list_row::ListRow;
    use crate::view::widgets::menu::MenuItem;
    let long = crate::view::i18n::tr("platform_cli.safe_mode.banner");
    let mut page = col().size(Size::Grow(1.0), Size::Grow(1.0)).gap(8.0);
    for width in [96.0, 180.0, 320.0] {
        page = page.child(
            col()
                .size(Size::Fixed(width), Size::Auto)
                .gap(8.0)
                .child(
                    ListRow::new(format!("gallery.row.{width}"), &long, width)
                        .detail(&long)
                        .build(state, |_| {}),
                )
                .child(Chip::new(&long).width(width).view())
                .child(Chip::new(&long).width(width).filter(
                    state,
                    &format!("gallery.filter.{width}"),
                    true,
                    |_| {},
                ))
                .child(crate::view::widgets::badge_pill_glyph(
                    &long,
                    11.0,
                    None,
                    Color::rgba(255, 255, 255, 255),
                    Color::rgba(0, 0, 0, 255),
                    None,
                    8.0,
                    20.0,
                    10.0,
                    width,
                ))
                .child(
                    MenuItem::new(format!("gallery.menu.{width}"), &long, width, 28.0, 13.0)
                        .detail(&long)
                        .shortcut("Cmd+Shift+K")
                        .build(state, |_| {}),
                ),
        );
    }
    page
}

#[test]
fn shared_widgets_keep_long_text_of_every_language_inside_their_box() {
    lumen_framework::install_renderer_measure();
    let dir = temp_dir("fit-gallery");
    let state = State::new_with_data_dir(dir.join("data"));
    let mut runtime = Runtime::new(state, widget_gallery, (700.0, 1200.0), Env::default());
    for lang in Lang::ALL {
        runtime.state_mut().set_language(lang);
        runtime.mark_dirty();
        runtime.frame(0.0);
        let long = crate::view::i18n::tr("platform_cli.safe_mode.banner");
        let mut findings = Vec::new();
        audit_runtime(&runtime, "gallery", "gallery", &mut findings);
        let faults: Vec<String> = findings
            .iter()
            .filter(|f| {
                [
                    "text-overflow",
                    "text-clipped",
                    "outside-parent",
                    "outside-window",
                    "badge-crowded",
                    "text-overlap",
                ]
                .contains(&f.category)
            })
            .map(|f| format!("{} {}", f.identity(), f.detail))
            .collect();
        assert!(faults.is_empty(), "{lang:?}: {faults:#?}");
        let tree = runtime.tree_text();
        assert!(tree.contains(&*long), "{lang:?}: the full label is gone");
    }
}

/// Ink of an icon as fractions of its box, as authored.
#[derive(Clone, Copy)]
struct Ink {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// How far the ink reaches past the box on its worst edge.
    overflow: f32,
    /// How far the ink's centre is from the box's centre on its worst axis.
    off_centre: f32,
    /// The same pixels after the placement the renderer paints with: left, top, right, bottom.
    painted: [f32; 4],
    /// The paint keeps this glyph where it was authored (optical centre or dashed arc).
    anchored: bool,
}

/// Past the edge by more than this share of the box (a third of a unit on a 24 grid) is cut off.
const INK_OVERFLOW: f32 = 0.015;
/// Lucide art sits within 2 units of 24 of the middle; further is a broken or misdrawn glyph.
const INK_OFF_CENTRE: f32 = 2.0 / 24.0;
/// Raster side the ink is measured at.
const INK_PX: u32 = 160;
/// The paint centres a glyph's ink on the pixel: anything further is a broken placement.
const PAINTED_OFF_CENTRE: f32 = 1.0 / INK_PX as f32;

/// The ink bounds of `source`, rasterised with room around its viewBox so that ink the app
/// would cut off is still seen.
fn ink_of(source: &'static str) -> Option<Ink> {
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<usize, Option<Ink>>> =
            std::cell::RefCell::default();
    }
    CACHE.with(|cache| {
        *cache
            .borrow_mut()
            .entry(source.as_ptr() as usize)
            .or_insert_with(|| measure_ink(source))
    })
}

fn measure_ink(source: &str) -> Option<Ink> {
    let start = source.find("viewBox=\"")? + "viewBox=\"".len();
    let end = start + source[start..].find('"')?;
    let values: Vec<f32> = source[start..end]
        .split([' ', ','])
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    let &[vx, vy, vw, vh] = values.as_slice() else {
        return None;
    };
    let pad = 0.25;
    let padded = format!(
        "{}{} {} {} {}{}",
        &source[..start],
        vx - vw * pad,
        vy - vh * pad,
        vw * (1.0 + 2.0 * pad),
        vh * (1.0 + 2.0 * pad),
        &source[end..]
    );
    let pixels = lumen_render::svg_icon::rasterize_colored(
        &padded,
        INK_PX,
        INK_PX,
        Color::rgba(255, 255, 255, 255),
    )?;
    let (mut x0, mut y0, mut x1, mut y1) = (INK_PX, INK_PX, 0, 0);
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        // Low enough to see a quarter-opacity track.
        if pixel[3] > 40 {
            let (x, y) = (index as u32 % INK_PX, index as u32 / INK_PX);
            (x0, y0) = (x0.min(x), y0.min(y));
            (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
        }
    }
    if x1 <= x0 {
        return None;
    }
    let fraction = |px: u32| px as f32 / INK_PX as f32 * (1.0 + 2.0 * pad) - pad;
    let (left, top, right, bottom) = (fraction(x0), fraction(y0), fraction(x1), fraction(y1));
    let ink = lumen_render::svg_icon::icon_ink(source)?;
    let placement = ink.placement(INK_PX as f32, INK_PX as f32);
    let place = |at: f32, shift: f32| 0.5 + (at - 0.5) * placement.scale + shift / INK_PX as f32;
    Some(Ink {
        painted: [
            place(left, placement.dx),
            place(top, placement.dy),
            place(right, placement.dx),
            place(bottom, placement.dy),
        ],
        anchored: ink.is_anchored(),
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
        overflow: (-left).max(-top).max(right - 1.0).max(bottom - 1.0),
        off_centre: ((left + right) * 0.5 - 0.5)
            .abs()
            .max(((top + bottom) * 0.5 - 0.5).abs()),
    })
}

/// Toolbar rows are runs of neighbouring one-line buttons of one surface (one parent and one
/// key prefix). Their icons share a vertical centre; icon-only buttons also share a size.
fn toolbar_row_faults(
    hits: &[HitTarget],
    icons: &[lumen_framework::IconPrimitive],
    texts: &[lumen_framework::TextPrimitive],
) -> Vec<(&'static str, String, String, Rect)> {
    let mut siblings: BTreeMap<(Option<u32>, u8, &str), Vec<&HitTarget>> = BTreeMap::new();
    for hit in hits {
        let pressable = hit.press || hit.role.as_deref() == Some("button");
        // Wider hits are list rows, not toolbar items.
        let item = (16.0..=40.0).contains(&hit.rect.h) && hit.rect.w <= 220.0;
        if let Some(key) = hit.key.as_deref()
            && pressable
            && item
        {
            let surface = key.split('.').next().unwrap_or(key);
            siblings
                .entry((hit.parent, hit.layer, surface))
                .or_default()
                .push(hit);
        }
    }
    let mut faults = Vec::new();
    for mut group in siblings.into_values() {
        group.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let mut rows: Vec<Vec<&HitTarget>> = Vec::new();
        for hit in group {
            let joined = rows.iter_mut().find(|row| {
                row.last().is_some_and(|last| {
                    let overlap = (last.rect.y + last.rect.h).min(hit.rect.y + hit.rect.h)
                        - last.rect.y.max(hit.rect.y);
                    let gap = hit.rect.x - (last.rect.x + last.rect.w);
                    overlap > last.rect.h.min(hit.rect.h) * 0.5 && (-1.0..=16.0).contains(&gap)
                })
            });
            match joined {
                Some(row) => row.push(hit),
                None => rows.push(vec![hit]),
            }
        }
        for row in rows.into_iter().filter(|row| row.len() > 1) {
            let mut centres: Vec<(f32, &HitTarget)> = Vec::new();
            let mut sizes: Vec<(f32, &HitTarget)> = Vec::new();
            for hit in row {
                let own: Vec<Rect> = icons
                    .iter()
                    .filter(|icon| {
                        // Content half under an edge is not part of this button.
                        icon.layer == hit.layer
                            && icon.clip.is_none_or(|clip| inside(icon.rect, clip, 0.5))
                            && contains_point(
                                hit.rect,
                                icon.rect.x + icon.rect.w * 0.5,
                                icon.rect.y + icon.rect.h * 0.5,
                            )
                    })
                    .map(|icon| icon.rect)
                    .collect();
                let Some(first) = own.first() else {
                    continue;
                };
                centres.extend(own.iter().map(|icon| (icon.y + icon.h * 0.5, hit)));
                let labelled = texts.iter().any(|text| {
                    !text.content.trim().is_empty()
                        && contains_point(
                            hit.rect,
                            text.rect.x + text.rect.w * 0.5,
                            text.rect.y + text.rect.h * 0.5,
                        )
                });
                if !labelled && own.len() == 1 {
                    sizes.push((first.w, hit));
                }
            }
            for (category, values, tolerance) in [
                ("row-icon-centre", &centres, 1.0),
                ("row-icon-size", &sizes, 0.5),
            ] {
                let mut sorted: Vec<f32> = values.iter().map(|(value, _)| *value).collect();
                sorted.sort_by(f32::total_cmp);
                let Some(&median) = sorted.get(sorted.len() / 2) else {
                    continue;
                };
                for (value, hit) in values {
                    if (value - median).abs() > tolerance {
                        faults.push((
                            category,
                            hit.key.as_deref().unwrap_or("unkeyed").to_owned(),
                            format!("{value:.1} against {median:.1} in its row"),
                            hit.rect,
                        ));
                    }
                }
            }
        }
    }
    faults
}

/// One scene on one state at the matrix cells (theme x language x each width), resizing the
/// runtime between cells.
fn sweep_scene(scene_name: &str) -> Vec<(Finding, String)> {
    // Without it layout counts terminal cells, and a fitted label gets a box the app never draws.
    lumen_framework::install_renderer_measure();
    let dir = temp_dir("fit-audit");
    let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
    if scene_name == "skills" || scene_name == "artifacts" {
        state.set_workspace(&dir);
    }
    if !state.apply_scene(scene_name) {
        return Vec::new();
    }
    let widths = widths();
    state.handle_resize(widths[0], HEIGHT);
    let mut runtime = Runtime::new(state, view, (widths[0], HEIGHT), Env::default());
    let mut out = Vec::new();
    // Each theme and each language once lays everything out. The icon rules then run on the
    // other two pairings too, where a theme may swap a glyph.
    for (dark, ko, icons_only) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, true),
    ] {
        runtime.state_mut().set_theme(dark);
        runtime
            .state_mut()
            .set_language(if ko { Lang::Ko } else { Lang::En });
        for &width in &widths {
            runtime.state_mut().handle_resize(width, HEIGHT);
            runtime.resize(width, HEIGHT);
            runtime.mark_dirty();
            runtime.frame(0.0);
            let context = format!(
                "scene={scene_name} theme={} lang={} width={}",
                if dark { "dark" } else { "light" },
                if ko { "ko" } else { "en" },
                width as u32,
            );
            let mut findings = Vec::new();
            audit_runtime(&runtime, scene_name, &context, &mut findings);
            out.extend(
                findings
                    .into_iter()
                    .filter(|finding| {
                        !icons_only
                            || finding.category.starts_with("icon-")
                            || finding.category.starts_with("row-icon")
                    })
                    .map(|finding| (finding, context.clone())),
            );
        }
    }
    out
}

/// Reviewed findings, one identity per line (`fit_allow.txt`).
fn load_allow() -> BTreeSet<String> {
    include_str!("fit_allow.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Fails on any finding identity that is not in the allow-list.
pub(super) fn chunk_test(scene_names: &[&str]) {
    if !pixel_checks_run("LUMEN_STRICT_FIT") {
        return;
    }
    let allow = load_allow();
    let mut unexpected: BTreeMap<String, String> = BTreeMap::new();
    for name in scene_names {
        for (finding, context) in sweep_scene(name) {
            let identity = finding.identity();
            if !allow.contains(&identity) {
                unexpected
                    .entry(identity)
                    .or_insert(format!("{context}; {} {:?}", finding.detail, finding.at));
            }
        }
    }
    if unexpected.is_empty() {
        return;
    }
    let report = format!(
        "{} new fit-audit finding(s); fix them or add reviewed entries to fit_allow.txt:\n{}",
        unexpected.len(),
        unexpected
            .iter()
            .map(|(identity, context)| format!("{identity}  (e.g. {context})"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    panic!("{report}");
}
