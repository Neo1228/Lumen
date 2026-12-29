//! Brand marks of the services the UI names, from `assets/brand-marks` (sources, licences and
//! terms in its `SOURCES.tsv`) and `assets/brand-icons`. Shapes are never changed: a mark is only
//! sized to its own view box, and tinted only when the file carries no colour of its own.

use std::sync::{Mutex, PoisonError};

use crate::view::prelude::*;
use crate::view::theme::fg_text;

macro_rules! own {
    ($name:literal) => {
        include_str!(concat!("../../../../assets/brand-marks/", $name, ".svg"))
    };
}
macro_rules! lobe {
    ($name:literal) => {
        include_str!(concat!("../../../../assets/brand-icons/", $name, ".svg"))
    };
}

/// `(on a light theme, on a dark theme, brand tint)`; no tint means the caller's colour.
fn entry(id: &str) -> Option<(&'static str, &'static str, Option<u32>)> {
    Some(match id {
        "github" => (own!("github-black"), own!("github-white"), None),
        "linear" => (own!("linear-ink"), own!("linear-white"), None),
        "gitlab" => (own!("gitlab"), own!("gitlab"), Some(0xFC_6D26)),
        "gitea" => (own!("gitea"), own!("gitea"), None),
        "azure-devops" => (own!("azure-devops"), own!("azure-devops"), None),
        "ollama" => (lobe!("ollama"), lobe!("ollama"), None),
        "openrouter" => (lobe!("openrouter"), lobe!("openrouter"), None),
        "claude" | "anthropic" => (own!("claude"), own!("claude"), None),
        "claude-agent-teams" => (own!("claude-agent-teams"), own!("claude-agent-teams"), None),
        "codex" | "openai" => (lobe!("openai"), lobe!("openai"), None),
        "gemini" | "google" => (lobe!("gemini"), lobe!("gemini"), Some(0x31_86FF)),
        "cursor" => (own!("cursor"), own!("cursor"), None),
        "copilot" | "githubcopilot" | "github-copilot" => (own!("copilot"), own!("copilot"), None),
        "lmstudio" => (own!("lmstudio"), own!("lmstudio"), None),
        "xai" => (lobe!("xai"), lobe!("xai"), None),
        "deepseek" => (lobe!("deepseek"), lobe!("deepseek"), Some(0x4D_6BFE)),
        "mistral" => (lobe!("mistral"), lobe!("mistral"), Some(0xFA_520F)),
        "qwen" | "alibaba" => (lobe!("qwen"), lobe!("qwen"), Some(0x61_5CED)),
        "moonshot" => (lobe!("moonshot"), lobe!("moonshot"), None),
        "groq" => (lobe!("groq"), lobe!("groq"), None),
        "together" | "togetherai" => (lobe!("together"), lobe!("together"), None),
        "fireworks" => (lobe!("fireworks"), lobe!("fireworks"), None),
        "perplexity" => (lobe!("perplexity"), lobe!("perplexity"), None),
        "zhipu" | "glm" | "zai" => (lobe!("zhipu"), lobe!("zhipu"), None),
        "minimax" => (lobe!("minimax"), lobe!("minimax"), None),
        "kimi" => (lobe!("kimi"), lobe!("kimi"), None),
        "qwen-code" => (lobe!("qwen"), lobe!("qwen"), Some(0x61_5CED)),
        "mistral-vibe" => (lobe!("mistral"), lobe!("mistral"), Some(0xFA_520F)),
        "minimax-code" => (lobe!("minimax"), lobe!("minimax"), None),
        "grok" => (lobe!("grok"), lobe!("grok"), None),
        "dsh" => (lobe!("deepseek"), lobe!("deepseek"), Some(0x4D_6BFE)),
        "opencode" | "opencode2" => (own!("opencode"), own!("opencode"), None),
        "goose" => (own!("goose"), own!("goose"), None),
        "amp" => (own!("amp-light"), own!("amp-dark"), None),
        "codebuddy" => (own!("codebuddy"), own!("codebuddy"), None),
        "trae" => (own!("trae"), own!("trae"), Some(0x32_F08C)),
        "mimo-code" => (own!("xiaomi"), own!("xiaomi"), None),
        "pi" => (own!("pi"), own!("pi"), None),
        "qoder" => (own!("qoder"), own!("qoder"), None),
        "qoder-cn" => (own!("qoder-cn"), own!("qoder-cn"), None),
        "antigravity" => (own!("antigravity"), own!("antigravity"), None),
        "kilo" => (own!("kilo"), own!("kilo"), None),
        "kiro" => (own!("kiro"), own!("kiro"), None),
        "cline" => (own!("cline"), own!("cline"), None),
        "command-code" => (own!("commandcode"), own!("commandcode"), None),
        "hermes" => (own!("hermesagent"), own!("hermesagent"), None),
        "openclaw" => (own!("openclaw"), own!("openclaw"), None),
        "muse" => (own!("meta"), own!("meta"), Some(0x04_67DF)),
        "zcode" => (own!("zai"), own!("zai"), None),
        "devin" => (own!("devin"), own!("devin"), None),
        "aider" => (own!("aider"), own!("aider"), None),
        "continue" => (own!("continue"), own!("continue"), None),
        "jcode" => (own!("jcode-light"), own!("jcode-dark"), None),
        "aug" => (own!("aug"), own!("aug"), None),
        "droid" => (own!("droid"), own!("droid"), None),
        "openclaude" => (own!("openclaude"), own!("openclaude"), None),
        "ante" => (own!("ante"), own!("ante"), None),
        "omp" => (own!("omp"), own!("omp"), None),
        "reasonix" => (own!("reasonix"), own!("reasonix"), None),
        "rovo" => (own!("rovo-light"), own!("rovo-dark"), None),
        "vercel" => (own!("vercel"), own!("vercel"), None),
        "sentry" => (own!("sentry"), own!("sentry"), None),
        "datadog" => (own!("datadog"), own!("datadog"), Some(0x63_2CA6)),
        "posthog" => (own!("posthog"), own!("posthog"), None),
        "cloudflare" => (own!("cloudflare"), own!("cloudflare"), Some(0xF3_8020)),
        "supabase" => (own!("supabase"), own!("supabase"), None),
        "neon" => (own!("neon"), own!("neon"), Some(0x34_D59A)),
        "netlify" => (own!("netlify-light"), own!("netlify-dark"), None),
        "notion" => (own!("notion"), own!("notion"), None),
        "stripe" => (own!("stripe"), own!("stripe"), None),
        "clickup" => (own!("clickup"), own!("clickup"), None),
        "airtable" => (own!("airtable"), own!("airtable"), Some(0x18_BFFF)),
        "todoist" => (own!("todoist"), own!("todoist"), Some(0xE4_4332)),
        "zapier" => (own!("zapier"), own!("zapier"), Some(0xFF_4F00)),
        "intercom" => (own!("intercom"), own!("intercom"), None),
        "telegram" => (own!("telegram"), own!("telegram"), None),
        "discord" => (own!("discord"), own!("discord"), Some(0x58_65F2)),
        "imessage" => (own!("imessage"), own!("imessage"), Some(0x34_DA50)),
        "atlassian" => (own!("atlassian-light"), own!("atlassian-dark"), None),
        "sublime" => (own!("sublimetext"), own!("sublimetext"), Some(0xFF_9800)),
        "idea" => (own!("idea"), own!("idea"), None),
        "iterm" => (own!("iterm2"), own!("iterm2"), None),
        "zed" => (
            own!("zedindustries"),
            own!("zedindustries"),
            Some(0x08_4CCF),
        ),
        "slack" => (own!("slack"), own!("slack"), None),
        "vscode" => (own!("vscode"), own!("vscode"), Some(0x00_7ACC)),
        "context7" => (own!("context7-light"), own!("context7-dark"), None),
        "granola" => (own!("granola-light"), own!("granola-light"), None),
        "finder" => (own!("finder"), own!("finder"), None),
        "jira" => (own!("jira-light"), own!("jira-dark"), None),
        "bitbucket" => (own!("bitbucket-light"), own!("bitbucket-dark"), None),
        "lark" => (own!("lark"), own!("lark"), None),
        "feishu" => (own!("feishu"), own!("feishu"), None),
        "opengateway" => (own!("opengateway"), own!("opengateway"), None),
        _ => return None,
    })
}

/// A CLI or provider spelling of an id, as the id the table knows.
fn canonical(id: &str) -> &str {
    match id {
        "cursor-agent" => "cursor",
        _ => id.strip_suffix("-cli").unwrap_or(id),
    }
}

/// The mark of `id` for the current theme, with its brand tint.
pub(in crate::view) fn mark(id: &str) -> Option<(&'static str, Option<Color>)> {
    let (light, dark, tint) = entry(canonical(id))?;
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
fn chip(id: &str) -> Option<Color> {
    let dark_theme = crate::theme_tokens::is_dark();
    match canonical(id) {
        "aider" | "cline" | "devin" | "granola" if dark_theme => Some(fg_text()),
        "continue" if !dark_theme => Some(fg_text()),
        _ => None,
    }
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
    Some(match chip(id) {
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
    use super::{entry, view_box};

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
            let Some((light, dark, _)) = entry(id) else {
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
        assert!(entry("terminal").is_none());
    }
}
