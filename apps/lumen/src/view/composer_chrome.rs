//! The composer toolbar's controls and the usage-limit banner on top of the card
//! (`NativeChatComposerActions`, `NativeChatUsageLimitCard`): attach button, permission-mode chip,
//! model pill, context ring and the banner with its auto-continue clock and More menu.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{PickerKind, UsageLimitKind, UsageLimitPhase, UsageLimitView};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_CARD;
use crate::view::theme::{
    FS_BODY, FS_SMALL, RADIUS_MD, composer_border, dim, edges, fg_body, fg_text, muted, over, red,
    yellow,
};
use crate::view::theme::{ICON_LG, ICON_MD};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    blank, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_hover_fill, hairline,
    is_hovered, spacer,
};
use lumen_provider::HarnessMode;

/// Banner row: `min-h-8` with `py-[5px]`, then a 1 px rule.
pub(super) const BANNER_ROW_H: f32 = 34.0;
/// Attach and dictation buttons are `icon-sm` (`size-8`).
pub(super) const ICON_BTN_PX: f32 = 32.0;
/// The permission chip is `size-7`.
pub(super) const MODE_CHIP_PX: f32 = 28.0;
/// The context ring button is `size-7`.
pub(super) const RING_BTN_PX: f32 = 28.0;
/// Model pill: `Button xs` (`h-6`), 6 px inset after the label's `-mx-0.5`, `gap-1`.
const PILL_H_PX: f32 = 24.0;
const PILL_INSET_PX: f32 = 6.0;
const PILL_GAP_PX: f32 = 4.0;
const CHEVRON_PX: f32 = 12.0;
/// The agent's glyph at the pill's start (`size-3.5`) and its gap to the model name.
const PILL_GLYPH_PX: f32 = 14.0;
/// Ring: `RING_SIZE` 16, stroke 2.
const RING_PX: f32 = 16.0;
/// Banner action buttons are 24 px ghost icons.
const BANNER_BTN_PX: f32 = 24.0;
/// A context usage at or past this share reads critical (`CRITICAL_PERCENTAGE`).
const CRITICAL_PERCENT: u8 = 90;

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

