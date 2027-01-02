//! Colour, size and radius tokens of the view layer: thin wrappers over the active `theme_tokens` tokens, layout constants and alpha steps.

use crate::state::CenterTab;
use crate::view::prelude::*;

pub(super) fn t() -> &'static crate::theme_tokens::ThemeTokens {
    crate::theme_tokens::tokens()
}

pub(super) fn bg() -> Color {
    t().surface_frame
}

pub(super) fn canvas() -> Color {
    t().surface
}

pub(super) fn chat_canvas() -> Color {
    t().surface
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
/// background when it agrees with the app mode, else the canvas.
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
    t().surface_frame
}

pub(super) fn inspector_surface() -> Color {
    t().surface_side
}

/// Border of a form control: the edge it is recognised by.
pub(super) fn control_border() -> Color {
    t().border_strong
}

/// Edge of a field: the ring while it has focus, else the edge it is recognised by.
pub(super) fn field_edge(focused: bool) -> Color {
    if focused { t().ring } else { t().border_strong }
}

/// Fill of cards, popovers and dialogs.
pub(super) fn raised() -> Color {
    t().surface_raised
}

pub(super) fn select_fill() -> Color {
    t().selected
}

pub(super) fn divider() -> Color {
    t().border
}

pub(super) fn divider_strong() -> Color {
    t().border_raised
}

pub(super) fn fg_text() -> Color {
    t().text
}

pub(super) fn fg_body() -> Color {
    t().text_body
}

pub(super) fn muted() -> Color {
    t().text_muted
}

pub(super) fn dim() -> Color {
    t().text_subtle
}

pub(super) fn bubble_fill() -> Color {
    t().fill
}

pub(super) fn composer_fill() -> Color {
    t().surface_raised
}

pub(super) fn floating_border() -> Color {
    t().border_raised
}

/// Composite a translucent border colour over the box's own background. Lumen strokes borders over
/// the parent surface, so translucent borders are flattened here.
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
    over(t().border_strong, composer_fill())
}

pub(super) fn code_bg() -> Color {
    t().surface_side
}

pub(super) fn code_border() -> Color {
    t().border
}

pub(super) fn code_text() -> Color {
    t().text_body
}

pub(super) fn inline_code() -> Color {
    t().fill
}

pub(super) fn accent() -> Color {
    t().accent
}

pub(super) fn accent_ink() -> Color {
    t().on_accent
}

pub(super) fn red() -> Color {
    t().danger
}

pub(super) fn yellow() -> Color {
    t().warning
}

pub(super) fn blue() -> Color {
    t().info
}

pub(super) fn green() -> Color {
    t().success
}

