//! The provider and agent glyphs of the pickers. They are rows of the one brand table,
//! [`crate::view::brand_marks`]; every glyph is a single `currentColor` shape the caller tints.

pub(in crate::view) use crate::view::brand_marks::brand_glyph;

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