/// lucide `hand` (Ask for approval).
const HAND: &str = lucide!(
    r#"<path d="M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2"/><path d="M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2"/><path d="M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>"#
);
/// lucide `shield-alert` (Full access).
const SHIELD_ALERT: &str = lucide!(
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
/// lucide `clock` (auto-continue schedule).
const CLOCK: &str =
    lucide!(r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#);
/// lucide `gauge` (the limit-hit marker).
const GAUGE: &str = lucide!(r#"<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>"#);
/// lucide `circle-alert` (draft not saved).
const CIRCLE_ALERT: &str = lucide!(
    r#"<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>"#
);
/// lucide `pencil-ruler` (Plan chip).
const PENCIL_RULER: &str = lucide!(
    r#"<path d="M13 7 8.7 2.7a2.41 2.41 0 0 0-3.4 0L2.7 5.3a2.41 2.41 0 0 0 0 3.4L7 13"/><path d="m8 6 2-2"/><path d="m18 16 2-2"/><path d="m17 11 4.3 4.3c.94.94.94 2.46 0 3.4l-2.6 2.6c-.94.94-2.46.94-3.4 0L11 17"/><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>"#
);
/// lucide `goal` (Goal chip).
const GOAL: &str = lucide!(
    r#"<path d="M12 13V2l8 4-8 4"/><path d="M20.561 10.222a9 9 0 1 1-12.55-.292"/><path d="M8.002 9.997a5 5 0 1 0 8.9 2.02"/>"#
);
/// lucide `list-end` (the queue send).
pub(super) const LIST_END: &str = lucide!(
    r#"<path d="M16 5H3"/><path d="M16 12H3"/><path d="M9 19H3"/><path d="m16 16-3 3 3 3"/><path d="M21 5v11a3 3 0 0 1-3 3h-5"/>"#
);
/// lucide `ellipsis`.
const ELLIPSIS: &str = lucide!(
    r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#
);
/// lucide `mic`.
pub(super) const MIC: &str = lucide!(
    r#"<path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="12" rx="3"/>"#
);

/// `bg-muted`: the joined card's fill (`#262626` dark, `#f5f5f5` light).
fn banner_fill() -> Color {
    t().secondary
}

/// Context ring, 5 % steps: a quarter-opacity track and an arc of `2 * pi * 7` = 43.98 circumference.
macro_rules! ring {
    ($filled:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2"><circle cx="8" cy="8" r="7" opacity="0.25"/><circle cx="8" cy="8" r="7" stroke-linecap="round" stroke-dasharray=""#,
            $filled,
            r#" 43.98" transform="rotate(-90 8 8)"/></svg>"#
        )
    };
}

const RINGS: [&str; 21] = [
    // Nothing used: the track alone (a zero-length dash with round caps would paint a dot).
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2"><circle cx="8" cy="8" r="7" opacity="0.25"/></svg>"#,
    ring!("2.2"),
    ring!("4.4"),
    ring!("6.6"),
    ring!("8.8"),
    ring!("1.1e+01"),
    ring!("1.3e+01"),
    ring!("1.5e+01"),
    ring!("1.8e+01"),
    ring!("2e+01"),
    ring!("2.2e+01"),
    ring!("2.4e+01"),
    ring!("2.6e+01"),
    ring!("2.9e+01"),
    ring!("3.1e+01"),
    ring!("3.3e+01"),
    ring!("3.5e+01"),
    ring!("3.7e+01"),
    ring!("4e+01"),
    ring!("4.2e+01"),
    ring!("4.4e+01"),
];

fn ring_svg(percent: u8) -> &'static str {
    RINGS[(usize::from(percent.min(100)) + 2) / 5]
}

/// A 28 px square ghost button over a raw SVG.
#[allow(clippy::too_many_arguments)]
fn ghost_icon_button(
    state: &State,
    key: &str,
    label: String,
    svg: &'static str,
    size_px: f32,
    icon_px: f32,
    color: Color,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, &label, svg)
            .size(size_px)
            .icon_size(icon_px)
            .ink(if hovered {
                t().accent_foreground
            } else {
                color
            })
            .fill(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        press,
    )
}

/// `NativeChatAttachButton`: ghost `icon-sm` with a 16 px plus.
pub(super) fn attach_button(state: &State) -> El {
    ghost_icon_button(
        state,
        "ctrl.attach",
        tr("chat.composer.attach"),
        icons::svg(AppIcon::Plus),
        ICON_BTN_PX,
        16.0,
        muted_toolbar(),
        |s: &mut State| s.pick_attachments(),
    )
}

/// The toolbar's resting glyph colour (`text-chat-foreground-faint` on the group).
fn muted_toolbar() -> Color {
    dim()
}

/// The permission glyph for a harness mode: Plan asks first (hand), Build edits (pencil), Full
/// runs unchecked (alert shield).
pub(super) fn mode_glyph(mode: HarnessMode) -> &'static str {
    mode_icon(mode)
}

fn mode_icon(mode: HarnessMode) -> &'static str {
    match mode {
        HarnessMode::Plan => HAND,
        HarnessMode::Build => icons::svg(AppIcon::Pencil),
        HarnessMode::AcceptEdits => icons::svg(AppIcon::FilePen),
        HarnessMode::Full => SHIELD_ALERT,
    }
}

/// `NativeChatComposerPermissionPicker` (`appearance="icon"`): a 28 px ghost button with the
/// mode's glyph; its menu picks the mode.
pub(super) fn mode_chip(state: &State) -> El {
    let mode = state.settings().mode;
    let name = mode.label().to_owned();
    ghost_icon_button(
        state,
        "ctrl.mode",
        tr_args("chat.composer.mode", &[("mode", Arg::Str(&name))]),
        mode_icon(mode),
        MODE_CHIP_PX,
        14.0,
        muted_toolbar(),
        |s: &mut State| s.set_picker(PickerKind::Modes),
    )
}

/// Width of the pill's effort segment: its word, but never narrower than the 24px press target
/// a short word such as the Korean one would otherwise leave.
fn effort_segment_w(effort: &str) -> f32 {
    (text_width_px(effort, FS_SMALL, true).ceil() + 1.0).max(24.0)
}

