//! Own, brand-neutral glyphs for the agents a workspace card lists, and the pull-request
//! icons beside them. One shape per family of agent: a provider id (`anthropic`) and a CLI id
//! (`claude`) of the same vendor draw the same glyph, so a workspace shows one mark per vendor.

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

/// Twelve uneven spokes round a hub.
const BURST: &str = glyph!(
    r#"<circle cx="12" cy="12" r="2.6" fill="currentColor" stroke="none"/><path stroke-width="2" d="M11.93 10L11.6 0.61M13.12 10.34L17.03 4.54M13.7 10.94L21.16 6.28M14 12.14L21.38 12.66M13.77 12.94L21.89 17.26M12.88 13.8L15.86 19.91M12.07 14L12.38 22.99M10.88 13.66L6.86 19.63M10.3 13.06L2.33 18.04M10 11.86L3.02 11.37M10.23 11.06L2.64 7.02M11.12 10.2L7.88 3.55"/>"#
);

/// Three interlocked loops.
const ATOM: &str = glyph!(
    r#"<path stroke-width="1.9" d="M12 1.6A4.6 10.4 0 0 1 12 22.4A4.6 10.4 0 0 1 12 1.6ZM21.01 6.8A4.6 10.4 60 0 1 2.99 17.2A4.6 10.4 60 0 1 21.01 6.8ZM21.01 17.2A4.6 10.4 120 0 1 2.99 6.8A4.6 10.4 120 0 1 21.01 17.2Z"/>"#
);

/// A four-point star.
const SPARK: &str = glyph!(
    r#"<path fill="currentColor" d="M12 2.5c.6 5.2 4.3 8.9 9.5 9.5-5.2.6-8.9 4.3-9.5 9.5-.6-5.2-4.3-8.9-9.5-9.5C7.7 11.4 11.4 7.7 12 2.5Z"/>"#
);

/// A shell prompt.
const PROMPT: &str = glyph!(r#"<path d="m5 7.5 5.5 4.5L5 16.5"/><path d="M13 17h6.5"/>"#);

/// A hexagon with a core.
const HEX: &str = glyph!(
    r#"<path d="M12 2.8 20 7.4v9.2l-8 4.6-8-4.6V7.4Z"/><circle cx="12" cy="12" r="2.2" fill="currentColor"/>"#
);

/// A ring with a satellite: a model that runs on this machine.
const ORBIT: &str = glyph!(
    r#"<circle cx="12" cy="12" r="8.6"/><circle cx="12" cy="12" r="2.4" fill="currentColor"/><circle cx="18.2" cy="5.8" r="1.6" fill="currentColor"/>"#
);

/// A diamond with a core.
const DIAMOND: &str = glyph!(
    r#"<path d="M12 2.8 21.2 12 12 21.2 2.8 12Z"/><circle cx="12" cy="12" r="2" fill="currentColor" stroke="none"/>"#
);

/// A lightning bolt.
const BOLT: &str = glyph!(
    r#"<path fill="currentColor" stroke="none" d="M13.6 2.6 5.2 13.4h5.6l-1.4 8 8.4-10.8h-5.6Z"/>"#
);

/// Two waves.
const WAVE: &str = glyph!(
    r#"<path d="M3 9c2.2-3.2 4.4-3.2 6.6 0s4.4 3.2 6.6 0 3-2.4 4.8-2"/><path d="M3 16c2.2-3.2 4.4-3.2 6.6 0s4.4 3.2 6.6 0 3-2.4 4.8-2"/>"#
);

/// A cube.
const CUBE: &str = glyph!(
    r#"<path d="M12 2.8 20 7.4v9.2l-8 4.6-8-4.6V7.4Z"/><path d="M12 12 4 7.4M12 12l8-4.6M12 12v9.2"/>"#
);

/// Two rings.
const RING: &str = glyph!(r#"<circle cx="12" cy="12" r="8.6"/><circle cx="12" cy="12" r="3.4"/>"#);

/// A cross with a core.
const CROSS: &str = glyph!(
    r#"<path d="M12 3.5v17M3.5 12h17"/><circle cx="12" cy="12" r="2.4" fill="currentColor" stroke="none"/>"#
);

/// The built-in agent: a rounded L with a spark.
const LUMEN: &str = glyph!(
    r#"<g fill="currentColor" stroke="none"><path d="M3 10.5V9a6 6 0 0 1 6-6h5l-3.5 5.5C9 11 6 12 3 10.5Z"/><path d="M15.5 3A5.5 5.5 0 0 1 21 8.5v6L15.5 11c-2-1.5-2-4 0-8Z"/><path d="M3 13l5.5 2c2 1.5 2 3.5 0 6A5.5 5.5 0 0 1 3 15.5Z"/><path d="M10 21l3.5-5c2-2.5 5-2.5 7.5-1A6 6 0 0 1 15 21Z"/></g>"#
);

/// The glyph for a catalog icon family (`lumen-agents` `AgentSpec::icon`).
fn family_svg(icon: &str) -> Option<&'static str> {
    Some(match icon {
        "burst" => BURST,
        "atom" => ATOM,
        "spark" => SPARK,
        "prompt" => PROMPT,
        "hex" => HEX,
        "orbit" => ORBIT,
        "diamond" => DIAMOND,
        "bolt" => BOLT,
        "wave" => WAVE,
        "cube" => CUBE,
        "ring" => RING,
        "cross" => CROSS,
        _ => return None,
    })
}

/// The glyph for a provider or agent CLI id; a catalog agent draws its icon family and unknown
/// ids draw the built-in agent's mark.
pub(super) fn glyph_svg(id: &str) -> &'static str {
    match id {
        "anthropic" => BURST,
        "openai" => ATOM,
        "google" => SPARK,
        "ollama" | "local" | "lmstudio" => ORBIT,
        "openrouter" => HEX,
        _ => crate::state::agent_spec(id)
            .and_then(|spec| family_svg(spec.icon))
            .unwrap_or(LUMEN),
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

    #[test]
    fn vendors_share_one_glyph_and_unknown_ids_fall_back_to_the_built_in_mark() {
        assert_eq!(glyph_svg("anthropic"), glyph_svg("claude"));
        assert_eq!(glyph_svg("openai"), glyph_svg("codex"));
        assert_eq!(glyph_svg("google"), glyph_svg("gemini"));
        assert_ne!(glyph_svg("claude"), glyph_svg("codex"));
        assert_eq!(glyph_svg("lumen"), glyph_svg("something-new"));
    }

    #[test]
    fn every_catalog_icon_family_is_drawn_and_old_ids_keep_their_mark() {
        for spec in crate::state::AGENT_CLIS {
            assert!(family_svg(spec.icon).is_some(), "{} {}", spec.id, spec.icon);
            assert_ne!(glyph_svg(spec.id), LUMEN, "{}", spec.id);
        }
        assert_eq!(glyph_svg("cursor-agent"), glyph_svg("cursor"));
        // Twelve families, twelve different shapes.
        let mut shapes: Vec<&str> = [
            "burst", "atom", "spark", "prompt", "hex", "orbit", "diamond", "bolt", "wave", "cube",
            "ring", "cross",
        ]
        .iter()
        .filter_map(|icon| family_svg(icon))
        .collect();
        shapes.sort_unstable();
        shapes.dedup();
        assert_eq!(shapes.len(), 12);
    }
}
