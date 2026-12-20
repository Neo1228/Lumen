//! Automated geometry, text-fit and token-conformance sweep over every headless scene.
//!
//! The sweep renders each scene in dark and light appearance, English and Korean, four desktop
//! widths and both densities, walks the presented scene and reports:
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
//! Findings are grouped by the owning key prefix and view file. `fit_allow.txt` holds the
//! reviewed allow-list; the per-scene tests fail when a new unallowed identity appears.
//! `fit_audit_report` (ignored; run with `--ignored --nocapture`) writes `/tmp/r26-fit-audit.md`.
//!
//! Debugging: `FIT_AUDIT_NO_ALLOW=1` ignores the allow-list so every chunk prints its full set;
//! `FIT_AUDIT_VERBOSE=1` also prints every raw finding with its rectangle and matrix cell.
//! Stacked drop-shadow layers (translucent black, rounded, borderless) sit outside their panel on
//! fractional offsets by design, so the grid and card-bounds checks skip them.

use super::*;
use crate::state::{Density, Lang};
use lumen_framework::{FontWeight, HitTarget, Rect};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::PathBuf;

/// Font sizes accepted by the interface type scale.
const TYPE_SCALE: &[f32] = &[
    10.0, 11.0, 11.5, 12.0, 12.5, 13.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 48.0,
];

/// Inset values that sit off the 4/8 px rhythm when they appear as a direct parent-to-child step.
const ODD_INSETS: &[f32] = &[
    7.0, 9.0, 11.0, 13.0, 15.0, 17.0, 19.0, 21.0, 23.0, 25.0, 27.0, 29.0,
];

const WIDTHS: &[f32] = &[700.0, 900.0, 1200.0, 1512.0];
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
    /// Stable allow-list identity, independent of appearance, language, width and density.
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

#[derive(Clone, Debug, Default)]
struct Aggregate {
    count: usize,
    contexts: BTreeSet<String>,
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

/// Suggested owning agent for a view file.
fn owner_for(file: &str) -> &'static str {
    if file.starts_with("view/settings") {
        "UiSettingsA36/UiSettingsB36"
    } else if file.starts_with("view/chat")
        || file == "view/composer.rs"
        || file.starts_with("view/pickers")
    {
        "UiChat36"
    } else if file.starts_with("view/shell")
        || file == "view/terminal.rs"
        || file == "view/browser.rs"
    {
        "UiShell36"
    } else if file.contains("source_control") || file.contains("diff") || file.contains("conflict")
    {
        "UiGit36"
    } else if file.starts_with("view/inspector") || file == "view/pages.rs" {
        "UiWork36"
    } else if file == "view/overlays"
        || file == "view/toasts.rs"
        || file == "view/context_menu.rs"
        || file == "view/onboarding.rs"
        || file == "view/about_dialog.rs"
        || file.starts_with("view/widgets")
    {
        "UiOverlays36 / widgets"
    } else {
        "UiShell36"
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
        let line_h = (size * 1.35).ceil().max(size);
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
            if !text.wrap
                && clip.w + 1.0 < text.rect.w
                && shaped_w > visible_w + 1.0
                && !text.ellipsis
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
        if !TYPE_SCALE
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
        at.set(hit.rect);
        let cx = hit.rect.x + hit.rect.w * 0.5;
        let cy = hit.rect.y + hit.rect.h * 0.5;
        let has_icon = scene.icons.iter().any(|icon| {
            let ix = icon.rect.x + icon.rect.w * 0.5;
            let iy = icon.rect.y + icon.rect.h * 0.5;
            icon.layer == hit.layer && contains_point(hit.rect, ix, iy) && icon.rect.w >= 6.0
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
        // Whole key words only: `discard-hunk` is a button, not a disc.
        let roundish = key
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

    let _ = scene_name;
    let _ = context;
}

/// Run the full 32-cell matrix for one scene on a single state, resizing the runtime between
/// widths so the sweep stays fast.
fn sweep_scene(scene_name: &str) -> Vec<(Finding, String)> {
    let dir = temp_dir("fit-audit");
    let mut state = State::new_with_data_dir(dir.join("data"));
    if scene_name == "skills" || scene_name == "artifacts" {
        state.set_workspace(&dir);
    }
    if !state.apply_scene(scene_name) {
        return Vec::new();
    }
    state.handle_resize(WIDTHS[0], HEIGHT);
    let mut runtime = Runtime::new(state, view, (WIDTHS[0], HEIGHT), Env::default());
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
                for &width in WIDTHS {
                    runtime.state_mut().handle_resize(width, HEIGHT);
                    runtime.resize(width, HEIGHT);
                    runtime.mark_dirty();
                    runtime.frame(0.0);
                    let context = format!(
                        "scene={} theme={} lang={} width={} density={}",
                        scene_name,
                        if dark { "dark" } else { "light" },
                        if ko { "ko" } else { "en" },
                        width as u32,
                        if compact { "compact" } else { "normal" }
                    );
                    let mut findings = Vec::new();
                    audit_runtime(&runtime, scene_name, &context, &mut findings);
                    for finding in findings {
                        out.push((finding, context.clone()));
                    }
                }
            }
        }
    }
    out
}