/// Natural width of the model pill for `model` and `effort`.
pub(super) fn model_pill_width(model: &str, effort: &str) -> f32 {
    let model_w = text_width_px(model, FS_SMALL, true).ceil() + 1.0;
    let effort_w = if effort.is_empty() {
        0.0
    } else {
        PILL_GAP_PX + effort_segment_w(effort)
    };
    PILL_INSET_PX * 2.0
        + PILL_GLYPH_PX
        + PILL_GAP_PX
        + model_w
        + effort_w
        + PILL_GAP_PX
        + CHEVRON_PX
}

/// Narrowest model name the pill keeps room for: enough to tell models apart.
const MODEL_MIN_PX: f32 = 56.0;
/// Narrowest the model part of the pill may be pressed (WCAG 2.2 target size).
const MODEL_MIN_TARGET_PX: f32 = 24.0;

/// `NativeChatSessionOptionPickerTrigger`: `[model] [effort] v` in one `h-6` pill. The model
/// and the effort part both open the one combined popover (models, search, effort slider).
pub(super) fn model_pill(state: &State, model_raw: &str, effort_raw: &str, max_w: f32) -> El {
    let hovered = is_hovered(state, "ctrl.model") || is_hovered(state, "ctrl.effort");
    // Leave the effort whole and shorten the model first, as the trigger's `truncate` does.
    let fixed = PILL_INSET_PX * 2.0 + PILL_GLYPH_PX + PILL_GAP_PX + PILL_GAP_PX + CHEVRON_PX;
    let raw_effort_w = if effort_raw.is_empty() {
        0.0
    } else {
        PILL_GAP_PX + effort_segment_w(effort_raw)
    };
    let effort_shown = if effort_raw.is_empty() {
        String::new()
    } else if fixed + raw_effort_w + MODEL_MIN_PX <= max_w {
        effort_raw.to_owned()
    } else {
        // The effort gives way before the model name shrinks to an initial.
        let budget = (max_w - fixed - PILL_GAP_PX - MODEL_MIN_PX).max(0.0);
        if budget < 18.0 {
            String::new()
        } else {
            fit_text(effort_raw, FS_SMALL, budget, true)
        }
    };
    let effort_w = if effort_shown.is_empty() {
        0.0
    } else {
        PILL_GAP_PX + effort_segment_w(&effort_shown)
    };
    let room = (max_w - fixed - effort_w).max(24.0);
    let model = fit_text(model_raw, FS_SMALL, room, true);
    // A name cut to an initial still gets a 24px target.
    let text_w = text_width_px(&model, FS_SMALL, true).ceil() + 1.0;
    let model_w = text_w.max(MODEL_MIN_TARGET_PX);
    let width = model_pill_width(&model, &effort_shown).min(max_w.max(40.0)) + model_w - text_w;
    let mut pill = row()
        .size(Size::Fixed(width), Size::Fixed(PILL_H_PX))
        .fill(if hovered {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .radius(RADIUS_MD)
        .padding(edges(PILL_INSET_PX, 0.0, PILL_INSET_PX, 0.0))
        .gap(PILL_GAP_PX)
        .align(Align::Center)
        .child({
            let provider = match state.active_remote_chat() {
                Some(chat) => chat
                    .model
                    .as_ref()
                    .map_or("", |model| model.provider.as_str()),
                None => state.settings().provider,
            };
            let (glyph, tint) = crate::view::pickers::provider_glyph(provider);
            crate::view::brand_marks::fitted(glyph, PILL_GLYPH_PX, tint)
        })
        .child(
            row()
                .key("ctrl.model")
                .role("button")
                .label(tr_args(
                    "chat.composer.model",
                    &[("model", Arg::Str(model_raw))],
                ))
                .focusable(true)
                .size(Size::Fixed(model_w), Size::Fixed(PILL_H_PX))
                .align(Align::Center)
                .on_press(|s: &mut State| s.set_picker(PickerKind::Models))
                .child(fixed_label_medium(&model, FS_SMALL, fg_body(), 16.0)),
        );
    if !effort_shown.is_empty() {
        pill = pill.child(
            row()
                .key("ctrl.effort")
                .role("button")
                .label(tr_args(
                    "chat.composer.effort",
                    &[("effort", Arg::Str(&effort_shown))],
                ))
                .focusable(true)
                .size(
                    Size::Fixed(effort_segment_w(&effort_shown)),
                    Size::Fixed(PILL_H_PX),
                )
                .align(Align::Center)
                .on_press(|s: &mut State| s.set_picker(PickerKind::Models))
                .child(fixed_label_medium(
                    &effort_shown,
                    FS_SMALL,
                    muted_toolbar(),
                    16.0,
                )),
        );
    }
    pill.child(El::icon(
        icons::svg(AppIcon::ChevronDown),
        CHEVRON_PX,
        muted_toolbar(),
    ))
}

/// The model pill's place with nothing connected: one button that opens the connect step.
pub(super) fn connect_pill(state: &State, max_w: f32) -> El {
    let label = fit_text(
        &tr("onboarding.provider.title"),
        FS_SMALL,
        (max_w - 2.0 * PILL_INSET_PX).max(24.0),
        true,
    );
    let width = (text_width_px(&label, FS_SMALL, true).ceil() + 1.0 + 2.0 * PILL_INSET_PX)
        .min(max_w.max(40.0));
    row()
        .key("ctrl.model")
        .role("button")
        .label(tr("onboarding.provider.title"))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(PILL_H_PX))
        .fill(if is_hovered(state, "ctrl.model") {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .border(composer_border(), 1.0)
        .radius(RADIUS_MD)
        .center()
        .on_press(|s: &mut State| s.open_onboarding())
        .child(fixed_label_medium(&label, FS_SMALL, fg_body(), 16.0))
}

fn context_label(state: &State) -> String {
    let usage = state.context_usage();
    tr_args(
        "chat.composer.context_usage",
        &[
            ("used", Arg::Usize(usage.used_tokens)),
            ("total", Arg::Usize(usage.window_tokens)),
            ("percent", Arg::Usize(usize::from(usage.percent))),
            ("kind", Arg::Str(&usage.quality())),
        ],
    )
}

/// `NativeChatContextUsageRing`: a 28 px button holding a 16 px progress ring of the context
/// window; critical (90 % and up) turns destructive. Opens the Context panel.
pub(super) fn context_ring(state: &State) -> El {
    let usage = state.context_usage();
    let critical = usage.over_budget || usage.percent >= CRITICAL_PERCENT;
    let label = context_label(state);
    let hovered = is_hovered(state, "composer.context");
    let color = if critical {
        red()
    } else if hovered {
        t().accent_foreground
    } else {
        muted()
    };
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new("composer.context", &label, ring_svg(usage.percent))
            .size(RING_BTN_PX)
            .icon_size(RING_PX)
            .ink(color)
            .fill(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        |s: &mut State| s.open_context_panel(),
    )
}

/// Top corners of a banner joined to the composer card: the card's radius less its 1 px border.
const BANNER_TOP_RADIUS: f32 = crate::theme_tokens::COMPOSER_FIELD_RADIUS - 1.0;

/// Banner title: "&lt;agent&gt; limit hit" (or "rate limit hit").
fn banner_title(view: &UsageLimitView) -> String {
    tr_args(
        match view.kind {
            UsageLimitKind::Rate => "chat.usage_limit.title_rate",
            UsageLimitKind::Usage => "chat.usage_limit.title_usage",
        },
        &[("agent", Arg::Str(&view.agent))],
    )
}

/// `NativeChatUsageLimitCard` joined to the card's top: gauge, bold title, faint reset line and
/// the clock (continue automatically) and More buttons. 34 px on `bg-muted` over a 1 px rule.
pub(super) fn usage_banner(state: &State, inner_w: f32) -> Option<El> {
    let view = state.usage_limit()?;
    let ready = view.phase == UsageLimitPhase::Ready;
    let (glyph, glyph_color) = if ready {
        (icons::svg(AppIcon::Check), t().success)
    } else {
        (GAUGE, yellow())
    };
    let title = banner_title(&view);
    let tools_w = BANNER_BTN_PX * 2.0 + 2.0 + if ready { 72.0 } else { 0.0 };
    let text_room = (inner_w - 14.0 - 10.0 - 14.0 - 8.0 - tools_w - 8.0).max(60.0);
    let title_shown = fit_text(&title, FS_SMALL, text_room, true);
    let title_w = text_width_px(&title_shown, FS_SMALL, true) + 1.0;
    let status_room = (text_room - title_w - 6.0).max(0.0);
    let status = if status_room >= 24.0 {
        fit_text(&view.status, FS_SMALL, status_room, false)
    } else {
        String::new()
    };
    let mut bar = row()
        .key("composer.limit")
        .role("status")
        .label(tr_args(
            "chat.usage_limit.banner",
            &[
                ("title", Arg::Str(&title)),
                ("status", Arg::Str(&view.status)),
            ],
        ))
        .size(Size::Fixed(inner_w), Size::Fixed(BANNER_ROW_H))
        .fill(banner_fill())
        .radius_top(BANNER_TOP_RADIUS)
        .padding(edges(14.0, 0.0, 10.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(glyph, ICON_MD, glyph_color))
        .child(fixed_label_semibold(
            &title_shown,
            FS_SMALL,
            fg_body(),
            16.0,
        ));
    if !status.is_empty() {
        bar = bar.child(El::text(status.clone(), FS_SMALL, dim()).size(
            Size::Fixed(text_width_px(&status, FS_SMALL, false) + 1.0),
            Size::Fixed(16.0),
        ));
    }
    bar = bar.child(spacer());
    if ready {
        let key = "usage.continue";
        let hovered = is_hovered(state, key);
        let label = tr("chat.usage_limit.continue");
        bar = bar.child(
            crate::view::widgets::press::Pressable::new(key, label.clone())
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(64.0), Size::Fixed(BANNER_BTN_PX))
                        .border(composer_border(), 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 16.0)),
                    |s: &mut State| {
                        s.continue_after_usage_limit();
                    },
                ),
        );
    }
    let auto_label = if view.auto_continue {
        tr("chat.usage_limit.auto_off")
    } else {
        tr("chat.usage_limit.auto_on")
    };
    bar = bar
        .child(banner_button(
            state,
            "usage.auto",
            auto_label,
            CLOCK,
            14.0,
            view.auto_continue,
            |s: &mut State| s.toggle_usage_limit_auto_continue(),
        ))
        .child(banner_button(
            state,
            "usage.more",
            tr("chat.usage_limit.more"),
            ELLIPSIS,
            16.0,
            state.usage_limit_menu_open(),
            |s: &mut State| s.toggle_usage_limit_menu(),
        ));
    Some(
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(BANNER_ROW_H + 1.0))
            .gap(0.0)
            .child(bar)
            .child(hairline(composer_border(), 1.0)),
    )
}

