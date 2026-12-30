//! Design tokens for the native Lumen UI: colours, geometry and radii.
//!
//! Light/dark palettes are selected by a per-thread mode flag set from Lumen state (the UI
//! builds and renders on one thread, and per-thread storage keeps parallel tests independent).

use std::cell::{Cell, RefCell};
use std::sync::LazyLock;

use lumen_framework::Color;

thread_local! {
    static DARK_MODE: Cell<bool> = const { Cell::new(true) };
    static TERMINAL_COLORS: Cell<Option<lumen_terminal::terminal::TerminalColors>> =
        const { Cell::new(None) };
    static COMPACT_DENSITY: Cell<bool> = const { Cell::new(false) };
    static HIGH_CONTRAST: Cell<bool> = const { Cell::new(false) };
    /// Active custom theme and the leaked tokens for it (clicked only when the file changes).
    static CUSTOM: RefCell<(Option<crate::state::ThemeFile>, Option<&'static ThemeTokens>)> =
        const { RefCell::new((None, None)) };
}

/// Set the app-wide compact density used by list and chrome rows.
pub(crate) fn set_density(compact: bool) {
    COMPACT_DENSITY.with(|cell| cell.set(compact));
}

/// Use the high-contrast token set (the host's High Contrast accessibility setting).
pub(crate) fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.with(|cell| cell.set(on));
}

pub(crate) fn high_contrast() -> bool {
    HIGH_CONTRAST.with(Cell::get)
}

pub(crate) fn compact_density() -> bool {
    COMPACT_DENSITY.with(Cell::get)
}

