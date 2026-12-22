//! Colour, size and radius tokens of the view layer: thin wrappers over the active `theme_tokens` tokens, layout constants and alpha steps.

use crate::state::CenterTab;
use crate::view::prelude::*;

pub(super) fn t() -> &'static crate::theme_tokens::ThemeTokens {
    crate::theme_tokens::tokens()
}

pub(super) fn bg() -> Color {
    t().shell_frame
}

pub(super) fn canvas() -> Color {
    t().background
}

pub(super) fn chat_canvas() -> Color {
    t().chat_canvas
}

pub(super) fn tab_active_for(base: Color) -> Color {
    crate::theme_tokens::tab_active_over(base)
}

pub(super) fn center_surface(state: &State) -> Color {
    match state.panels().center_tab {
        CenterTab::Chat => chat_canvas(),
        CenterTab::Terminal => crate::theme_tokens::terminal_bg(),
        CenterTab::Settings
        | CenterTab::Inbox
        | CenterTab::Tasks
        | CenterTab::PullRequest
        | CenterTab::Editor
        | CenterTab::Diff
        | CenterTab::Browser => canvas(),
    }
}

/// The terminal pane surface the tab strip paints while a terminal tab is active: the scheme's
/// background when it agrees with the app mode (`data-terminal-pane-scheme`), else the canvas.
fn terminal_strip_surface() -> Color {
    let bg = crate::theme_tokens::terminal_bg();
    let luma = 0.299 * f32::from(bg.r) + 0.587 * f32::from(bg.g) + 0.114 * f32::from(bg.b);
    if crate::theme_tokens::is_dark() == (luma < 128.0) {
        bg
    } else {
        canvas()
    }
}

pub(super) fn header_surface(state: &State) -> Color {
    match state.panels().center_tab {
        CenterTab::Chat => canvas(),
        CenterTab::Terminal => terminal_strip_surface(),
        CenterTab::Settings
        | CenterTab::Inbox
        | CenterTab::Tasks
        | CenterTab::PullRequest
        | CenterTab::Editor
        | CenterTab::Diff
        | CenterTab::Browser => canvas(),
    }
}

/// Fill of the pane that hosts the file viewer and the diff: the canvas in the centre, the
/// inspector surface while they live in the side panel.
pub(super) fn viewer_host_surface(state: &State) -> Color {
    if state.editor_in_centre() {
        canvas()
    } else {
        inspector_surface()
    }
}

pub(super) fn sidebar_surface() -> Color {
    t().worktree_sidebar
}

pub(super) fn inspector_surface() -> Color {
    t().sidebar
}

/// Border of a form control. The web paints `dark:bg-input/30` under the border box, so the rim
/// is the input wash over that fill over the card: composite it here, because the renderer's
/// border replaces the fill instead of lying over it.
pub(super) fn control_border() -> Color {
    let input = t().input;
    if !t().dark {
        return input;
    }
    let card = t().card;
    let over = |top: [f32; 3], alpha: f32, below: [f32; 3]| {
        [
            top[0] * alpha + below[0] * (1.0 - alpha),
            top[1] * alpha + below[1] * (1.0 - alpha),
            top[2] * alpha + below[2] * (1.0 - alpha),
        ]
    };
    let wash = [f32::from(input.r), f32::from(input.g), f32::from(input.b)];
    let base = [f32::from(card.r), f32::from(card.g), f32::from(card.b)];
    let alpha = f32::from(input.a) / 255.0;
    let fill = over(wash, alpha * 0.3, base);
    let rim = over(wash, alpha, fill);
    Color::rgb(
        rim[0].round() as u8,
        rim[1].round() as u8,
        rim[2].round() as u8,
    )
}

pub(super) fn select_fill() -> Color {
    t().worktree_sidebar_accent
}

pub(super) fn divider() -> Color {
    t().border
}

pub(super) fn divider_strong() -> Color {
    t().worktree_sidebar_section_divider
}

pub(super) fn fg_text() -> Color {
    t().foreground
}

pub(super) fn fg_body() -> Color {
    t().chat_foreground
}

pub(super) fn muted() -> Color {
    t().muted_foreground
}

pub(super) fn dim() -> Color {
    t().chat_foreground_faint
}

pub(super) fn bubble_fill() -> Color {
    t().chat_user_surface
}

pub(super) fn composer_fill() -> Color {
    t().chat_composer_surface
}

pub(super) fn floating_border() -> Color {
    t().floating_border
}