fn banner_button(
    state: &State,
    key: &str,
    label: String,
    svg: &'static str,
    icon_px: f32,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, &label, svg)
            .size(BANNER_BTN_PX)
            .icon_size(icon_px)
            .ink(if hovered || active { fg_text() } else { dim() })
            .fill(if hovered || active {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        press,
    )
}

const MENU_ROW_H: f32 = 28.0;
const MENU_W: f32 = 168.0;
const MENU_PAD: f32 = 8.0;

/// The banner's More menu (Copy error, Dismiss), a popover over the composer's top right edge.
pub(in crate::view) fn usage_menu_popup(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    body_h: f32,
    composer_h: f32,
) -> Option<El> {
    if state.usage_limit().is_none() || !state.usage_limit_menu_open() {
        return None;
    }
    type MenuRow = (&'static str, String, fn(&mut State));
    let rows: [MenuRow; 2] = [
        ("usage.more.copy", tr("chat.usage_limit.copy_error"), |s| {
            s.copy_usage_limit_error();
            s.close_usage_limit_menu();
        }),
        ("usage.more.dismiss", tr("chat.usage_limit.dismiss"), |s| {
            s.dismiss_usage_limit();
        }),
    ];
    let panel_h = MENU_PAD * 2.0 + MENU_ROW_H * rows.len() as f32;
    let mut panel = popover_panel(panel_h);
    for (key, label, press) in rows {
        let hovered = is_hovered(state, key);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(key, label.clone())
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(
                            Size::Fixed(MENU_W - MENU_PAD * 2.0),
                            Size::Fixed(MENU_ROW_H),
                        )
                        .radius(RADIUS_MD)
                        .padding(edges(8.0, 0.0, 8.0, 0.0))
                        .align(Align::Center)
                        .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 16.0)),
                    press,
                ),
        );
    }
    // Right edge of the lane, just over the banner (the card's top is the row's `pt-2`).
    let lane_left = ((pane_w - chat_w) / 2.0).max(0.0);
    let x = lane_left + chat_w - MENU_W - 16.0;
    let card_top = body_h - composer_h + 8.0;
    let y = (card_top + BANNER_ROW_H - 2.0 - panel_h).max(0.0);
    let backdrop = row()
        .key("usage.more.scrim")
        .role("button")
        .label(tr("chat.usage_limit.more"))
        .size(Size::Fixed(pane_w), Size::Fixed(body_h))
        .absolute(0.0, 0.0)
        .layer(1)
        .on_press(|s: &mut State| s.close_usage_limit_menu());
    Some(
        row()
            .size(Size::Fixed(pane_w), Size::Fixed(body_h))
            .absolute(0.0, 0.0)
            .layer(1)
            .child(backdrop)
            .child(panel.absolute(x, y)),
    )
}