pub(super) fn cyan() -> Color {
    t().info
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

/// Colour of control keywords (return, if, import).
pub(super) fn code_control() -> Color {
    t().code_control
}

/// Colour of variables and properties.
pub(super) fn code_variable() -> Color {
    t().code_variable
}

/// Colour of constants (UPPER_CASE names).
pub(super) fn code_constant() -> Color {
    t().code_constant
}

/// Colour of type names.
pub(super) fn code_type() -> Color {
    t().code_type
}

pub(super) const TOPBAR_H: f32 = crate::theme_tokens::APP_HEADER_H;

/// 96px composer card (borders included) + docked gutter 8px top and 16px bottom.
pub(super) const COMPOSER_H: f32 = 120.0;

pub(super) const STATUS_H: f32 = crate::theme_tokens::STATUS_H;

pub(super) const PICKER_ROW_H: f32 = CONTROL_LARGE;

pub(super) const PICKER_ROW_GAP: f32 = 0.0;

/// Padding 24, header 24, hairline 1 and the 2px gaps around it.
pub(super) const PICKER_CHROME_H: f32 =
    2.0 * SPACE_LG + CONTROL_COMPACT + HAIRLINE + 2.0 * SPACE_2XS;

/// The 1px shell-card / rail edge: the sidebar border over the shell frame.
pub(super) fn frame_divider() -> Color {
    over(t().border, sidebar_surface())
}

/// Width of the three window caption buttons (46px each); every header that leaves room for them
/// uses this one number.
pub(super) const WINDOW_CONTROLS_W: f32 = 138.0;

/// Foreground-alpha washes (`fg_u8` steps) shared by hover fills, chips and hairlines.
pub(super) const ALPHA_ROW_HOVER: u8 = 8;
pub(super) const ALPHA_SOFT: u8 = 14;
pub(super) const ALPHA_HOVER: u8 = 18;
pub(super) const ALPHA_HOVER_STRONG: u8 = 20;

/// Elevation, material and state tokens (`theme_tokens_scale.rs`).
pub(super) use crate::theme_tokens::{
    Elevation, FOCUS_RING_W, Material, disabled, focus_ring, state_hover, state_selected,
};
/// Every size of the interface: one scale, `docs/design/scale.md`.
pub(super) use lumen_framework::scale::{
    CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_DISPLAY,
    FS_EMPHASIS, FS_SMALL, FS_TITLE, HAIRLINE, ICON_LG, ICON_MD, ICON_SM, ICON_XL, LINE_H_BODY,
    LINE_H_DISPLAY, LINE_H_SMALL, LINE_H_TITLE, PROSE_MAX_W, RADIUS_LG, RADIUS_MD, RADIUS_NONE,
    RADIUS_PILL, RADIUS_SM, RADIUS_XS, ROW_DETAIL_H, ROW_H, SPACE_2XL, SPACE_2XS, SPACE_3XL,
    SPACE_4XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TARGET_MIN, TEXT_PAIR_H,
    help_measure, prose_measure, reading_height, reading_line,
};

/// A step of the type hierarchy: size, line box and weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TextStyle {
    pub size: f32,
    pub line: f32,
    pub weight: lumen_framework::FontWeight,
}

/// Heading and text roles, so panes pick a level instead of a size and weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextRole {
    /// A group header inside a section or sidebar.
    GroupTitle,
    /// Row titles and control labels.
    Label,
    /// Secondary detail and hints.
    Caption,
}

impl TextRole {
    pub(super) const fn style(self) -> TextStyle {
        use lumen_framework::FontWeight::{Regular, SemiBold};
        let (size, line, weight) = match self {
            Self::GroupTitle => (FS_SMALL, LINE_H_SMALL, SemiBold),
            Self::Label => (FS_SMALL, LINE_H_SMALL, Regular),
            Self::Caption => (FS_CAPTION, LINE_H_SMALL, Regular),
        };
        TextStyle { size, line, weight }
    }
}

/// `base` at `alpha` (0..=255): the one helper for a translucent wash of a token colour.
pub(super) fn wash(base: Color, alpha: u8) -> Color {
    Color::rgba(base.r, base.g, base.b, alpha)
}

/// The candidate ink with the best contrast on `fill` (never hard-code white or black on a
/// state fill).
pub(super) fn readable_ink(fill: Color, candidates: &[Color]) -> Color {
    crate::theme_tokens::readable_ink(fill, candidates)
}

/// Text box height of a code line in a row `row_h` tall: the body line box at the default size.
pub(super) fn code_line_h(font_size: f32, row_h: f32) -> f32 {
    lumen_framework::scale::line_height(font_size).min(row_h)
}

/// Scrim opacities of the overlay materials.
pub(super) const SCRIM_ALPHA: u8 = Material::ModalScrim.alpha();
pub(super) const SHEET_SCRIM_ALPHA: u8 = Material::SheetScrim.alpha();
pub(super) const MENU_SCRIM_ALPHA: u8 = Material::MenuScrim.alpha();

/// Tab strip: an 88px pill that may shrink to 44px, 220px content cap, 6px gap, 24px controls.
pub(super) const TAB_MIN_W_PX: f32 = 88.0;
pub(super) const TAB_MAX_W_PX: f32 = 220.0;
pub(super) const TAB_GAP_PX: f32 = 6.0;
pub(super) const TAB_ACTION_W_PX: f32 = CONTROL_COMPACT;

/// `Edges` from `(left, top, right, bottom)`.
pub(super) const fn edges(left: f32, top: f32, right: f32, bottom: f32) -> Edges {
    Edges {
        left,
        top,
        right,
        bottom,
    }
}

/// The blue of the pane and reveal flashes: a mid blue in light, a lighter one in dark.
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
