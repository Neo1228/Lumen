//! Brand marks of the services the UI names, from `assets/brand-marks` (sources, licences and
//! terms in its `SOURCES.tsv`) and `assets/brand-icons`. Shapes are never changed: a mark is only
//! sized to its own view box, and tinted only when the file carries no colour of its own.

use std::sync::{Mutex, PoisonError};

use crate::view::prelude::*;
use crate::view::theme::fg_text;

mod table;

use table::{BRANDS, Brand, Theme};

/// The row of a CLI, agent or provider id.
fn brand(id: &str) -> Option<&'static Brand> {
    let id = id.to_ascii_lowercase();
    let id = id.strip_suffix("-cli").unwrap_or(&id);
    BRANDS.iter().find(|brand| brand.ids.contains(&id))
}

/// The display name of `id`, when the table has it.
pub(in crate::view) fn display_name(id: &str) -> Option<&'static str> {
    brand(id).map(|brand| brand.name)
}

/// `(glyph, tint)` for a provider or agent id, when its single-colour mark is bundled.
pub(in crate::view) fn brand_glyph(id: &str) -> Option<(&'static str, Option<Color>)> {
    brand(id)?.glyph.map(|(svg, tint)| (squared(svg), tint))
}

/// The mark of `id` for the current theme, with its brand tint.
pub(in crate::view) fn mark(id: &str) -> Option<(&'static str, Option<Color>)> {
    let (light, dark, tint) = brand(id)?.mark?;
    let svg = if crate::theme_tokens::is_dark() {
        dark
    } else {
        light
    };
    let dark_theme = crate::theme_tokens::is_dark();
    let tint = tint.and_then(|rgb| {
        let [_, r, g, b] = rgb.to_be_bytes();
        let luma = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
        // A brand tint too close to the background falls back to the caller's colour.
        let visible = if dark_theme { luma >= 90 } else { luma <= 200 };
        visible.then(|| Color::rgb(r, g, b)) // token-ignore: vendor brand mark
    });
    Some((squared(svg), tint))
}

/// Marks in fixed colours that disappear on one theme get a neutral chip behind them; the mark
/// itself is not changed.
fn mark_backing(id: &str) -> Option<Color> {
    let theme = if crate::theme_tokens::is_dark() {
        Theme::Dark
    } else {
        Theme::Light
    };
    (brand(id)?.chip == Some(theme)).then(fg_text)
}

/// Origin, width and height of the view box.
fn view_box(svg: &str) -> Option<(f32, f32, f32, f32)> {
    let (_, rest) = svg.split_once("viewBox=\"")?;
    let (value, _) = rest.split_once('"')?;
    let mut parts = value
        .split([' ', ','])
        .filter(|part| !part.is_empty())
        .map(str::parse::<f32>);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Ok(x)), Some(Ok(y)), Some(Ok(w)), Some(Ok(h))) if w > 0.0 && h > 0.0 => {
            Some((x, y, w, h))
        }
        _ => None,
    }
}

/// `svg` with its view box widened to a square around the same centre, so a wide or tall mark is
/// letterboxed in a square icon box. Only the root view box changes; the shapes do not.
pub(in crate::view) fn squared(svg: &'static str) -> &'static str {
    static SQUARED: Mutex<Vec<(&str, &str)>> = Mutex::new(Vec::new());
    let Some((x, y, w, h)) = view_box(svg) else {
        return svg;
    };
    if (w - h).abs() < 0.01 {
        return svg;
    }
    let mut done = SQUARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, square)) = done.iter().find(|(source, _)| *source == svg) {
        return square;
    }
    let Some((head, rest)) = svg.split_once("viewBox=\"") else {
        return svg;
    };
    let Some((_, tail)) = rest.split_once('"') else {
        return svg;
    };
    let side = w.max(h);
    let (x, y) = (x - (side - w) / 2.0, y - (side - h) / 2.0);
    // Leaked once per bundled mark: `El::icon` takes `&'static str`.
    let square: &str =
        Box::leak(format!("{head}viewBox=\"{x} {y} {side} {side}\"{tail}").into_boxed_str());
    done.push((svg, square));
    square
}