fn popover_panel(panel_h: f32) -> El {
    col()
        .key("usage.more.menu")
        .role("menu")
        .label(tr("chat.usage_limit.more"))
        .size(Size::Fixed(MENU_W), Size::Fixed(panel_h))
        .fill(t().popover)
        .border(over(t().menu_border, t().popover), 1.0)
        .radius(RADIUS_CARD)
        .padding(Edges::all(MENU_PAD))
        .gap(0.0)
}

/// Full text behind the chrome controls whose drawn label is shortened or absent.
pub(in crate::view) fn tooltip(state: &State, key: &str) -> Option<String> {
    match key {
        "ctrl.attach" => Some(tr("chat.composer.attach")),
        "composer.context" => Some(context_label(state)),
        "ctrl.mic" => Some(match state.dictation_phase() {
            crate::state::DictationPhase::Idle => tr("chat.composer.dictate"),
            crate::state::DictationPhase::Recording => tr("chat.composer.dictation_stop"),
            crate::state::DictationPhase::Transcribing => tr("chat.composer.dictation_cancel"),
        }),
        "ctrl.dictation.cancel" => Some(tr("chat.composer.dictation_cancel")),
        "ctrl.plan" => Some(tr("chat.composer.exit_plan")),
        "ctrl.goal" => state
            .goal()
            .map(|goal| format!("{}: {goal}", tr("chat.composer.exit_goal"))),
        "composer.draft_unsaved" => Some(tr("chat.composer.draft_not_saved")),
        "ctrl.send"
            if !state.turn_is_here()
                && state.composer().draft.trim().is_empty()
                && state.pending_images().is_empty() =>
        {
            Some(tr("chat_agents.send.blocked"))
        }
        "ctrl.send" if state.enter_queues() => Some(tr("chat.composer.queue_hint")),
        "usage.auto" => state.usage_limit().map(|view| {
            if view.auto_continue {
                tr("chat.usage_limit.auto_off")
            } else {
                tr("chat.usage_limit.auto_on")
            }
        }),
        "usage.more" => Some(tr("chat.usage_limit.more")),
        "composer.limit" => state.usage_limit().and_then(|view| {
            view.used_percent.map(|percent| {
                tr_args(
                    "chat.usage_limit.used",
                    &[("percent", Arg::Usize(usize::from(percent)))],
                )
            })
        }),
        _ => None,
    }
}