/// Composite a translucent CSS border colour over the box's own background. CSS paints a
/// border over the element's background (`background-clip: border-box`); Lumen strokes
/// borders over the parent surface, so translucent borders are flattened here.
pub(super) fn over(color: Color, base: Color) -> Color {
    let a = f32::from(color.a) / 255.0;
    let ch = |fg: u8, bg: u8| (f32::from(fg) * a + f32::from(bg) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(color.r, base.r),
        ch(color.g, base.g),
        ch(color.b, base.b),
    )
}

pub(super) fn composer_border() -> Color {
    over(t().chat_composer_border, composer_fill())
}

pub(super) fn code_bg() -> Color {
    t().chat_code_surface
}

pub(super) fn code_border() -> Color {
    t().chat_code_border
}

pub(super) fn code_text() -> Color {
    t().chat_code_foreground
}

pub(super) fn inline_code() -> Color {
    t().chat_inline_code_surface
}

pub(super) fn accent() -> Color {
    t().primary
}

pub(super) fn accent_ink() -> Color {
    t().primary_foreground
}

pub(super) fn red() -> Color {
    t().destructive
}

pub(super) fn yellow() -> Color {
    t().warning_text
}

pub(super) fn blue() -> Color {
    t().callout_note
}

pub(super) fn green() -> Color {
    t().success
}

pub(super) fn cyan() -> Color {
    t().callout_note
}

pub(super) fn code_kw() -> Color {
    t().code_keyword
}

pub(super) fn code_str() -> Color {
    t().code_string
}

pub(super) fn code_num() -> Color {
    t().code_number
}

pub(super) fn code_cmt() -> Color {
    t().code_comment
}

pub(super) fn code_fn() -> Color {
    t().code_function
}

/// Dark+/Light+ `keyword.control` (return, if, import ...).
pub(super) fn code_control() -> Color {
    if t().dark {
        Color::rgb(0xc5, 0x86, 0xc0)
    } else {
        Color::rgb(0xaf, 0x00, 0xdb)
    }
}

/// Dark+/Light+ `variable` and property names.
pub(super) fn code_variable() -> Color {
    if t().dark {
        Color::rgb(0x9c, 0xdc, 0xfe)
    } else {
        Color::rgb(0x00, 0x10, 0x80)
    }
}

/// Dark+/Light+ `variable.other.constant` (UPPER_CASE names).
pub(super) fn code_constant() -> Color {
    if t().dark {
        Color::rgb(0x4f, 0xc1, 0xff)
    } else {
        Color::rgb(0x00, 0x70, 0xc1)
    }
}

/// Dark+/Light+ `entity.name.type` (PascalCase names).
pub(super) fn code_type() -> Color {
    if t().dark {
        Color::rgb(0x4e, 0xc9, 0xb0)
    } else {
        Color::rgb(0x26, 0x7f, 0x99)
    }
}

pub(super) const TOPBAR_H: f32 = crate::theme_tokens::APP_HEADER_H;

/// 96px composer card (borders included) + docked gutter 8px top and 16px bottom.
pub(super) const COMPOSER_H: f32 = 120.0;

pub(super) const STATUS_H: f32 = crate::theme_tokens::STATUS_H;

pub(super) const PICKER_ROW_H: f32 = 30.0;

pub(super) const PICKER_ROW_GAP: f32 = 2.0;

/// Padding 24 + header 22 + hairline 1 + first 2px gap.
pub(super) const PICKER_CHROME_H: f32 = 49.0;

/// The 1px shell-card / rail edge: `--worktree-sidebar-border` over the shell frame.
pub(super) fn frame_divider() -> Color {
    over(t().worktree_sidebar_border, sidebar_surface())
}

/// Width of the three window caption buttons (46px each, `assets/main.css` `.window-control`);
/// every header that leaves room for them uses this one number.
pub(super) const WINDOW_CONTROLS_W: f32 = 138.0;

/// Foreground-alpha washes (`fg_u8` steps) shared by hover fills, chips and hairlines.
pub(super) const ALPHA_ROW_HOVER: u8 = 8;
pub(super) const ALPHA_SOFT: u8 = 14;
pub(super) const ALPHA_HOVER: u8 = 18;
pub(super) const ALPHA_HOVER_STRONG: u8 = 20;

/// Opacity of a disabled control's ink (`disabled:opacity-50`).
pub(super) const DISABLED_ALPHA: f32 = 0.5;

