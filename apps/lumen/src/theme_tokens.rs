//! Design tokens for the native Lumen UI: colours, geometry and radii.
//!
//! Light/dark palettes are selected by a per-thread mode flag set from Lumen state (the UI
//! builds and renders on one thread, and per-thread storage keeps parallel tests independent).

use std::cell::{Cell, RefCell};
use std::sync::LazyLock;

use lumen_framework::Color;
pub(crate) use lumen_framework::contrast_ratio;

thread_local! {
    static DARK_MODE: Cell<bool> = const { Cell::new(true) };
    static TERMINAL_COLORS: Cell<Option<lumen_terminal::terminal::TerminalColors>> =
        const { Cell::new(None) };
    static HIGH_CONTRAST: Cell<bool> = const { Cell::new(false) };
    /// Active custom theme and the leaked tokens for it (clicked only when the file changes).
    static CUSTOM: RefCell<(Option<crate::state::ThemeFile>, Option<&'static ThemeTokens>)> =
        const { RefCell::new((None, None)) };
}

/// Use the high-contrast token set (the host's High Contrast accessibility setting).
pub(crate) fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.with(|cell| cell.set(on));
}

pub(crate) fn high_contrast() -> bool {
    HIGH_CONTRAST.with(Cell::get)
}

/// Parse `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` into a colour.
fn parse_theme_color(text: &str) -> Option<Color> {
    let trimmed = text.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !(hex.len() == 3 || hex.len() == 4 || hex.len() == 6 || hex.len() == 8)
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let pair = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let digit = |at: usize| {
        u8::from_str_radix(&hex[at..at + 1], 16)
            .ok()
            .map(|v| v * 17)
    };
    match hex.len() {
        3 | 4 => Some(Color::rgba(
            digit(0)?,
            digit(1)?,
            digit(2)?,
            if hex.len() == 4 { digit(3)? } else { 255 },
        )),
        _ => Some(Color::rgba(
            pair(0)?,
            pair(2)?,
            pair(4)?,
            if hex.len() == 8 { pair(6)? } else { 255 },
        )),
    }
}

/// Apply a custom theme file over the built-in dark/light tokens. Called from the view once a
/// frame; identical themes cost one comparison and no allocation.
pub(crate) fn set_custom_theme(theme: Option<&crate::state::ThemeFile>) {
    CUSTOM.with(|cell| {
        let mut cell = cell.borrow_mut();
        let same = match (&cell.0, theme) {
            (None, None) => true,
            (Some(current), Some(next)) => current == next,
            _ => false,
        };
        if same {
            return;
        }
        let Some(theme) = theme else {
            *cell = (None, None);
            return;
        };
        let mut tokens = if theme.dark {
            ThemeTokens::dark()
        } else {
            ThemeTokens::light()
        };
        for (key, value) in theme_keys(theme) {
            let Some(color) = parse_theme_color(value) else {
                continue;
            };
            apply_token(&mut tokens, key, color);
        }
        let leaked: &'static ThemeTokens = Box::leak(Box::new(tokens));
        *cell = (Some(theme.clone()), Some(leaked));
    });
}

