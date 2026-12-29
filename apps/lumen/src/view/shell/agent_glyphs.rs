//! The marks of the agents a workspace card lists, and the pull-request icons beside them. A
//! provider id (`anthropic`) and a CLI id (`claude`) of the same vendor resolve to the same mark,
//! so a workspace shows one mark per vendor.

/// 24px grid, 1.75px stroke, currentColor.
macro_rules! glyph {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>" // i18n-ignore
        )
    };
}

/// A shell prompt.
const PROMPT: &str = glyph!(r#"<path d="m5 7.5 5.5 4.5L5 16.5"/><path d="M13 17h6.5"/>"#);

/// A ring with a satellite: a model that runs on this machine.
const ORBIT: &str = glyph!(
    r#"<circle cx="12" cy="12" r="8.6"/><circle cx="12" cy="12" r="2.4" fill="currentColor"/><circle cx="18.2" cy="5.8" r="1.6" fill="currentColor"/>"#
);

/// The built-in agent: a rounded L with a spark.
const LUMEN: &str = glyph!(
    r#"<g fill="currentColor" stroke="none"><path d="M3 10.5V9a6 6 0 0 1 6-6h5l-3.5 5.5C9 11 6 12 3 10.5Z"/><path d="M15.5 3A5.5 5.5 0 0 1 21 8.5v6L15.5 11c-2-1.5-2-4 0-8Z"/><path d="M3 13l5.5 2c2 1.5 2 3.5 0 6A5.5 5.5 0 0 1 3 15.5Z"/><path d="M10 21l3.5-5c2-2.5 5-2.5 7.5-1A6 6 0 0 1 15 21Z"/></g>"#
);

/// The glyph for a provider or agent CLI id: the vendor's recorded mark when there is one. Ids
/// without a mark get a generic shape, never a drawing that imitates a brand.
pub(super) fn glyph_svg(id: &str) -> &'static str {
    if let Some((svg, _)) = crate::view::brand_marks::mark(id) {
        return svg;
    }
    match id {
        "local" => ORBIT,
        _ if crate::state::agent_spec(id).is_some() => PROMPT,
        _ => LUMEN,
    }
}

/// An open pull request: two branches, the merge arrow at the top of the right one.
pub(super) const PR_OPEN: &str = glyph!(
    r#"<circle cx="5" cy="4.5" r="2.6"/><circle cx="5" cy="19.5" r="2.6"/><circle cx="19" cy="19.5" r="2.6"/><path d="M5 7.1v9.8"/><path d="M19 16.9V9a2.5 2.5 0 0 0-2.5-2.5H12"/><path d="m14.8 3.4-3.1 3.1 3.1 3.1"/>"#
);

/// A draft pull request: the same branches with a dotted right-hand stem.
pub(super) const PR_DRAFT: &str = glyph!(
    r#"<circle cx="5" cy="4.5" r="2.6"/><circle cx="5" cy="19.5" r="2.6"/><circle cx="19" cy="19.5" r="2.6"/><path d="M5 7.1v9.8"/><path d="M19 16.9v-.01M19 12.4v-.01M19 7.9v-.01"/>"#
);

/// A closed pull request: a cross over the right-hand branch.
pub(super) const PR_CLOSED: &str = glyph!(
    r#"<circle cx="5" cy="4.5" r="2.6"/><circle cx="5" cy="19.5" r="2.6"/><circle cx="19" cy="19.5" r="2.6"/><path d="M5 7.1v9.8"/><path d="m21.5 3-5 5"/><path d="m21.5 8-5-5"/><path d="M19 12v4.4"/>"#
);

/// A merged pull request.
pub(super) const PR_MERGED: &str = glyph!(
    r#"<circle cx="19" cy="19.5" r="2.6"/><circle cx="5" cy="4.5" r="2.6"/><path d="M5 7.1V12a7.5 7.5 0 0 0 7.5 7.5h3.9"/>"#
);

/// The 12px working spinner: a 1px faint ring with a bright arc over the top quarter, as a
/// bordered circle with a coloured top edge.
pub(crate) const SPINNER_RING: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="butt">"#,
    r#"<circle cx="12" cy="12" r="11" opacity="0.25"/><path d="M4.22 4.22A11 11 0 0 1 19.78 4.22"/>"#,
    "</svg>" // i18n-ignore
);

/// The working spinner at rest under reduced motion: the whole ring in the arc colour.
pub(crate) const SPINNER_RING_FULL: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">"#,
    r#"<circle cx="12" cy="12" r="11"/>"#,
    "</svg>" // i18n-ignore
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::brand_marks::mark;

    const PROVIDERS: &[&str] = &[
        "anthropic",
        "openai",
        "google",
        "ollama",
        "openrouter",
        "lmstudio",
        "opengateway",
        "xai",
        "deepseek",
        "mistral",
        "qwen",
        "claude-cli",
        "codex-cli",
        "cursor-agent",
    ];

    #[test]
    fn a_branded_id_never_draws_a_generic_glyph() {
        for id in PROVIDERS {
            assert!(mark(id).is_some(), "{id}: no recorded mark");
        }
        let catalog = crate::state::AGENT_CLIS.iter().map(|spec| spec.id);
        for id in PROVIDERS.iter().copied().chain(catalog) {
            if let Some((svg, _)) = mark(id) {
                assert_eq!(glyph_svg(id), svg, "{id}");
            } else {
                assert_eq!(glyph_svg(id), PROMPT, "{id}");
            }
        }
    }

    #[test]
    fn vendors_share_one_mark_and_other_ids_get_a_generic_shape() {
        assert_eq!(glyph_svg("anthropic"), glyph_svg("claude"));
        assert_eq!(glyph_svg("openai"), glyph_svg("codex"));
        assert_eq!(glyph_svg("google"), glyph_svg("gemini"));
        assert_ne!(glyph_svg("claude"), glyph_svg("codex"));
        assert_eq!(glyph_svg("local"), ORBIT);
        assert_eq!(glyph_svg("lumen"), LUMEN);
        assert_eq!(glyph_svg("something-new"), LUMEN);
    }
}