/// Height chosen by the current density.
pub(crate) fn dense(comfortable: f32, compact: f32) -> f32 {
    if compact_density() {
        compact
    } else {
        comfortable
    }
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
        for (key, value) in &theme.colors {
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
        "background" => tokens.background = color,
        "foreground" => tokens.foreground = color,
        "card" => tokens.card = color,
        "popover" => tokens.popover = color,
        "popover_foreground" => tokens.popover_foreground = color,
        "panel_surface" => tokens.panel_surface = color,
        "panel_border" => tokens.panel_border = color,
        "menu_border" => tokens.menu_border = color,
        "primary" => tokens.primary = color,
        "primary_foreground" => tokens.primary_foreground = color,
        "secondary" => tokens.secondary = color,
        "secondary_foreground" => tokens.secondary_foreground = color,
        "muted_foreground" => tokens.muted_foreground = color,
        "accent" => tokens.accent = color,
        "accent_foreground" => tokens.accent_foreground = color,
        "border" => tokens.border = color,
        "input" => tokens.input = color,
        "ring" => tokens.ring = color,
        "destructive" => tokens.destructive = color,
        "destructive_foreground" => tokens.destructive_foreground = color,
        "success" => tokens.success = color,
        "warning_text" => tokens.warning_text = color,
        "sidebar" => tokens.sidebar = color,
        "sidebar_border" => tokens.sidebar_border = color,
        "callout_note" => tokens.callout_note = color,
        "callout_important" => tokens.callout_important = color,
        "editor_surface" => tokens.editor_surface = color,
        "floating_border" => tokens.floating_border = color,
        "menu_separator" => tokens.menu_separator = color,
        "dialog_surface" => tokens.dialog_surface = color,
        "sidebar_foreground" => tokens.sidebar_foreground = color,
        "sidebar_accent" => tokens.sidebar_accent = color,
        "sidebar_ring" => tokens.sidebar_ring = color,
        "worktree_sidebar_accent_foreground" => {
            tokens.worktree_sidebar_accent_foreground = color;
        }
        "worktree_sidebar_ring" => tokens.worktree_sidebar_ring = color,
        "tab_strip_divider" => tokens.tab_strip_divider = color,
        "worktree_sidebar" => tokens.worktree_sidebar = color,
        "worktree_sidebar_foreground" => tokens.worktree_sidebar_foreground = color,
        "worktree_sidebar_accent" => tokens.worktree_sidebar_accent = color,
        "worktree_sidebar_border" => tokens.worktree_sidebar_border = color,
        "worktree_sidebar_section_divider" => tokens.worktree_sidebar_section_divider = color,
        "shell_frame" => tokens.shell_frame = color,
        "split_divider" => tokens.split_divider = color,
        "split_divider_hover" => tokens.split_divider_hover = color,
        "control_off" => tokens.control_off = color,
        "tab_hover" => tokens.tab_hover = color,
        "tab_inactive_foreground" => tokens.tab_inactive_foreground = color,
        "tab_active_foreground" => tokens.tab_active_foreground = color,
        "explorer_selected" => tokens.explorer_selected = color,
        "explorer_hover" => tokens.explorer_hover = color,
        "chat_canvas" => tokens.chat_canvas = color,
        "chat_sheet" => tokens.chat_sheet = color,
        "chat_hint" => tokens.chat_hint = color,
        "chat_selection" => tokens.chat_selection = color,
        "chat_foreground" => tokens.chat_foreground = color,
        "chat_foreground_strong" => tokens.chat_foreground_strong = color,
        "chat_foreground_faint" => tokens.chat_foreground_faint = color,
        "chat_user_surface" => tokens.chat_user_surface = color,
        "chat_user_border" => tokens.chat_user_border = color,
        "chat_code_surface" => tokens.chat_code_surface = color,
        "chat_code_foreground" => tokens.chat_code_foreground = color,
        "chat_code_border" => tokens.chat_code_border = color,
        "chat_inline_code_surface" => tokens.chat_inline_code_surface = color,
        "chat_inline_code_border" => tokens.chat_inline_code_border = color,
        "chat_composer_surface" => tokens.chat_composer_surface = color,
        "chat_composer_border" => tokens.chat_composer_border = color,
        "chat_focus_ring" => tokens.chat_focus_ring = color,
        "chat_unread" => tokens.chat_unread = color,
        "diff_added_background" => tokens.diff_added_background = color,
        "diff_added_gutter" => tokens.diff_added_gutter = color,
        "diff_added_emphasis" => tokens.diff_added_emphasis = color,
        "diff_removed_background" => tokens.diff_removed_background = color,
        "diff_removed_gutter" => tokens.diff_removed_gutter = color,
        "diff_removed_emphasis" => tokens.diff_removed_emphasis = color,
        "search_match" => tokens.search_match = color,
        "search_match_active" => tokens.search_match_active = color,
        "code_keyword" => tokens.code_keyword = color,
        "code_string" => tokens.code_string = color,
        "code_number" => tokens.code_number = color,
        "code_comment" => tokens.code_comment = color,
        "code_function" => tokens.code_function = color,
        "terminal_background" => tokens.terminal_background = color,
        "terminal_foreground" => tokens.terminal_foreground = color,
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
/// Corner radius scale (px): `rounded`, `rounded-sm`, `rounded-md`, `rounded-lg`,
/// `rounded-xl` and `rounded-2xl`.
pub(crate) const RADIUS_XS: f32 = 4.0;
pub(crate) const RADIUS_SM: f32 = 6.0;
pub(crate) const RADIUS_MD: f32 = 8.0;
pub(crate) const RADIUS_LG: f32 = 10.0;
pub(crate) const RADIUS_XL: f32 = 14.0;
#[allow(
    dead_code,
    reason = "design-token step documented and covered by tests"
)]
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

fn relative_luminance(color: Color) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = f32::from(value) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG 2.x contrast ratio of two opaque colours.
pub(crate) fn contrast_ratio(a: Color, b: Color) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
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