/// Spacing scale (px) for gaps and paddings: Tailwind `0.5 .. 8` steps. Values between steps
/// stay literal until a call site is migrated.
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_0_5: f32 = 2.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_1: f32 = 4.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_1_5: f32 = 6.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_2: f32 = 8.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_2_5: f32 = 10.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_3: f32 = 12.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_4: f32 = 16.0;
#[allow(dead_code, reason = "spacing scale adopted as call sites migrate")]
pub(super) const SP_6: f32 = 24.0;

/// Control heights (px): xs / sm / md / lg / xl.
#[allow(
    dead_code,
    reason = "control-height scale adopted as call sites migrate"
)]
pub(super) const CONTROL_H_XS: f32 = 20.0;
#[allow(
    dead_code,
    reason = "control-height scale adopted as call sites migrate"
)]
pub(super) const CONTROL_H_SM: f32 = 24.0;
#[allow(
    dead_code,
    reason = "control-height scale adopted as call sites migrate"
)]
pub(super) const CONTROL_H_MD: f32 = 28.0;
#[allow(
    dead_code,
    reason = "control-height scale adopted as call sites migrate"
)]
pub(super) const CONTROL_H_LG: f32 = 32.0;
#[allow(
    dead_code,
    reason = "control-height scale adopted as call sites migrate"
)]
pub(super) const CONTROL_H_XL: f32 = 36.0;

/// `base` at `alpha` (0..=255): the one helper for a translucent wash of a token colour.
pub(super) fn wash(base: Color, alpha: u8) -> Color {
    Color::rgba(base.r, base.g, base.b, alpha)
}

/// The candidate ink with the best contrast on `fill` (never hard-code white or black on a
/// state fill).
pub(super) fn readable_ink(fill: Color, candidates: &[Color]) -> Color {
    crate::theme_tokens::readable_ink(fill, candidates)
}

/// Corner radii: the `sm/md/lg` steps used by the controls and cards.
// Pressable radius per kind (the hover/focus overlay follows the element's own radii):
//   RADIUS_XS 4  Tailwind `rounded`: status-bar segments, sidebar toggle, tab close, tiny chips
//   RADIUS_SM 6  `rounded-sm`: explorer/file rows, header chips, small icon buttons, segment options
//   RADIUS_MD 8  `rounded-md`: icon-xs buttons, rail items, tabs, search field, disclosure headers
//   RADIUS_LG 10 `rounded-lg`: session rows, agent card, inbox rows, code blocks
//   SHELL_CARD_RADIUS 8: cards/inline action buttons (approval, code actions, sheet close)
//   COMPOSER_FIELD_RADIUS 14, jump-to-latest pill 16, avatars/dots full
//   0: window controls (native rectangles) and viewer line gutters (Monaco rows are square)
pub(super) const RADIUS_XS: f32 = crate::theme_tokens::RADIUS_XS;
pub(super) const RADIUS_SM: f32 = crate::theme_tokens::RADIUS_SM;
pub(super) const RADIUS_MD: f32 = crate::theme_tokens::RADIUS_MD;
pub(super) const RADIUS_LG: f32 = crate::theme_tokens::RADIUS_LG;
#[allow(dead_code, reason = "design-token step for composer and sheet radii")]
pub(super) const RADIUS_XL: f32 = crate::theme_tokens::RADIUS_XL;
#[allow(dead_code, reason = "design-token step documented for view owners")]
pub(super) const RADIUS_2XL: f32 = crate::theme_tokens::RADIUS_2XL;
/// Fully rounded pill ends.
#[allow(dead_code, reason = "design-token step adopted as call sites migrate")]
/// Square corners, stated where a shared control rounds by default.
pub(super) const RADIUS_NONE: f32 = 0.0;
pub(super) const RADIUS_PILL: f32 = 999.0;

/// Font sizes (px) of the chat/shell type scale.
/// `text-3xs` (10px): keycaps and dense two-character chips.
pub(super) const FS_3XS: f32 = 10.0;
pub(super) const FS_TINY: f32 = 11.0;
pub(super) const FS_CAPTION: f32 = 11.5;
pub(super) const FS_SMALL: f32 = 12.0;
pub(super) const FS_LABEL: f32 = 12.5;
pub(super) const FS_BODY: f32 = 13.0;
#[allow(
    dead_code,
    reason = "type-scale steps above body adopted as call sites migrate"
)]
pub(super) const FS_MD: f32 = 14.0;
#[allow(
    dead_code,
    reason = "type-scale steps above body adopted as call sites migrate"
)]
pub(super) const FS_LG: f32 = 16.0;
#[allow(
    dead_code,
    reason = "type-scale steps above body adopted as call sites migrate"
)]
pub(super) const FS_XL: f32 = 18.0;
#[allow(
    dead_code,
    reason = "type-scale steps above body adopted as call sites migrate"
)]
pub(super) const FS_2XL: f32 = 22.0;
/// Metadata scale (diff/menu chips, source-control badges, agent status): the 10px step.
pub(super) const FS_MICRO: f32 = FS_3XS;