fn allow_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/view/tests/fit_allow.txt")
}

fn load_allow() -> BTreeSet<String> {
    // `FIT_AUDIT_NO_ALLOW=1` ignores the list so every chunk prints its full finding set.
    if std::env::var_os("FIT_AUDIT_NO_ALLOW").is_some() {
        return BTreeSet::new();
    }
    let mut text = std::fs::read_to_string(allow_path()).unwrap_or_default();
    // Each owner's reviewed findings live in `fit_allow.d/<owner>.txt`.
    let mut parts: Vec<PathBuf> = std::fs::read_dir(allow_path().with_file_name("fit_allow.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    parts.sort();
    for part in parts {
        text.push('\n');
        text.push_str(&std::fs::read_to_string(part).unwrap_or_default());
    }
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

struct MatrixAggregate {
    findings: BTreeMap<String, (Finding, Aggregate)>,
    total: usize,
}

impl MatrixAggregate {
    fn new() -> Self {
        Self {
            findings: BTreeMap::new(),
            total: 0,
        }
    }

    fn push(&mut self, finding: Finding, context: String) {
        self.total += 1;
        if std::env::var_os("FIT_AUDIT_VERBOSE").is_some() {
            eprintln!(
                "VERBOSE {}|{:?} @ {:.2},{:.2} {:.2}x{:.2} {} [{}]",
                finding.category,
                finding.key,
                finding.at.x,
                finding.at.y,
                finding.at.w,
                finding.at.h,
                finding.detail,
                context
            );
        }
        let identity = finding.identity();
        let entry = self
            .findings
            .entry(identity)
            .or_insert_with(|| (finding, Aggregate::default()));
        entry.1.count += 1;
        if entry.1.contexts.len() < 3 {
            entry.1.contexts.insert(context);
        }
    }
}

fn run_scene_into(scene_name: &str, agg: &mut MatrixAggregate) {
    for (finding, context) in sweep_scene(scene_name) {
        agg.push(finding, context);
    }
}

pub(super) fn chunk_test(scene_names: &[&str]) {
    let allow = load_allow();
    let mut agg = MatrixAggregate::new();
    for name in scene_names {
        run_scene_into(name, &mut agg);
    }
    let mut unexpected: Vec<String> = agg
        .findings
        .iter()
        .filter(|(identity, _)| !allow.contains(*identity))
        .map(|(identity, (_, agg))| {
            let first = agg.contexts.iter().next().cloned().unwrap_or_default();
            format!("{identity}  (x{}; e.g. {first})", agg.count)
        })
        .collect();
    unexpected.sort();
    if !unexpected.is_empty() {
        panic!(
            "{} new fit-audit finding(s); review and add intentional entries to your owner's fit_allow.d/<owner>.txt:\n{}",
            unexpected.len(),
            unexpected.join("\n")
        );
    }
}

fn scene_slice(start: usize, end: usize) -> Vec<&'static str> {
    let scenes = crate::state::scenes();
    let end = end.min(scenes.len());
    scenes[start.min(end)..end]
        .iter()
        .map(|(name, _)| *name)
        .collect()
}

macro_rules! fit_audit_chunk {
    ($name:ident, $start:expr, $end:expr) => {
        #[test]
        fn $name() {
            let names = scene_slice($start, $end);
            assert!(
                !names.is_empty(),
                "empty scene chunk {start}..{end}",
                start = $start,
                end = $end
            );
            chunk_test(&names);
        }
    };
}

// Chunks of three scenes keep every test under nextest's slow-test threshold while covering
// every scene in the full matrix.
fit_audit_chunk!(fit_audit_scenes_000_003, 0, 3);
fit_audit_chunk!(fit_audit_scenes_003_006, 3, 6);
fit_audit_chunk!(fit_audit_scenes_006_009, 6, 9);
fit_audit_chunk!(fit_audit_scenes_009_012, 9, 12);
fit_audit_chunk!(fit_audit_scenes_012_015, 12, 15);
fit_audit_chunk!(fit_audit_scenes_015_018, 15, 18);
fit_audit_chunk!(fit_audit_scenes_018_021, 18, 21);
fit_audit_chunk!(fit_audit_scenes_021_024, 21, 24);
fit_audit_chunk!(fit_audit_scenes_024_027, 24, 27);
fit_audit_chunk!(fit_audit_scenes_027_030, 27, 30);
fit_audit_chunk!(fit_audit_scenes_030_033, 30, 33);
fit_audit_chunk!(fit_audit_scenes_033_036, 33, 36);
fit_audit_chunk!(fit_audit_scenes_036_039, 36, 39);
fit_audit_chunk!(fit_audit_scenes_039_042, 39, 42);
fit_audit_chunk!(fit_audit_scenes_042_045, 42, 45);
fit_audit_chunk!(fit_audit_scenes_045_048, 45, 48);
fit_audit_chunk!(fit_audit_scenes_048_051, 48, 51);
fit_audit_chunk!(fit_audit_scenes_051_054, 51, 54);
fit_audit_chunk!(fit_audit_scenes_054_057, 54, 57);
fit_audit_chunk!(fit_audit_scenes_057_060, 57, 60);
fit_audit_chunk!(fit_audit_scenes_060_063, 60, 63);
fit_audit_chunk!(fit_audit_scenes_063_066, 63, 66);
fit_audit_chunk!(fit_audit_scenes_066_069, 66, 69);
fit_audit_chunk!(fit_audit_scenes_069_072, 69, 72);
fit_audit_chunk!(fit_audit_scenes_072_075, 72, 75);
fit_audit_chunk!(fit_audit_scenes_075_078, 75, 78);
fit_audit_chunk!(fit_audit_scenes_078_081, 78, 81);
fit_audit_chunk!(fit_audit_scenes_081_084, 81, 84);
fit_audit_chunk!(fit_audit_scenes_084_087, 84, 87);
fit_audit_chunk!(fit_audit_scenes_087_090, 87, 90);
fit_audit_chunk!(fit_audit_scenes_090_093, 90, 93);
fit_audit_chunk!(fit_audit_scenes_093_096, 93, 96);
fit_audit_chunk!(fit_audit_scenes_096_099, 96, 99);
fit_audit_chunk!(fit_audit_scenes_099_102, 99, 102);
fit_audit_chunk!(fit_audit_scenes_102_105, 102, 105);
fit_audit_chunk!(fit_audit_scenes_105_108, 105, 108);
fit_audit_chunk!(fit_audit_scenes_108_111, 108, 111);
fit_audit_chunk!(fit_audit_scenes_111_114, 111, 114);
fit_audit_chunk!(fit_audit_scenes_114_117, 114, 117);
fit_audit_chunk!(fit_audit_scenes_117_120, 117, 120);
fit_audit_chunk!(fit_audit_scenes_120_123, 120, 123);
fit_audit_chunk!(fit_audit_scenes_123_126, 123, 126);
fit_audit_chunk!(fit_audit_scenes_126_129, 126, 129);
fit_audit_chunk!(fit_audit_scenes_129_132, 129, 132);
fit_audit_chunk!(fit_audit_scenes_132_135, 132, 135);
fit_audit_chunk!(fit_audit_scenes_135_138, 135, 138);
fit_audit_chunk!(fit_audit_scenes_138_141, 138, 141);
fit_audit_chunk!(fit_audit_scenes_141_144, 141, 144);
fit_audit_chunk!(fit_audit_scenes_144_147, 144, 147);
fit_audit_chunk!(fit_audit_scenes_147_150, 147, 150);
fit_audit_chunk!(fit_audit_scenes_150_153, 150, 153);
fit_audit_chunk!(fit_audit_scenes_153_156, 153, 156);
fit_audit_chunk!(fit_audit_scenes_156_159, 156, 159);
fit_audit_chunk!(fit_audit_scenes_159_162, 159, 162);
fit_audit_chunk!(fit_audit_scenes_162_165, 162, 165);
fit_audit_chunk!(fit_audit_scenes_165_168, 165, 168);
fit_audit_chunk!(fit_audit_scenes_168_171, 168, 171);
fit_audit_chunk!(fit_audit_scenes_171_174, 171, 174);
fit_audit_chunk!(fit_audit_scenes_174_177, 174, 177);
fit_audit_chunk!(fit_audit_scenes_177_180, 177, 180);
fit_audit_chunk!(fit_audit_scenes_180_183, 180, 183);
fit_audit_chunk!(fit_audit_scenes_183_186, 183, 186);
fit_audit_chunk!(fit_audit_scenes_186_189, 186, 189);
fit_audit_chunk!(fit_audit_scenes_189_192, 189, 192);
fit_audit_chunk!(fit_audit_scenes_192_195, 192, 195);
fit_audit_chunk!(fit_audit_scenes_195_198, 195, 198);
fit_audit_chunk!(fit_audit_scenes_198_201, 198, 201);
fit_audit_chunk!(fit_audit_scenes_201_204, 201, 204);
fit_audit_chunk!(fit_audit_scenes_204_207, 204, 207);
fit_audit_chunk!(fit_audit_scenes_207_210, 207, 210);
fit_audit_chunk!(fit_audit_scenes_210_213, 210, 213);
fit_audit_chunk!(fit_audit_scenes_213_216, 213, 216);
fit_audit_chunk!(fit_audit_scenes_216_219, 216, 219);
fit_audit_chunk!(fit_audit_scenes_219_222, 219, 222);
fit_audit_chunk!(fit_audit_scenes_222_225, 222, 225);
fit_audit_chunk!(fit_audit_scenes_225_228, 225, 228);
fit_audit_chunk!(fit_audit_scenes_228_231, 228, 231);
fit_audit_chunk!(fit_audit_scenes_231_234, 231, 234);
fit_audit_chunk!(fit_audit_scenes_234_237, 234, 237);
fit_audit_chunk!(fit_audit_scenes_237_240, 237, 240);
fit_audit_chunk!(fit_audit_scenes_240_243, 240, 243);
fit_audit_chunk!(fit_audit_scenes_243_246, 243, 246);
fit_audit_chunk!(fit_audit_scenes_246_249, 246, 249);
fit_audit_chunk!(fit_audit_scenes_249_252, 249, 252);
fit_audit_chunk!(fit_audit_scenes_252_255, 252, 255);
fit_audit_chunk!(fit_audit_scenes_255_258, 255, 258);
fit_audit_chunk!(fit_audit_scenes_258_261, 258, 261);
fit_audit_chunk!(fit_audit_scenes_261_264, 261, 264);
fit_audit_chunk!(fit_audit_scenes_264_267, 264, 267);
fit_audit_chunk!(fit_audit_scenes_267_270, 267, 270);
fit_audit_chunk!(fit_audit_scenes_270_273, 270, 273);
fit_audit_chunk!(fit_audit_scenes_273_276, 273, 276);
fit_audit_chunk!(fit_audit_scenes_276_279, 276, 279);
fit_audit_chunk!(fit_audit_scenes_279_282, 279, 282);
fit_audit_chunk!(fit_audit_scenes_282_285, 282, 285);
fit_audit_chunk!(fit_audit_scenes_285_288, 285, 288);
fit_audit_chunk!(fit_audit_scenes_288_291, 288, 291);
fit_audit_chunk!(fit_audit_scenes_291_294, 291, 294);
fit_audit_chunk!(fit_audit_scenes_294_297, 294, 297);
fit_audit_chunk!(fit_audit_scenes_297_300, 297, 300);
fit_audit_chunk!(fit_audit_scenes_300_303, 300, 303);
fit_audit_chunk!(fit_audit_scenes_303_306, 303, 306);
fit_audit_chunk!(fit_audit_scenes_306_309, 306, 309);
fit_audit_chunk!(fit_audit_scenes_309_312, 309, 312);
fit_audit_chunk!(fit_audit_scenes_312_315, 312, 315);
fit_audit_chunk!(fit_audit_scenes_315_318, 315, 318);
fit_audit_chunk!(fit_audit_scenes_318_321, 318, 321);

/// End of the fixed chunks above. Scenes from here to the end of the frozen base table are audited
/// by the tail test; every owner's scenes (`scenes/parts/<owner>.rs`) are audited by the sharded
/// tests in `scene_parts.rs`, so neither count needs an edit when a scene is added.
const STATIC_CHUNK_END: usize = 321;

#[test]
fn fit_audit_scenes_tail() {
    let names = scene_slice(STATIC_CHUNK_END, crate::state::base_scene_count());
    if names.is_empty() {
        return;
    }
    chunk_test(&names);
}

#[test]
fn fit_audit_chunks_cover_every_scene() {
    let total = crate::state::scenes().len();
    let base = crate::state::base_scene_count();
    // The fixed chunks audit scenes `0..STATIC_CHUNK_END` three at a time; the tail test audits the
    // rest of the base table and the owner shards audit the owner tables, so together they always
    // cover every scene.
    let fixed = STATIC_CHUNK_END.min(base);
    let in_chunks: usize = (0..fixed)
        .step_by(3)
        .map(|start| scene_slice(start, start + 3).len())
        .sum();
    let in_tail = scene_slice(STATIC_CHUNK_END, base).len();
    let in_parts: usize = crate::state::SCENE_OWNERS
        .iter()
        .map(|owner| crate::state::owner_scenes(owner).len())
        .sum();
    assert_eq!(in_chunks + in_tail + in_parts, total);
}

/// Full sweep report writer: `cargo test --release -p lumen fit_audit_report -- --ignored --nocapture`
/// (writes `/tmp/r26-fit-audit.md`; set `FIT_AUDIT_WRITE_ALLOW=1` to refresh `fit_allow.txt`).
#[test]
#[ignore = "slow full-matrix report writer"]
fn fit_audit_report() {
    let scenes = crate::state::scenes();
    let mut agg = MatrixAggregate::new();
    for (index, (name, _)) in scenes.iter().enumerate() {
        let mut scene_agg = MatrixAggregate::new();
        run_scene_into(name, &mut scene_agg);
        for (identity, (finding, aggregate)) in scene_agg.findings {
            let entry = agg
                .findings
                .entry(identity)
                .or_insert_with(|| (finding, Aggregate::default()));
            entry.1.count += aggregate.count;
            entry.1.contexts.extend(aggregate.contexts);
        }
        agg.total += scene_agg.total;
        if index % 10 == 0 {
            eprintln!("fit-audit: {}/{} scenes", index + 1, scenes.len());
        }
    }

    let mut by_file: BTreeMap<&'static str, Vec<(&String, &Finding, &Aggregate)>> = BTreeMap::new();
    for (identity, (finding, aggregate)) in &agg.findings {
        by_file
            .entry(finding.file)
            .or_default()
            .push((identity, finding, aggregate));
    }
    let mut report = String::new();
    let _ = writeln!(
        report,
        "# Fit audit (round 26)\n\nScenes swept: {}. Matrix cells per scene: 32 (dark/light × en/ko × widths 700/900/1200/1512 × normal/compact). Total raw findings: {}; distinct identities: {}.\n",
        scenes.len(),
        agg.total,
        agg.findings.len()
    );
    let _ = writeln!(
        report,
        "Categories:\n\n| Category | Identities | Occurrences |\n| --- | ---: | ---: |"
    );
    let mut by_category: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
    for (finding, aggregate) in agg.findings.values() {
        let entry = by_category.entry(finding.category).or_default();
        entry.0 += 1;
        entry.1 += aggregate.count;
    }
    for (category, (identities, occurrences)) in &by_category {
        let _ = writeln!(report, "| `{category}` | {identities} | {occurrences} |");
    }
    report.push('\n');
    for (file, mut entries) in by_file {
        entries.sort_by(|a, b| b.2.count.cmp(&a.2.count).then_with(|| a.0.cmp(b.0)));
        let _ = writeln!(report, "## {file} — {}\n", owner_for(file));
        for (identity, finding, aggregate) in entries {
            let context = aggregate
                .contexts
                .iter()
                .next()
                .cloned()
                .unwrap_or_default();
            let _ = writeln!(
                report,
                "- `{}` x{} — `{}` (e.g. {})",
                identity, aggregate.count, finding.detail, context
            );
        }
        report.push('\n');
    }
    if let Ok(path) = std::env::var("FIT_AUDIT_REPORT") {
        let _ = std::fs::write(&path, &report);
    } else {
        let _ = std::fs::write("/tmp/r26-fit-audit.md", &report);
    }
    if std::env::var_os("FIT_AUDIT_WRITE_ALLOW").is_some() {
        let mut file = String::from(
            "# Reviewed fit-audit allow-list. One identity per line: category|file|key|detail.\n# Regenerate after fixing a finding; remove stale entries by hand.\n",
        );
        for identity in agg.findings.keys() {
            file.push_str(identity);
            file.push('\n');
        }
        let _ = std::fs::write(allow_path(), file);
    }
}

/// Quick single-scene probe with timing: `cargo test -p lumen fit_audit_probe -- --ignored --nocapture`.
#[test]
#[ignore = "probe"]
fn fit_audit_probe() {
    let name = std::env::var("FIT_AUDIT_SCENE").unwrap_or_else(|_| "settings".to_owned());
    let scene = crate::state::scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("unknown scene {name}"));
    let start = std::time::Instant::now();
    let mut agg = MatrixAggregate::new();
    run_scene_into(scene.0, &mut agg);
    println!(
        "scene {}: {} raw findings, {} identities in {:?}",
        name,
        agg.total,
        agg.findings.len(),
        start.elapsed()
    );
    let mut cats: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (finding, aggregate) in agg.findings.values() {
        let e = cats.entry(finding.category).or_default();
        e.0 += 1;
        e.1 += aggregate.count;
    }
    println!("categories: {cats:?}");
    for (identity, (_, aggregate)) in agg.findings.iter().take(60) {
        println!("{identity} x{}", aggregate.count);
    }
}

/// Print the findings (with boxes) and the tree of one matrix cell:
/// `FIT_CELL="scene,dark|light,en|ko,width,normal|compact" cargo test -p lumen fit_audit_cell -- --ignored --nocapture`.
#[test]
#[ignore = "probe"]
fn fit_audit_cell() {
    let spec = std::env::var("FIT_CELL").unwrap_or_else(|_| "settings,dark,en,1200,normal".into());
    let parts: Vec<&str> = spec.split(',').collect();
    let scene_name = parts[0];
    let dir = temp_dir("fit-audit-cell");
    let mut state = State::new_with_data_dir(dir.join("data"));
    if scene_name == "skills" || scene_name == "artifacts" {
        state.set_workspace(&dir);
    }
    assert!(state.apply_scene(scene_name), "unknown scene");
    let width: f32 = parts[3].parse().expect("width");
    state.handle_resize(width, HEIGHT);
    let mut runtime = Runtime::new(state, view, (width, HEIGHT), Env::default());
    *runtime.state_mut_clean().raw().theme_dark = parts[1] == "dark";
    runtime
        .state_mut()
        .set_language(if parts[2] == "ko" { Lang::Ko } else { Lang::En });
    runtime.state_mut().set_density(if parts[4] == "compact" {
        Density::Compact
    } else {
        Density::Comfortable
    });
    runtime.state_mut().handle_resize(width, HEIGHT);
    runtime.resize(width, HEIGHT);
    runtime.mark_dirty();
    runtime.frame(0.0);
    let mut findings = Vec::new();
    audit_runtime(&runtime, scene_name, &spec, &mut findings);
    for finding in &findings {
        println!(
            "{}  @ {:.1},{:.1} {:.1}x{:.1}",
            finding.identity(),
            finding.at.x,
            finding.at.y,
            finding.at.w,
            finding.at.h
        );
    }
    if let Ok(needle) = std::env::var("FIT_TEXT") {
        for text in &runtime.scene().texts {
            if text.content.contains(&needle) {
                println!(
                    "text {:?} rect {:?} clip {:?} wrap {} ellipsis {} mono {} family {:?} size {} weight {:?}",
                    text.content,
                    text.rect,
                    text.clip,
                    text.wrap,
                    text.ellipsis,
                    text.mono,
                    text.family,
                    text.size,
                    text.weight
                );
            }
        }
    }
    if std::env::var_os("FIT_TREE").is_some() {
        println!("{}", runtime.tree_text());
    }
}