/// Composite a translucent colour over an opaque base (CSS `background-clip: border-box`
/// flattening for a border painted over the box's own fill).
fn over(fg: Color, base: Color) -> Color {
    mix(fg, base, f32::from(fg.a) / 2.55)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ThemeTokens {
    pub dark: bool,
    // Core surfaces
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub popover: Color,
    pub popover_foreground: Color,
    pub panel_surface: Color,
    pub panel_border: Color,
    pub menu_border: Color,
    // Interactive / semantic
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    pub secondary_foreground: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    pub accent_foreground: Color,
    pub border: Color,
    pub input: Color,
    pub ring: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub success: Color,
    pub warning_text: Color,
    pub sidebar: Color,
    pub sidebar_foreground: Color,
    pub sidebar_border: Color,
    pub sidebar_accent: Color,
    pub sidebar_ring: Color,
    pub callout_note: Color,
    pub callout_important: Color,
    pub editor_surface: Color,
    pub floating_border: Color,
    pub menu_separator: Color,
    pub dialog_surface: Color,
    // Sidebar / shell
    pub worktree_sidebar: Color,
    pub worktree_sidebar_foreground: Color,
    pub worktree_sidebar_accent: Color,
    pub worktree_sidebar_accent_foreground: Color,
    pub worktree_sidebar_border: Color,
    pub worktree_sidebar_ring: Color,
    pub worktree_sidebar_section_divider: Color,
    pub shell_frame: Color,
    pub split_divider: Color,
    pub split_divider_hover: Color,
    /// Track of a switch that is off: 3:1 against the surfaces it sits on and against its
    /// thumb (WCAG 2.2 SC 1.4.11).
    pub control_off: Color,
    // Tabs
    pub tab_hover: Color,
    pub tab_inactive_foreground: Color,
    pub tab_active_foreground: Color,
    pub tab_strip_divider: Color,
    // Rows
    pub explorer_selected: Color,
    pub explorer_hover: Color,
    // Chat
    pub chat_canvas: Color,
    pub chat_sheet: Color,
    pub chat_foreground: Color,
    pub chat_foreground_strong: Color,
    pub chat_foreground_faint: Color,
    pub chat_hint: Color,
    pub chat_selection: Color,
    pub chat_user_surface: Color,
    pub chat_user_border: Color,
    pub chat_code_surface: Color,
    pub chat_code_foreground: Color,
    pub chat_code_border: Color,
    pub chat_inline_code_surface: Color,
    pub chat_inline_code_border: Color,
    pub chat_composer_surface: Color,
    pub chat_composer_border: Color,
    pub chat_focus_ring: Color,
    pub chat_unread: Color,
    // Git / diff
    pub diff_added_background: Color,
    pub diff_added_gutter: Color,
    pub diff_added_emphasis: Color,
    pub diff_removed_background: Color,
    pub diff_removed_gutter: Color,
    pub diff_removed_emphasis: Color,
    pub search_match: Color,
    pub search_match_active: Color,
    // Syntax colours (stock fallback when no plugin theme is active)
    pub code_keyword: Color,
    pub code_string: Color,
    pub code_number: Color,
    pub code_comment: Color,
    pub code_function: Color,
    // Terminal (Ghostty Default Style Dark / Builtin Tango Light)
    pub terminal_background: Color,
    pub terminal_foreground: Color,
}

impl ThemeTokens {
    pub(crate) fn dark() -> Self {
        let background = Color::rgb(0x0a, 0x0a, 0x0a);
        let foreground = Color::rgb(0xf0, 0xf0, 0xf0);
        let muted_fg = Color::rgb(0xac, 0xac, 0xac);
        let card = Color::rgb(0x17, 0x17, 0x17);
        let chat_canvas = Color::rgb(0x15, 0x15, 0x15); // rendered mix(foreground 5%, background)
        let chat_foreground = mix(foreground, chat_canvas, 88.0);
        let chat_strong = mix(foreground, chat_canvas, 98.0);
        let chat_faint = mix(muted_fg, chat_canvas, 83.0);
        let chat_composer_surface = mix(foreground, chat_canvas, 4.0); // #1e1e1e
        // --chat-composer-border: color-mix(foreground 9%, transparent).
        let chat_composer_border = Color::rgba(foreground.r, foreground.g, foreground.b, 48);
        // The inline-code border (8% foreground) paints over the inline-code fill (6%), so
        // flatten the pair into one opaque stroke.
        let inline_code_surface = mix(foreground, chat_canvas, 6.0);
        let inline_code_border = over(
            Color::rgba(foreground.r, foreground.g, foreground.b, 20),
            inline_code_surface,
        );
        let accent = Color::rgb(0x40, 0x40, 0x40);
        let worktree = Color::rgb(0x2a, 0x2a, 0x2a);
        let sidebar = Color::rgb(0x17, 0x17, 0x17);
        let border = Color::rgba(255, 255, 255, 18);
        let note = Color::rgb(0x44, 0x93, 0xf8);
        let dialog_surface = Color::rgb(sidebar.r, sidebar.g, sidebar.b);
        let diff_added = Color::rgb(0x81, 0xb8, 0x8b);
        let diff_removed = Color::rgb(0xc7, 0x4e, 0x39);
        Self {
            dark: true,
            background,
            foreground,
            card,
            popover: card,
            popover_foreground: foreground,
            panel_surface: Color::rgb(31, 31, 35),
            panel_border: Color::rgba(255, 255, 255, 56),
            menu_border: Color::rgba(255, 255, 255, 23),
            primary: Color::rgb(0xe5, 0xe5, 0xe5),
            primary_foreground: Color::rgb(0x17, 0x17, 0x17),
            secondary: Color::rgb(0x26, 0x26, 0x26),
            secondary_foreground: foreground,
            muted_foreground: muted_fg,
            accent,
            accent_foreground: foreground,
            border,
            input: Color::rgba(255, 255, 255, 38),
            ring: Color::rgb(0x73, 0x73, 0x73),
            destructive: Color::rgb(0xff, 0x65, 0x68),
            destructive_foreground: Color::rgb(0x45, 0x0a, 0x0a),
            success: Color::rgb(0x86, 0xef, 0xac),
            warning_text: Color::rgb(0xea, 0xb3, 0x08),
            sidebar,
            sidebar_foreground: foreground,
            sidebar_border: border,
            sidebar_accent: Color::rgb(0x26, 0x26, 0x26),
            sidebar_ring: Color::rgb(0x52, 0x52, 0x52),
            callout_note: note,
            callout_important: Color::rgb(0xab, 0x7d, 0xf8),
            editor_surface: Color::rgb(0x1e, 0x1e, 0x1e),
            floating_border: Color::rgba(255, 255, 255, 36),
            menu_separator: Color::rgba(255, 255, 255, 26),
            dialog_surface,
            worktree_sidebar: worktree,
            worktree_sidebar_foreground: foreground,
            worktree_sidebar_accent: Color::rgb(0x35, 0x35, 0x35),
            worktree_sidebar_accent_foreground: foreground,
            worktree_sidebar_border: border,
            worktree_sidebar_ring: Color::rgb(0x73, 0x73, 0x73),
            worktree_sidebar_section_divider: Color::rgba(255, 255, 255, 36),
            shell_frame: worktree,
            split_divider: Color::rgb(0x71, 0x71, 0x7a),
            split_divider_hover: Color::rgb(0xa1, 0xa1, 0xaa),
            control_off: Color::rgb(0x80, 0x80, 0x80),
            tab_hover: Color::rgba(foreground.r, foreground.g, foreground.b, 15),
            tab_inactive_foreground: muted_fg,
            tab_active_foreground: foreground,
            tab_strip_divider: Color::rgba(255, 255, 255, 41),
            explorer_selected: mix_alpha(accent, 70.0, 255),
            explorer_hover: mix_alpha(accent, 80.0, 255),
            chat_canvas,
            chat_sheet: mix(foreground, chat_canvas, 3.0),
            chat_foreground,
            chat_foreground_strong: chat_strong,
            chat_foreground_faint: chat_faint,
            chat_hint: mix(chat_faint, chat_canvas, 67.0),
            chat_selection: mix(note, chat_canvas, 40.0),
            chat_user_surface: mix(foreground, chat_canvas, 7.0),
            chat_user_border: Color::rgba(foreground.r, foreground.g, foreground.b, 15),
            chat_code_surface: mix(foreground, chat_canvas, 3.5),
            chat_code_foreground: mix(foreground, chat_canvas, 85.0),
            chat_code_border: Color::rgba(foreground.r, foreground.g, foreground.b, 18),
            chat_inline_code_surface: inline_code_surface,
            chat_inline_code_border: inline_code_border,
            chat_composer_surface,
            chat_composer_border,
            chat_focus_ring: mix(foreground, chat_canvas, 50.0),
            // --chat-unread / --chat-warning mix 70% token toward the chat foreground.
            chat_unread: mix(note, foreground, 70.0),
            diff_added_background: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 41),
            diff_added_gutter: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 77),
            diff_added_emphasis: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 51),
            diff_removed_background: Color::rgba(
                diff_removed.r,
                diff_removed.g,
                diff_removed.b,
                46,
            ),
            diff_removed_gutter: Color::rgba(diff_removed.r, diff_removed.g, diff_removed.b, 82),
            diff_removed_emphasis: Color::rgba(diff_removed.r, diff_removed.g, diff_removed.b, 51),
            search_match: Color::rgb(0xfa, 0xcc, 0x15),
            search_match_active: Color::rgb(0xfb, 0x92, 0x3c),
            code_keyword: Color::rgb(0x56, 0x9c, 0xd6),
            code_string: Color::rgb(0xce, 0x91, 0x78),
            code_number: Color::rgb(0xb5, 0xce, 0xa8),
            code_comment: Color::rgb(0x6a, 0x99, 0x55),
            code_function: Color::rgb(0xdc, 0xdc, 0xaa),
            terminal_background: Color::rgb(0x28, 0x2c, 0x34),
            terminal_foreground: Color::rgb(0xff, 0xff, 0xff),
        }
    }

    pub(crate) fn light() -> Self {
        let background = Color::rgb(0xff, 0xff, 0xff);
        let foreground = Color::rgb(0x0a, 0x0a, 0x0a);
        // 4.5:1 also on the grey fills muted text sits on (#e5e5e5 fields, selected rows).
        let muted_fg = Color::rgb(0x63, 0x63, 0x63);
        let card = Color::rgb(0xff, 0xff, 0xff);
        let chat_canvas = background;
        let chat_foreground = mix(foreground, chat_canvas, 88.0);
        let chat_strong = mix(foreground, chat_canvas, 98.0);
        let chat_faint = mix(muted_fg, chat_canvas, 100.0);
        let chat_composer_surface = chat_canvas;
        let chat_composer_border = Color::rgba(foreground.r, foreground.g, foreground.b, 48);
        // The inline-code border (9% foreground) paints over the inline-code fill (4%).
        let inline_code_surface = mix(foreground, chat_canvas, 4.0);
        let inline_code_border = over(
            Color::rgba(foreground.r, foreground.g, foreground.b, 23),
            inline_code_surface,
        );
        let accent = Color::rgb(0xf5, 0xf5, 0xf5);
        let worktree = Color::rgb(0xf5, 0xf5, 0xf5);
        let sidebar = Color::rgb(0xfa, 0xfa, 0xfa);
        let border = Color::rgb(0xe5, 0xe5, 0xe5);
        let note = Color::rgb(0x09, 0x69, 0xda);
        let dialog_surface = Color::rgb(background.r, background.g, background.b);
        let diff_added = Color::rgb(0x58, 0x7c, 0x0c);
        let diff_removed = Color::rgb(0xad, 0x07, 0x07);
        Self {
            dark: false,
            background,
            foreground,
            card,
            popover: card,
            popover_foreground: foreground,
            panel_surface: Color::rgb(0xff, 0xff, 0xff),
            panel_border: Color::rgba(0, 0, 0, 56),
            menu_border: Color::rgba(0, 0, 0, 18),
            primary: Color::rgb(0x17, 0x17, 0x17),
            primary_foreground: Color::rgb(0xfa, 0xfa, 0xfa),
            secondary: Color::rgb(0xf5, 0xf5, 0xf5),
            secondary_foreground: Color::rgb(0x17, 0x17, 0x17),
            muted_foreground: muted_fg,
            accent,
            accent_foreground: Color::rgb(0x17, 0x17, 0x17),
            border,
            input: Color::rgb(0xe5, 0xe5, 0xe5),
            // 3:1 on white and on the #e5e5e5 border of an unfocused field.
            ring: Color::rgb(0x73, 0x73, 0x73),
            // Darkened from #e40014 so destructive text clears 4.5:1 on the #f5f5f5 sidebar.
            destructive: Color::rgb(0xdc, 0x00, 0x13),
            destructive_foreground: Color::rgb(0xff, 0xff, 0xff),
            success: Color::rgb(0x14, 0x76, 0x38),
            warning_text: mix(Color::rgb(0xca, 0x8a, 0x04), foreground, 70.0),
            sidebar,
            sidebar_foreground: foreground,
            sidebar_border: border,
            sidebar_accent: Color::rgb(0xf5, 0xf5, 0xf5),
            sidebar_ring: Color::rgb(0x73, 0x73, 0x73),
            callout_note: note,
            callout_important: Color::rgb(0x82, 0x50, 0xdf),
            editor_surface: Color::rgb(0xff, 0xff, 0xff),
            floating_border: Color::rgba(0, 0, 0, 36),
            menu_separator: Color::rgba(0, 0, 0, 18),
            dialog_surface,
            worktree_sidebar: worktree,
            worktree_sidebar_foreground: foreground,
            worktree_sidebar_accent: Color::rgb(0xea, 0xea, 0xea),
            worktree_sidebar_accent_foreground: Color::rgb(0x17, 0x17, 0x17),
            worktree_sidebar_border: border,
            worktree_sidebar_ring: Color::rgb(0x73, 0x73, 0x73),
            worktree_sidebar_section_divider: Color::rgb(0xd4, 0xd4, 0xd8),
            shell_frame: worktree,
            split_divider: Color::rgb(0x86, 0x86, 0x90),
            split_divider_hover: Color::rgb(0x71, 0x71, 0x7a),
            control_off: Color::rgb(0x80, 0x80, 0x80),
            tab_hover: Color::rgba(foreground.r, foreground.g, foreground.b, 13),
            tab_inactive_foreground: muted_fg,
            tab_active_foreground: foreground,
            tab_strip_divider: border,
            explorer_selected: mix(foreground, accent, 8.0),
            explorer_hover: mix(foreground, accent, 10.0),
            chat_canvas,
            chat_sheet: chat_canvas,
            chat_foreground,
            chat_foreground_strong: chat_strong,
            chat_foreground_faint: chat_faint,
            chat_hint: mix(chat_faint, chat_canvas, 72.0),
            chat_selection: mix(note, chat_canvas, 30.0),
            chat_user_surface: mix(foreground, chat_canvas, 4.0),
            chat_user_border: Color::rgba(foreground.r, foreground.g, foreground.b, 18),
            chat_code_surface: mix(foreground, chat_canvas, 2.0),
            chat_code_foreground: mix(foreground, chat_canvas, 85.0),
            chat_code_border: Color::rgba(foreground.r, foreground.g, foreground.b, 18),
            chat_inline_code_surface: inline_code_surface,
            chat_inline_code_border: inline_code_border,
            chat_composer_surface,
            chat_composer_border,
            chat_focus_ring: mix(foreground, chat_canvas, 50.0),
            chat_unread: mix(note, foreground, 70.0),
            diff_added_background: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 33),
            diff_added_gutter: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 66),
            diff_added_emphasis: Color::rgba(diff_added.r, diff_added.g, diff_added.b, 38),
            diff_removed_background: Color::rgba(
                diff_removed.r,
                diff_removed.g,
                diff_removed.b,
                28,
            ),
            diff_removed_gutter: Color::rgba(diff_removed.r, diff_removed.g, diff_removed.b, 56),
            diff_removed_emphasis: Color::rgba(diff_removed.r, diff_removed.g, diff_removed.b, 38),
            search_match: Color::rgb(0xfa, 0xcc, 0x15),
            search_match_active: Color::rgb(0xfb, 0x92, 0x3c),
            code_keyword: Color::rgb(0x00, 0x00, 0xff),
            code_string: Color::rgb(0xa3, 0x15, 0x15),
            // Light+ hues, darkened to clear 4.5:1 on code surfaces, diff washes and the
            // selection.
            code_number: Color::rgb(0x0a, 0x6b, 0x47),
            code_comment: Color::rgb(0x00, 0x6d, 0x00),
            code_function: Color::rgb(0x74, 0x5a, 0x22),
            terminal_background: Color::rgb(0xff, 0xff, 0xff),
            terminal_foreground: Color::rgb(0x2e, 0x34, 0x34),
        }
    }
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
    Color::rgba(t.foreground.r, t.foreground.g, t.foreground.b, alpha)
}

/// Active tab pill fill mixed over the strip surface (`--tab-active` against its `--tab-active-base`).
pub(crate) fn tab_active_over(base: Color) -> Color {
    let token = tokens();
    mix(token.foreground, base, if token.dark { 20.0 } else { 14.0 })
}

#[path = "theme_tokens_scale.rs"]
mod scale;
pub(crate) use scale::*;
#[path = "theme_tokens_contrast.rs"]
mod contrast;
#[path = "theme_tokens_motion.rs"]
pub(crate) mod motion;

#[cfg(test)]
#[path = "theme_tokens_tests.rs"]
mod tests;
