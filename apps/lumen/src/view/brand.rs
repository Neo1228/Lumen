//! Brand, agent and status colours that are not theme tokens. A tone that differs between the
//! themes is a [`ThemedColor`], so call sites never branch on `t().dark`.

use crate::view::prelude::*;

/// A colour with one value per theme.
#[derive(Clone, Copy)]
pub(in crate::view) struct ThemedColor {
    pub dark: Color,
    pub light: Color,
}

impl ThemedColor {
    pub(in crate::view) fn get(self) -> Color {
        if t().dark { self.dark } else { self.light }
    }
}

/// Black at `alpha`: scrims, shadows and light-theme shades.
pub(in crate::view) const fn black(alpha: u8) -> Color {
    Color::rgba(0, 0, 0, alpha)
}

/// White at `alpha`: dark-theme tints and hairlines.
pub(in crate::view) const fn white(alpha: u8) -> Color {
    Color::rgba(255, 255, 255, alpha)
}

/// Ink on saturated fills.
pub(in crate::view) const WHITE: Color = Color::rgb(255, 255, 255);
pub(in crate::view) const BLACK: Color = Color::rgb(0, 0, 0);

const fn pair(dark: Color, light: Color) -> ThemedColor {
    ThemedColor { dark, light }
}

pub(in crate::view) const CLAUDE_ORANGE: Color = Color::rgb(217, 119, 87);
pub(in crate::view) const NEW_TAB_INPUT_FILL_DARK: Color = Color::rgba(255, 255, 255, 10);
pub(in crate::view) const NEW_TAB_INPUT_BORDER: ThemedColor =
    pair(Color::rgba(255, 255, 255, 75), Color::rgb(189, 189, 189));
pub(in crate::view) const NEW_TAB_PANEL_BORDER: ThemedColor =
    pair(Color::rgb(36, 36, 36), Color::rgb(234, 234, 234));
pub(in crate::view) const NEW_TAB_ROW_HOVER: ThemedColor =
    pair(Color::rgba(255, 255, 255, 14), Color::rgba(0, 0, 0, 14));
pub(in crate::view) const MONOGRAM_FILL: ThemedColor =
    pair(Color::rgb(61, 52, 83), Color::rgb(224, 214, 245));
pub(in crate::view) const MONOGRAM_INK: ThemedColor =
    pair(Color::rgb(214, 198, 252), Color::rgb(56, 37, 98));
pub(in crate::view) const ATTENTION_INK: ThemedColor =
    pair(Color::rgb(255, 184, 106), Color::rgb(202, 53, 0));
pub(in crate::view) const ATTENTION_FILL: ThemedColor =
    pair(Color::rgba(255, 105, 0, 38), Color::rgba(245, 74, 0, 38));
pub(in crate::view) const AGENT_WORKING_DOT: Color = Color::rgb(240, 177, 0);
pub(in crate::view) const AGENT_WAITING_DOT: ThemedColor =
    pair(Color::rgb(255, 105, 0), Color::rgb(245, 74, 0));
pub(in crate::view) const AGENT_FAILED_DOT: ThemedColor =
    pair(Color::rgb(255, 101, 104), Color::rgb(220, 38, 38));
pub(in crate::view) const AGENT_GLYPH: ThemedColor =
    pair(Color::rgb(116, 116, 116), Color::rgb(166, 166, 166));
pub(in crate::view) const AGENT_WORKING_ARC: ThemedColor =
    pair(Color::rgb(253, 199, 0), Color::rgb(187, 77, 0));
pub(in crate::view) const TIME_SLEEPING: ThemedColor =
    pair(Color::rgb(85, 85, 85), Color::rgb(183, 183, 183));
pub(in crate::view) const SLEEPING_TITLE: ThemedColor =
    pair(Color::rgb(137, 137, 137), Color::rgb(110, 110, 110));
pub(in crate::view) const SLEEPING_MOON: ThemedColor =
    pair(Color::rgb(103, 103, 103), Color::rgb(155, 155, 155));
pub(in crate::view) const PR_MERGED: ThemedColor = pair(
    Color::rgba(192, 132, 252, 204),
    Color::rgba(147, 51, 234, 178),
);
pub(in crate::view) const PR_FAILURE: ThemedColor = pair(
    Color::rgba(251, 113, 133, 230),
    Color::rgba(225, 29, 72, 230),
);
pub(in crate::view) const PR_PENDING: ThemedColor =
    pair(Color::rgba(245, 158, 11, 217), Color::rgba(180, 83, 9, 230));