/// Chip height (`Button xs`, `h-6`) and its horizontal padding.
const CHIP_H_PX: f32 = 24.0;
const CHIP_PAD_PX: f32 = 8.0;
const CHIP_ICON_PX: f32 = 14.0;
const CHIP_GAP_PX: f32 = 4.0;

/// A mode chip: `NativeChatComposerModeChip`, a secondary `xs` button whose glyph turns into an X
/// on hover; pressing it leaves the mode.
fn mode_chip_button(
    state: &State,
    key: &'static str,
    label: String,
    exit_label: String,
    svg: &'static str,
    exit: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let text_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    row()
        .key(key)
        .role("button")
        .label(exit_label)
        .focusable(true)
        .size(Size::Fixed(chip_width(&label)), Size::Fixed(CHIP_H_PX))
        .fill(if hovered {
            crate::theme_tokens::mix(t().secondary, composer_fill_for_chip(), 80.0)
        } else {
            t().secondary
        })
        .fade_fill()
        .radius(RADIUS_MD)
        .padding(edges(CHIP_PAD_PX, 0.0, CHIP_PAD_PX, 0.0))
        .gap(CHIP_GAP_PX)
        .align(Align::Center)
        .on_press(exit)
        .child(if hovered {
            El::icon(
                icons::svg(AppIcon::Close),
                CHIP_ICON_PX,
                t().secondary_foreground,
            )
        } else {
            El::icon(svg, CHIP_ICON_PX, t().secondary_foreground)
        })
        .child(
            El::text(label, FS_SMALL, t().secondary_foreground)
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
        )
}