/// Icon sizes (px) on the SVG grid: `size-2.5`, `size-3`, `size-3.5`, `size-4`
/// and `size-5`. Stroke width stays 2 on the 24px grid at every size.
#[allow(dead_code, reason = "design-token step documented for view owners")]
pub(super) const ICON_XS: f32 = 10.0;
pub(super) const ICON_SM: f32 = 12.0;
pub(super) const ICON_MD: f32 = 14.0;
#[allow(dead_code, reason = "design-token step documented for view owners")]
pub(super) const ICON_LG: f32 = 16.0;
#[allow(dead_code, reason = "design-token step documented for view owners")]
pub(super) const ICON_XL: f32 = 20.0;

/// Single-line text box heights (px) shared by chips, labels and rows.
pub(super) const LINE_H_MICRO: f32 = 14.0;
pub(super) const LINE_H_SMALL: f32 = 16.0;
pub(super) const LINE_H_BODY: f32 = 18.0;

/// Modal scrim opacity: 140 of 255.
pub(super) const SCRIM_ALPHA: u8 = 140;
/// Translucent scrims: the browser/worker sheet (`96/255`) and the faint click-away behind menus.
pub(super) const SHEET_SCRIM_ALPHA: u8 = 96;
pub(super) const MENU_SCRIM_ALPHA: u8 = 12;

/// Tab strip: `min-w-[88px]` pill down to 44px, 220px content cap, 6px gap, 26px controls.
pub(super) const TAB_MIN_W_PX: f32 = 88.0;
pub(super) const TAB_MAX_W_PX: f32 = 220.0;
pub(super) const TAB_GAP_PX: f32 = 6.0;
pub(super) const TAB_ACTION_W_PX: f32 = 26.0;

/// `Edges` from `(left, top, right, bottom)`.
pub(super) const fn edges(left: f32, top: f32, right: f32, bottom: f32) -> Edges {
    Edges {
        left,
        top,
        right,
        bottom,
    }
}

/// `--terminal-pane-locate` (blue-600 light, blue-400 dark) for the pane and reveal flashes.
pub(super) fn locate() -> Color {
    lumen_framework::tok::accent(1, t().dark)
}

// Steps between the named ones above, so no call site states a bare number.
pub(super) const ALPHA_FAINT: u8 = 10;
pub(super) const ALPHA_TINT: u8 = 24;
pub(super) const ALPHA_EDGE: u8 = 30;
pub(super) const ALPHA_PRESSED: u8 = 36;
pub(super) const ALPHA_TRACK: u8 = 44;
pub(super) const ALPHA_GHOST: u8 = 60;
pub(super) const ALPHA_DIM: u8 = 70;
pub(super) const ALPHA_FADED: u8 = 80;
pub(super) const ALPHA_SUBDUED: u8 = 90;
pub(super) const ALPHA_MUTED: u8 = 110;
pub(super) const ALPHA_HALF: u8 = 128;
pub(super) const ALPHA_SECONDARY: u8 = 153;
pub(super) const ALPHA_STRONG: u8 = 204;
pub(super) const ALPHA_NEAR: u8 = 230;
pub(super) const RADIUS_XXS: f32 = 2.0;
pub(super) const RADIUS_CHIP: f32 = 3.0;
pub(super) const RADIUS_CARD: f32 = 12.0;
pub(super) const RADIUS_3XL: f32 = 24.0;
pub(super) const ICON_2XS: f32 = 8.0;
pub(super) const ICON_LG_PLUS: f32 = 18.0;
pub(super) const ICON_2XL: f32 = 24.0;
pub(super) const ICON_HERO: f32 = 28.0;
pub(super) const ICON_3XL: f32 = 32.0;
pub(super) const FS_HERO: f32 = 24.0;
pub(super) const FS_3XL: f32 = 26.0;
pub(super) const FS_DISPLAY: f32 = 28.0;