pub(in crate::view) const PR_SUCCESS: ThemedColor =
    pair(Color::rgb(12, 163, 112), Color::rgb(0, 153, 102));
pub(in crate::view) const FORGE_BLUE: Color = Color::rgb(0x60, 0xa5, 0xfa);
pub(in crate::view) const FORGE_GREEN: Color = Color::rgb(0x34, 0xd3, 0x99);
pub(in crate::view) const FORGE_YELLOW: Color = Color::rgb(0xfb, 0xbf, 0x24);
pub(in crate::view) const FORGE_PINK: Color = Color::rgb(0xf4, 0x72, 0xb6);
pub(in crate::view) const FORGE_PURPLE: Color = Color::rgb(0xa7, 0x8b, 0xfa);
pub(in crate::view) const FORGE_ORANGE: Color = Color::rgb(0xfb, 0x92, 0x3c);
pub(in crate::view) const STATUS_READY_INK: ThemedColor =
    pair(Color::rgb(94, 233, 181), Color::rgb(0, 122, 85));
pub(in crate::view) const STATUS_ATTENTION_INK: ThemedColor =
    pair(Color::rgb(255, 210, 48), Color::rgb(187, 77, 0));
pub(in crate::view) const FIND_ICON_AMBER: ThemedColor =
    pair(Color::rgb(0xff, 0xb9, 0x00), Color::rgb(0xd9, 0x77, 0x06));
pub(in crate::view) const UNREAD_DOT: ThemedColor =
    pair(Color::rgb(80, 162, 255), Color::rgb(43, 127, 255));
pub(in crate::view) const PET_BODY: ThemedColor =
    pair(Color::rgb(74, 84, 102), Color::rgb(196, 204, 219));
pub(in crate::view) const PREVIEW_PILL: ThemedColor =
    pair(Color::rgb(56, 56, 56), Color::rgb(221, 221, 221));
pub(in crate::view) const STATUS_READY: Color = Color::rgb(0, 188, 125);
pub(in crate::view) const STATUS_ATTENTION: Color = Color::rgb(254, 154, 0);
pub(in crate::view) const SEARCH_AMBER: Color = Color::rgb(0xf5, 0x9e, 0x0b);
pub(in crate::view) const FIND_OUTLINE_FILL_DARK: Color = Color::rgb(0x3d, 0x33, 0x25);
pub(in crate::view) const FIND_OUTLINE_BORDER_DARK: Color = Color::rgb(0x5a, 0x52, 0x46);
pub(in crate::view) const FRONT_MATTER_FILL_LIGHT: Color = Color::rgb(0xf6, 0xf8, 0xfa);
// The find highlighter paints over the glyphs, so its alpha stays at or under 0x40 (text keeps
// 4.5:1) and the outline, not the fill, marks the match.
pub(in crate::view) const FIND_ACTIVE: Color = Color::rgba(0xfb, 0x92, 0x3c, 0x40);
pub(in crate::view) const FIND_MATCH: Color = Color::rgba(0xfa, 0xcc, 0x15, 0x33);
pub(in crate::view) const FIND_OUTLINE: Color = Color::rgb(0xb4, 0x53, 0x09);
pub(in crate::view) const TERMINAL_MATCH: Color = Color::rgba(0xe7, 0xc5, 0x47, 90);
pub(in crate::view) const TERMINAL_MATCH_ACTIVE: Color = Color::rgba(0xf0, 0x8a, 0x24, 200);
pub(in crate::view) const TERMINAL_MATCH_INK: Color = Color::rgb(0x10, 0x10, 0x10);
pub(in crate::view) const TERMINAL_BELL_WASH: Color = Color::rgba(0xf0, 0xc8, 0x40, 36);
pub(in crate::view) const USAGE_INPUT: Color = Color::rgb(0x3b, 0x82, 0xf6);
pub(in crate::view) const USAGE_OUTPUT: Color = Color::rgb(0x10, 0xb9, 0x81);
pub(in crate::view) const USAGE_CACHE: Color = Color::rgb(0xd9, 0x77, 0x06);

/// Claude's starburst glyph (eight rays) drawn in the brand orange of the reference menu row.
pub(in crate::view) const CLAUDE_GLYPH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 2v20"/><path d="M2 12h20"/><path d="m4.9 4.9 14.2 14.2"/><path d="m19.1 4.9-14.2 14.2"/><path d="m12 2 3 10-3 10-3-10z"/><path d="m2 12 10-3 10 3-10 3z"/></svg>"#;