/// An icon element for `svg` in a square box of `size`.
pub(in crate::view) fn fitted(svg: &'static str, size: f32, color: Color) -> El {
    El::icon(squared(svg), size, color)
}

/// The mark of `id` as an icon; `color` tints a mark with neither a colour nor a brand tint.
pub(in crate::view) fn mark_el(id: &str, size: f32, color: Color) -> Option<El> {
    let (svg, tint) = mark(id)?;
    let color = tint.unwrap_or(color);
    Some(match mark_backing(id) {
        Some(fill) => row()
            .size(Size::Fixed(size), Size::Fixed(size))
            .radius(size / 4.0)
            .fill(fill)
            .center()
            .child(fitted(svg, size * 0.8, color)),
        None => fitted(svg, size, color),
    })
}

#[cfg(test)]
mod tests {
    use super::{BRANDS, brand, view_box};

    const SOURCES: &str = include_str!("../../../../assets/brand-marks/SOURCES.tsv");

    const IDS: &[&str] = &[
        "github",
        "linear",
        "gitlab",
        "gitea",
        "azure-devops",
        "ollama",
        "openrouter",
        "claude",
        "claude-agent-teams",
        "codex",
        "gemini",
        "cursor",
        "copilot",
        "kimi",
        "qwen-code",
        "mistral-vibe",
        "minimax-code",
        "grok",
        "dsh",
        "opencode",
        "opencode2",
        "goose",
        "amp",
        "codebuddy",
        "trae",
        "mimo-code",
        "pi",
        "qoder",
        "qoder-cn",
        "antigravity",
        "kilo",
        "kiro",
        "cline",
        "command-code",
        "hermes",
        "openclaw",
        "muse",
        "zcode",
        "devin",
        "aider",
        "continue",
        "jcode",
        "aug",
        "droid",
        "openclaude",
        "ante",
        "omp",
        "reasonix",
        "rovo",
        "vercel",
        "sentry",
        "datadog",
        "posthog",
        "cloudflare",
        "supabase",
        "neon",
        "netlify",
        "notion",
        "stripe",
        "clickup",
        "airtable",
        "todoist",
        "zapier",
        "intercom",
        "telegram",
        "discord",
        "imessage",
        "atlassian",
        "sublime",
        "idea",
        "iterm",
        "zed",
        "slack",
        "vscode",
        "context7",
        "granola",
        "finder",
        "jira",
        "bitbucket",
        "lark",
        "feishu",
        "opengateway",
        "lmstudio",
    ];

    #[test]
    fn brand_marks_resolve_to_a_recorded_file() {
        for id in IDS {
            assert!(
                SOURCES
                    .lines()
                    .any(|line| line.split('\t').next() == Some(id)),
                "{id}: no source row"
            );
            let Some((light, dark, _)) = brand(id).and_then(|brand| brand.mark) else {
                panic!("{id}: no mark");
            };
            for svg in [light, dark] {
                assert!(svg.contains("<svg"), "{id}");
                let Some((_, _, w, h)) = view_box(super::squared(svg)) else {
                    panic!("{id}: no view box");
                };
                assert!((w - h).abs() < 0.01, "{id}: {w}x{h}");
            }
        }
        assert!(brand("terminal").is_none());
    }

    /// Registry ids that ship no brand: the views show the caller's fallback (a generic glyph,
    /// and "Lumen" on a workspace card).
    const NO_BRAND: &[&str] = &["lumen-native", "acp-"];

    #[test]
    fn every_registry_row_has_a_brand_or_a_named_fallback() {
        let agents = lumen_state::AGENT_CLIS.iter().map(|agent| agent.id);
        let missing: Vec<&str> = lumen_provider::provider_ids()
            .chain(agents)
            .filter(|id| brand(id).is_none() && !NO_BRAND.contains(id))
            .collect();
        assert!(missing.is_empty(), "no brand row: {missing:?}");
    }

    #[test]
    fn no_id_names_two_brands() {
        let mut ids: Vec<_> = BRANDS.iter().flat_map(|brand| brand.ids).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }
}