fn composer_fill_for_chip() -> Color {
    crate::view::theme::composer_fill()
}

fn chip_width(label: &str) -> f32 {
    CHIP_PAD_PX * 2.0
        + CHIP_ICON_PX
        + CHIP_GAP_PX
        + text_width_px(label, FS_SMALL, true).ceil()
        + 1.0
}

/// The Plan chip while plan mode is on: Lumen reads and proposes a plan before any edit.
pub(super) fn plan_chip(state: &State) -> Option<El> {
    state.plan_mode().then(|| {
        mode_chip_button(
            state,
            "ctrl.plan",
            tr("chat.composer.plan"),
            tr("chat.composer.exit_plan"),
            PENCIL_RULER,
            |s: &mut State| s.set_plan_mode(false),
        )
    })
}

/// The Goal chip while a standing objective is set.
pub(super) fn goal_chip(state: &State) -> Option<El> {
    state.goal().map(|_| {
        mode_chip_button(
            state,
            "ctrl.goal",
            tr("chat.composer.goal"),
            tr("chat.composer.exit_goal"),
            GOAL,
            |s: &mut State| s.exit_goal_mode(),
        )
    })
}

/// Widths of the chips that show (plan, goal), with the 2 px gap before each.
pub(super) fn chips_width(state: &State) -> f32 {
    let mut w = 0.0;
    if state.plan_mode() {
        w += 2.0 + chip_width(&tr("chat.composer.plan"));
    }
    if state.goal().is_some() {
        w += 2.0 + chip_width(&tr("chat.composer.goal"));
    }
    w
}

/// Width of the draft-not-saved mark (`size-7` slot) when it shows.
pub(super) fn draft_mark_width(state: &State) -> f32 {
    if state.draft_unsaved() {
        MODE_CHIP_PX + CONTROLS_GAP
    } else {
        0.0
    }
}

const CONTROLS_GAP: f32 = 6.0;

/// `NativeChatComposerDraftNotSavedIcon`: a warning `circle-alert` once the draft cannot be
/// written to disk.
pub(super) fn draft_mark(state: &State) -> Option<El> {
    state.draft_unsaved().then(|| {
        row()
            .key("composer.draft_unsaved")
            .role("img")
            .label(tr("chat.composer.draft_not_saved"))
            .size(Size::Fixed(MODE_CHIP_PX), Size::Fixed(MODE_CHIP_PX))
            .center()
            .child(El::icon(CIRCLE_ALERT, ICON_LG, yellow()))
    })
}