fn apply_token(tokens: &mut ThemeTokens, key: &str, color: Color) {
    match key {
        "surface" => tokens.surface = color,
        "surface_raised" => tokens.surface_raised = color,
        "surface_side" => tokens.surface_side = color,
        "surface_frame" => tokens.surface_frame = color,
        "fill" => tokens.fill = color,
        "selected" => tokens.selected = color,
        "hover" => tokens.hover = color,
        "wash" => tokens.wash = color,
        "border" => tokens.border = color,
        "border_raised" => tokens.border_raised = color,
        "border_strong" => tokens.border_strong = color,
        "ring" => tokens.ring = color,
        "text" => tokens.text = color,
        "text_body" => tokens.text_body = color,
        "text_muted" => tokens.text_muted = color,
        "text_subtle" => tokens.text_subtle = color,
        "accent" => tokens.accent = color,
        "on_accent" => tokens.on_accent = color,
        "danger" => tokens.danger = color,
        "on_danger" => tokens.on_danger = color,
        "success" => tokens.success = color,
        "warning" => tokens.warning = color,
        "info" => tokens.info = color,
        "important" => tokens.important = color,
        "diff_added" => tokens.diff_added = color,
        "diff_removed" => tokens.diff_removed = color,
        "code_keyword" => tokens.code_keyword = color,
        "code_string" => tokens.code_string = color,
        "code_number" => tokens.code_number = color,
        "code_comment" => tokens.code_comment = color,
        "code_function" => tokens.code_function = color,
        "code_control" => tokens.code_control = color,
        "code_variable" => tokens.code_variable = color,
        "code_constant" => tokens.code_constant = color,
        "code_type" => tokens.code_type = color,
        _ => {}
    }
}

/// Select the terminal colours for this thread's frame.
pub(crate) fn set_terminal_colors(colors: lumen_terminal::terminal::TerminalColors) {
    TERMINAL_COLORS.with(|slot| slot.set(Some(colors)));
}

fn active_terminal_colors() -> lumen_terminal::terminal::TerminalColors {
    TERMINAL_COLORS.with(Cell::get).unwrap_or_default()
}

/// Terminal page background from the active scheme.
pub(crate) fn terminal_bg() -> Color {
    let (r, g, b) = active_terminal_colors().background;
    Color::rgb(r, g, b)
}

/// Terminal default foreground from the active scheme.
pub(crate) fn terminal_fg() -> Color {
    let (r, g, b) = active_terminal_colors().foreground;
    Color::rgb(r, g, b)
}

pub(crate) fn set_dark(dark: bool) {
    DARK_MODE.with(|mode| mode.set(dark));
}

pub(crate) fn is_dark() -> bool {
    DARK_MODE.with(Cell::get)
}

/// Geometry constants shared with `lumen_core::layout`: these re-export those the view uses.
pub(crate) use lumen_core::layout::{APP_HEADER_H, CHAT_MAX_WIDTH, RAIL_W, STATUS_H, TAB_STRIP_H};
pub(crate) const PILL_H: f32 = 26.0;
/// Corner radius scale (px), from the smallest chip to the largest panel.
pub(crate) const RADIUS_XS: f32 = 4.0;
pub(crate) const RADIUS_SM: f32 = 6.0;
pub(crate) const RADIUS_MD: f32 = 8.0;
pub(crate) const RADIUS_LG: f32 = 10.0;
pub(crate) const RADIUS_XL: f32 = 14.0;
pub(crate) const RADIUS_2XL: f32 = 18.0;
pub(crate) const COMPOSER_FIELD_RADIUS: f32 = RADIUS_XL;
pub(crate) const SHELL_CARD_RADIUS: f32 = RADIUS_MD;

