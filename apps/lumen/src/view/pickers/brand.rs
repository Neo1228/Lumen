//! Brand marks of the providers and agents Lumen can run, from `assets/brand-icons` (MIT, taken
//! unchanged from @lobehub/icons-static-svg; see that folder's README). Every mark is a single
//! `currentColor` shape, so the caller tints it.

use crate::view::prelude::*;

macro_rules! brand {
    ($name:literal) => {
        include_str!(concat!("../../../../../assets/brand-icons/", $name, ".svg"))
    };
}

/// `(glyph, tint)` for a provider or agent id, when its mark is bundled. The tint is the brand's
/// own colour where it has one that reads on both themes, else `None` (foreground).
pub(in crate::view) fn brand_glyph(provider: &str) -> Option<(&'static str, Option<Color>)> {
    let id = provider.to_ascii_lowercase();
    let id = id.as_str();
    let base = id.strip_suffix("-cli").unwrap_or(id);
    let found = match base {
        "claude" | "anthropic" | "claude-code" => {
            (brand!("claude"), Some(crate::view::brand::CLAUDE_ORANGE))
        }
        "codex" | "openai" | "gpt" => (brand!("openai"), None),
        "gemini" | "google" | "gemini-custom" | "gemini-text" | "gemini-tool" => {
            (brand!("gemini"), Some(Color::rgb(0x31, 0x86, 0xff))) // token-ignore: vendor brand mark
        }
        "ollama" => (brand!("ollama"), None),
        // The gateway's own mark is wide: callers fit it to its view box.
        "opengateway" => (
            crate::view::brand_marks::squared(include_str!(
                "../../../../../assets/brand-marks/opengateway.svg"
            )),
            None,
        ),
        "grok" => (brand!("grok"), None),
        "xai" => (brand!("xai"), None),
        "qwen" | "alibaba" => (brand!("qwen"), Some(Color::rgb(0x61, 0x5c, 0xed))), // token-ignore: vendor brand mark
        "deepseek" => (brand!("deepseek"), Some(Color::rgb(0x4d, 0x6b, 0xfe))), // token-ignore: vendor brand mark
        "mistral" => (brand!("mistral"), Some(Color::rgb(0xfa, 0x52, 0x0f))), // token-ignore: vendor brand mark
        "kimi" => (brand!("kimi"), None),
        "moonshot" => (brand!("moonshot"), None),
        "cursor" | "cursor-agent" => (brand!("cursor"), None),
        "copilot" | "github-copilot" | "githubcopilot" => (
            include_str!("../../../../../assets/brand-marks/copilot.svg"),
            None,
        ),
        "openrouter" => (brand!("openrouter"), None),
        "groq" => (brand!("groq"), None),
        "together" | "togetherai" => (brand!("together"), None),
        "fireworks" => (brand!("fireworks"), None),
        "perplexity" => (brand!("perplexity"), None),
        "zhipu" | "glm" | "zai" => (brand!("zhipu"), None),
        "minimax" => (brand!("minimax"), None),
        _ => return None,
    };
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::brand_glyph;

    #[test]
    fn known_providers_resolve_and_unknown_ones_do_not() {
        for id in [
            "claude-cli",
            "codex-cli",
            "anthropic",
            "openai",
            "gemini",
            "ollama",
            "opengateway",
            "grok",
            "qwen",
            "deepseek",
            "mistral",
            "kimi",
            "cursor",
            "copilot",
            "openrouter",
        ] {
            let (svg, _) = brand_glyph(id).unwrap_or(("", None));
            assert!(
                // A mark names no colour of its own, so the caller's tint applies.
                svg.starts_with("<svg") && (svg.contains("currentColor") || !svg.contains("fill=")),
                "{id}"
            );
        }
        assert!(brand_glyph("my-custom-profile").is_none());
        assert!(brand_glyph("").is_none());
    }
}