/// The goal banner (`NativeChatThreadGoalBanner`): glyph, status label with the objective and the
/// elapsed time, the check count and the clear, pause or resume and expand actions; expanded it
/// wraps the whole objective and adds the "Last goal check" panel.
pub(super) fn goal_banner(state: &State, lane_w: f32) -> Option<El> {
    let goal = state.goal()?;
    let layout = state.goal_banner_layout(lane_w);
    let inner_w = lane_w - 2.0;
    let expanded = state.goal_expanded();
    let paused_or_met = !matches!(state.goal_status(), Some(lumen_state::GoalStatus::Active));
    let checks = state.goal_checks_text();
    let mut text = col()
        .size(
            Size::Fixed(layout.text_w),
            Size::Fixed(layout.lines.len() as f32 * 16.0 + 4.0),
        )
        .padding(edges(0.0, 2.0, 0.0, 2.0));
    for (index, line) in layout.lines.iter().enumerate() {
        let line = if expanded {
            line.clone()
        } else {
            fit_text(line, FS_SMALL, layout.text_w, false)
        };
        let mut line_row = row().size(Size::Fixed(layout.text_w), Size::Fixed(16.0));
        if index == 0 {
            let head: String = line.chars().take(layout.label_chars).collect();
            let tail: String = line.chars().skip(layout.label_chars).collect();
            line_row = line_row.child(fixed_label_semibold(&head, FS_SMALL, fg_text(), 16.0));
            if !tail.is_empty() {
                line_row = line_row.child(fixed_label(&tail, FS_SMALL, muted(), 16.0));
            }
        } else {
            line_row = line_row.child(fixed_label(&line, FS_SMALL, muted(), 16.0));
        }
        text = text.child(line_row);
    }
    let mut bar = row()
        .key("composer.goal")
        .role("status")
        .label(format!("{} {goal}", state.goal_label()))
        .size(Size::Fixed(inner_w), Size::Fixed(layout.row_h))
        .padding(edges(12.0, 4.0, 4.0, 4.0))
        .gap(8.0)
        .align(Align::Start)
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(24.0))
                .padding(edges(0.0, 5.0, 0.0, 0.0))
                .child(El::icon(icons::svg(AppIcon::Goal), ICON_MD, muted())),
        )
        .child(text);
    if !checks.is_empty() {
        bar = bar.child(
            El::text(&checks, FS_SMALL, muted())
                .size(
                    Size::Fixed(text_width_px(&checks, FS_SMALL, false).ceil() + 1.0),
                    Size::Fixed(20.0),
                )
                .padding(edges(0.0, 2.0, 0.0, 0.0)),
        );
    }
    bar = bar
        .child(banner_button(
            state,
            "goal.clear",
            tr("chat.goal.clear"),
            icons::svg(AppIcon::Trash),
            14.0,
            false,
            |s: &mut State| s.exit_goal_mode(),
        ))
        .child(if paused_or_met {
            banner_button(
                state,
                "goal.resume",
                tr("chat.goal.resume"),
                icons::svg(AppIcon::Play),
                14.0,
                false,
                |s: &mut State| s.resume_goal(),
            )
        } else {
            banner_button(
                state,
                "goal.pause",
                tr("chat.goal.pause"),
                icons::svg(AppIcon::Pause),
                14.0,
                false,
                |s: &mut State| s.pause_goal(),
            )
        })
        .child(banner_button(
            state,
            "goal.expand",
            tr(if expanded {
                "chat.goal.collapse"
            } else {
                "chat.goal.expand"
            }),
            icons::svg(if expanded {
                AppIcon::ChevronUp
            } else {
                AppIcon::ChevronDown
            }),
            14.0,
            expanded,
            |s: &mut State| s.toggle_goal_expanded(),
        ));
    let mut stack = col()
        .size(Size::Fixed(inner_w), Size::Fixed(layout.total_h))
        .fill(banner_fill())
        .gap(0.0)
        .child(bar);
    // Under a usage-limit banner the goal banner is not the card's top edge.
    if state.usage_limit().is_none() {
        stack = stack.radius_top(BANNER_TOP_RADIUS);
    }
    if layout.panel_h > 0.0 {
        let mut panel = col()
            .size(Size::Fixed(inner_w), Size::Fixed(layout.panel_h))
            .padding(edges(12.0, 4.0, 12.0, 8.0))
            .clip()
            .child(fixed_label_semibold(
                &tr("chat.goal.last_check"),
                FS_SMALL,
                muted(),
                16.0,
            ))
            .child(blank(4.0));
        for line in &layout.check_lines {
            panel = panel.child(fixed_label(line, FS_BODY, fg_text(), 20.0));
        }
        stack = stack.child(panel);
    }
    Some(stack.child(hairline(composer_border(), 1.0)))
}