fn mix_channel(a: u8, b: u8, percent: f32) -> u8 {
    let p = percent.clamp(0.0, 100.0);
    (f32::from(a) * p / 100.0 + f32::from(b) * (100.0 - p) / 100.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// `color-mix(in srgb, fg PERCENT%, base)` for opaque colors.
pub(crate) fn mix(fg: Color, base: Color, percent: f32) -> Color {
    Color::rgb(
        mix_channel(fg.r, base.r, percent),
        mix_channel(fg.g, base.g, percent),
        mix_channel(fg.b, base.b, percent),
    )
}

pub(crate) fn mix_alpha(fg: Color, percent: f32, alpha: u8) -> Color {
    let p = percent.clamp(0.0, 100.0);
    let out_alpha = (f32::from(alpha) * p / 100.0).round().clamp(0.0, 255.0) as u8;
    Color::rgba(fg.r, fg.g, fg.b, out_alpha)
}

/// The candidate ink with the highest contrast on `fill`; text on a state fill must never
/// hard-code white or black.
pub(crate) fn readable_ink(fill: Color, candidates: &[Color]) -> Color {
    let mut best = candidates
        .first()
        .copied()
        .unwrap_or(Color::rgb(255, 255, 255));
    for &candidate in candidates {
        if contrast_ratio(candidate, fill) > contrast_ratio(best, fill) {
            best = candidate;
        }
    }
    best
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ThemeTokens {
    pub dark: bool,
    // Surfaces: the work, what floats or is a card, side panels, the frame around the work.
    pub surface: Color,
    pub surface_raised: Color,
    pub surface_side: Color,
    pub surface_frame: Color,
    /// A quiet solid fill: secondary buttons, user messages, inline code.
    pub fill: Color,
    /// A selected row or option.
    pub selected: Color,
    /// Translucent tint under the pointer.
    pub hover: Color,
    /// Translucent tint of a field or a pill that has no edge of its own.
    pub wash: Color,
    /// Separators. Decoration, not held to a contrast.
    pub border: Color,
    /// Edges of popovers, menus and outline buttons. Decoration, the label names the control.
    pub border_raised: Color,
    /// The edge a control is recognised by: fields, checkboxes, an off switch. 3:1.
    pub border_strong: Color,
    /// Focus ring. 3:1 against what is on both sides of it.
    pub ring: Color,
    pub text: Color,
    /// Running text of chat and code.
    pub text_body: Color,
    pub text_muted: Color,
    pub text_subtle: Color,
    /// The primary action: the ink of the Lumen mark.
    pub accent: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub on_danger: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub important: Color,
    // Diff washes
    pub diff_added: Color,
    pub diff_removed: Color,
    // Syntax colours (used when no plugin theme is active)
    pub code_keyword: Color,
    pub code_string: Color,
    pub code_number: Color,
    pub code_comment: Color,
    pub code_function: Color,
    pub code_control: Color,
    pub code_variable: Color,
    pub code_constant: Color,
    pub code_type: Color,
}

static DARK_TOKENS: LazyLock<ThemeTokens> = LazyLock::new(ThemeTokens::dark);
static LIGHT_TOKENS: LazyLock<ThemeTokens> = LazyLock::new(ThemeTokens::light);
static DARK_HC_TOKENS: LazyLock<ThemeTokens> =
    LazyLock::new(|| ThemeTokens::dark().high_contrast());
static LIGHT_HC_TOKENS: LazyLock<ThemeTokens> =
    LazyLock::new(|| ThemeTokens::light().high_contrast());

pub(crate) fn tokens() -> &'static ThemeTokens {
    if high_contrast() {
        return if is_dark() {
            &DARK_HC_TOKENS
        } else {
            &LIGHT_HC_TOKENS
        };
    }
    if let Some(custom) = CUSTOM.with(|cell| cell.borrow().1) {
        return custom;
    }
    if is_dark() {
        &DARK_TOKENS
    } else {
        &LIGHT_TOKENS
    }
}

/// Foreground alpha helper (exact UI alpha byte).
pub(crate) fn fg_u8(alpha: u8) -> Color {
    let t = tokens();
    Color::rgba(t.text.r, t.text.g, t.text.b, alpha)
}

/// Active tab pill fill mixed over the strip surface.
pub(crate) fn tab_active_over(base: Color) -> Color {
    let token = tokens();
    mix(token.text, base, if token.dark { 20.0 } else { 14.0 })
}

#[path = "theme_tokens_scale.rs"]
mod scale;
pub(crate) use scale::*;
#[path = "theme_tokens_contrast.rs"]
mod contrast;
#[path = "theme_tokens_legacy.rs"]
mod legacy;
use legacy::theme_keys;
#[path = "theme_tokens_motion.rs"]
pub(crate) mod motion;
#[path = "theme_tokens_palette.rs"]
mod palette;

#[cfg(test)]
#[path = "theme_tokens_tests.rs"]
mod tests;
