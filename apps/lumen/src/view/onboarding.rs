//! First-run onboarding card and the local crash report dialog.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{ApprovalMode, FieldBox, OnboardingStep, ProviderCheck};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::sidebar_home_parts::onboarding_steps;
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::{ALPHA_DIM, ICON_MD, RADIUS_CHIP, RADIUS_XXS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, SCRIM_ALPHA, dim,
    divider, edges, fg_body, fg_text, green, muted, red, yellow,
};
use crate::view::theme::{FS_MD, FS_TINY, FS_XL, ICON_SM, RADIUS_XS};
use crate::view::widgets::enter::{
    onboarding_demo_alt, onboarding_demo_cursor, onboarding_demo_menu, onboarding_demo_messages,
    onboarding_demo_new_tab, onboarding_demo_picked_row, onboarding_demo_plus,
    onboarding_demo_plus_slide, onboarding_demo_terminal,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, hairline, modal_overlay, scrim, spacer,
};

const PANEL_PAD: f32 = 24.0;
const BODY_H: f32 = 391.0;
/// Launch demo box (`onboarding-launch-demo`: 300 x 172).
const DEMO_W: f32 = 300.0;
const DEMO_H: f32 = 172.0;
/// Extra body height the provider step needs for the launch demo and its gap.
const DEMO_EXTRA_H: f32 = DEMO_H + 12.0;
/// Fake cursor arrow (`viewBox 0 0 16 20`, drawn at 13 x 17).
const CURSOR_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="17" viewBox="0 0 16 20"><path d="M1 1l0 15 4-4 3 7 3-1.3-3-6.7h6z" fill="currentColor" fill-opacity="0.92" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/></svg>"#;

fn demo_agent_icon(kind: &str) -> El {
    match kind {
        "claude" => row()
            .size(Size::Fixed(12.0), Size::Fixed(16.0))
            .center()
            .child(
                El::text("✳", FS_TINY, crate::view::brand::CLAUDE_ORANGE)
                    .size(Size::Fixed(12.0), Size::Fixed(16.0)),
            ),
        _ => El::icon(icons::svg(AppIcon::Bot), ICON_SM, fg_text()),
    }
}

fn demo_menu_row(kind: &str, label: &str, row_w: f32, alt: bool, picked: bool) -> El {
    let reserve = if alt { 18.0 } else { 0.0 };
    let label = fit_text(label, 11.0, row_w - 18.0 - reserve, false);
    let mut item = row()
        .size(Size::Fixed(row_w), Size::Fixed(22.0))
        .radius(RADIUS_XS)
        .fill(if picked { t().accent } else { t().popover })
        .padding(edges(6.0, 0.0, 6.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(demo_agent_icon(kind))
        .child(El::text(label.clone(), FS_TINY, fg_text()).size(
            Size::Fixed(text_width_px(&label, 11.0, false) + 1.0),
            Size::Fixed(16.0),
        ));
    if alt {
        item = item.child(spacer()).child(
            El::icon(icons::svg(AppIcon::SquareTerminal), ICON_SM, fg_text())
                .key("onboarding.demo.alt")
                .flash(onboarding_demo_alt()),
        );
    }
    if picked {
        item = item
            .key("onboarding.demo.picked")
            .flash(onboarding_demo_picked_row(t().accent).own_paint());
    }
    item
}

/// `TerminalLaunchDemo`: a 300 x 172 tab-bar window whose 7 s loop clicks +, picks an agent
/// and opens a terminal tab. The cursor, menu, plus, picked row, modifier hint, new tab and
/// terminal are separate keyframed elements on the same 7 s clock.
fn launch_demo() -> El {
    let bar_w = DEMO_W - 2.0;
    let inner_w = bar_w - 16.0;
    let claude_chip = row()
        .size(Size::Fixed(64.0), Size::Fixed(20.0))
        .radius(RADIUS_XS)
        .fill(t().background)
        .border(t().border, 1.0)
        .padding(edges(6.0, 0.0, 6.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            ICON_SM,
            fg_text(),
        ))
        .child(
            El::text("Claude".to_owned(), FS_TINY, fg_text()) // i18n-ignore
                .medium()
                .size(
                    Size::Fixed(text_width_px("Claude", 11.0, true) + 1.0), // i18n-ignore
                    Size::Fixed(16.0),
                ),
        );
    let new_tab = row()
        .size(Size::Fixed(90.0), Size::Fixed(20.0))
        .radius(RADIUS_XS)
        .fill(t().background)
        .border(t().border, 1.0)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .key("onboarding.demo.new_tab")
        .flash(onboarding_demo_new_tab())
        .child(El::icon(
            icons::svg(AppIcon::SquareTerminal),
            ICON_SM,
            fg_text(),
        ))
        .child(
            El::text("Antigravity".to_owned(), FS_TINY, fg_text()) // i18n-ignore
                .medium()
                .size(
                    Size::Fixed(text_width_px("Antigravity", 11.0, true) + 1.0), // i18n-ignore
                    Size::Fixed(16.0),
                ),
        );
    let plus = row()
        .size(Size::Fixed(20.0), Size::Fixed(20.0))
        .key("onboarding.demo.plus.slide")
        .flash(onboarding_demo_plus_slide())
        .child(
            row()
                .size(Size::Fixed(20.0), Size::Fixed(20.0))
                .radius(RADIUS_XS)
                .fill(t().card)
                .center()
                .key("onboarding.demo.plus")
                .flash(onboarding_demo_plus(t().accent).own_paint())
                .child(
                    El::text("+".to_owned(), FS_MD, muted())
                        .size(Size::Fixed(10.0), Size::Fixed(20.0)),
                ),
        );
    let tab_bar = col()
        .absolute(0.0, 0.0)
        .size(Size::Fixed(bar_w), Size::Fixed(28.0))
        .child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(27.0))
                .fill(t().card)
                .padding(edges(6.0, 0.0, 6.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .child(claude_chip)
                .child(new_tab)
                .child(plus),
        )
        .child(hairline(t().border, 1.0));
    let user_text = fit_text(&tr("motion.onboarding.demo.user"), 11.0, 205.0, false);
    let user_w = text_width_px(&user_text, 11.0, false) + 17.0;
    let user_bubble = row()
        .size(Size::Fixed(user_w), Size::Fixed(22.0))
        .radius(RADIUS_MD)
        .fill(fg_text())
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .child(El::text(user_text.clone(), FS_TINY, t().background).size(
            Size::Fixed(text_width_px(&user_text, 11.0, false) + 1.0),
            Size::Fixed(16.0),
        ));
    let agent_text = fit_text(&tr("motion.onboarding.demo.agent"), 11.0, 222.0, false);
    let agent_w = text_width_px(&agent_text, 11.0, false) + 17.0;
    let agent_bubble = row()
        .size(Size::Fixed(agent_w), Size::Fixed(22.0))
        .radius(RADIUS_MD)
        .border(t().border, 1.0)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .child(El::text(agent_text.clone(), FS_TINY, fg_text()).size(
            Size::Fixed(text_width_px(&agent_text, 11.0, false) + 1.0),
            Size::Fixed(16.0),
        ));
    let messages = col()
        .absolute(0.0, 28.0)
        .size(Size::Fixed(bar_w), Size::Fixed(DEMO_H - 30.0))
        .padding(Edges::all(10.0))
        .gap(6.0)
        .key("onboarding.demo.messages")
        .flash(onboarding_demo_messages())
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(22.0))
                .justify(Justify::End)
                .child(user_bubble),
        )
        .child(agent_bubble);
    let prompt = "~/uploader ❯"; // i18n-ignore
    let ready = tr_args(
        "motion.onboarding.demo.ready",
        &[("agent", Arg::Str("Antigravity"))], // i18n-ignore
    );
    let ready = fit_text(&ready, 11.0, inner_w, false);
    let terminal = col()
        .absolute(0.0, 28.0)
        .size(Size::Fixed(bar_w), Size::Fixed(DEMO_H - 30.0))
        .fill(t().editor_surface)
        .padding(Edges::all(10.0))
        .gap(2.0)
        .key("onboarding.demo.terminal")
        .flash(onboarding_demo_terminal())
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(16.0))
                .gap(4.0)
                .align(Align::Center)
                .child(El::mono(prompt.to_owned(), 11.0, t().success).size(
                    Size::Fixed(mono_width(prompt, 11.0) + 1.0),
                    Size::Fixed(16.0),
                ))
                .child(El::mono("agy".to_owned(), 11.0, fg_text()).size(
                    Size::Fixed(mono_width("agy", 11.0) + 1.0),
                    Size::Fixed(16.0),
                )),
        )
        .child(El::mono(ready.clone(), 11.0, muted()).size(Size::Fixed(inner_w), Size::Fixed(16.0)))
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(16.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    El::mono("❯".to_owned(), 11.0, t().success)
                        .size(Size::Fixed(8.0), Size::Fixed(16.0)),
                )
                .child(
                    row()
                        .size(Size::Fixed(6.0), Size::Fixed(10.0))
                        .fill(fg_text()),
                ),
        );
    let cli = tr("motion.onboarding.demo.cli");
    let menu_w = 176.0;
    let row_w = menu_w - 10.0;
    let menu = col()
        .absolute(74.0, 30.0)
        .size(Size::Fixed(menu_w), Size::Fixed(105.0))
        .radius(RADIUS_SM)
        .fill(t().popover)
        .border(t().border, 1.0)
        .padding(Edges::all(4.0))
        .gap(0.0)
        .key("onboarding.demo.menu")
        .flash(onboarding_demo_menu())
        .child(demo_menu_row("claude", "Claude", row_w, true, false)) // i18n-ignore
        .child(demo_menu_row("codex", "Codex", row_w, false, false)) // i18n-ignore
        .child(
            row()
                .size(Size::Fixed(row_w), Size::Fixed(7.0))
                .center()
                .child(
                    row()
                        .size(Size::Fixed(row_w), Size::Fixed(1.0))
                        .fill(t().border),
                ),
        )
        .child(demo_menu_row(
            "copilot",
            &format!("Copilot {cli}"), // i18n-ignore
            row_w,
            false,
            false,
        ))
        .child(demo_menu_row(
            "antigravity",
            &format!("Antigravity {cli}"), // i18n-ignore
            row_w,
            false,
            true,
        ));
    let cursor = El::icon(CURSOR_SVG, ICON_MD, fg_text())
        .size(Size::Fixed(13.0), Size::Fixed(17.0))
        .absolute(240.0, 140.0)
        .key("onboarding.demo.cursor")
        .flash(onboarding_demo_cursor());
    col()
        .key("onboarding.demo")
        .size(Size::Fixed(DEMO_W), Size::Fixed(DEMO_H))
        .radius(RADIUS_XS)
        .fill(t().background)
        .border(t().border, 1.0)
        .clip()
        .child(tab_bar)
        .child(messages)
        .child(terminal)
        .child(menu)
        .child(cursor)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one button builder covers plain, icon-leading and shortcut-hinted footer buttons"
)]
fn card_button_with(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    icon: Option<AppIcon>,
    hint: Option<&str>,
    press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
    let text_w = text_width_px(label, FS_SMALL, true);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let hint_w = if hint.is_some() { 26.0 } else { 0.0 };
    let width = ((text_w + 24.0 + icon_w + hint_w).max(48.0) / 4.0).ceil() * 4.0;
    let mut spec = ButtonSpec::new(key, label)
        .variant(if primary {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        })
        .size(ButtonSize::Md32)
        .height(32.0)
        .width(width)
        .font(FS_SMALL)
        .enabled(enabled)
        .radius(RADIUS_MD);
    if let Some(icon) = icon {
        spec = spec.icon(icon);
    }
    if let Some(hint) = hint {
        spec = spec.hint(hint);
    }
    Button::new(spec).on_press(press).build(state)
}

fn card_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    card_button_with(state, key, label, primary, enabled, None, None, press)
}

/// The onboarding card overlay, when the first-run flow is open.
pub(in crate::view) fn onboarding_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.onboarding_visible() {
        return None;
    }
    let step = state.onboarding().step();
    let panel_w = (width - 48.0).clamp(320.0, 580.0);
    let demo_extra = if step == OnboardingStep::Provider {
        DEMO_EXTRA_H
    } else {
        0.0
    };
    let panel_h = BODY_H + demo_extra;
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = tr("onboarding.welcome.title");
    let panel = dialog_surface("onboarding.dialog")
        .role("dialog")
        .label(title.clone())
        .padding(Edges::all(PANEL_PAD))
        .gap(12.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(progress_row(step, inner_w))
        .child(title_block(step, inner_w))
        .child(step_body(state, step, inner_w))
        .child(spacer())
        .child(footer_block(state, step, inner_w));
    // Progress and title stay above the buttons; the step itself scrolls in a short window.
    let Fitted {
        panel,
        panel_h,
        offset,
    } = fit_panel(state, "onboarding", panel, panel_w, panel_h, height, (2, 1));
    let panel = panel.size(Size::Fixed(panel_w), Size::Fixed(panel_h));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    if step == OnboardingStep::Folder {
        // Panel border 1 + padding, then progress (18+12), title (50+12), body to the field.
        let field_y = top - offset + 1.0 + PANEL_PAD + 18.0 + 12.0 + 50.0 + 12.0 + 16.0 + 6.0 + 9.0;
        state.report_field_box(
            "onboarding.folder",
            FieldBox {
                x: left + 1.0 + PANEL_PAD + 1.0 + 10.0,
                y: field_y,
                w: (inner_w - 24.0).max(40.0),
                h: 18.0,
                font: FS_BODY,
            },
        );
    }
    let scrim_el = scrim(
        "onboarding.scrim",
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        |_s: &mut State| {},
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}

/// Short name of a step: the tooltip and the accessible name of its stepper bar.
pub(in crate::view) fn step_name(step: OnboardingStep) -> String {
    tr(match step {
        OnboardingStep::Welcome => "sidebar_home.onboarding.step.welcome",
        OnboardingStep::Language => "sidebar_home.onboarding.step.language",
        OnboardingStep::Theme => "sidebar_home.onboarding.step.theme",
        OnboardingStep::Provider => "sidebar_home.onboarding.step.provider",
        OnboardingStep::Notifications => "sidebar_home.onboarding.step.notifications",
        OnboardingStep::Integrations => "sidebar_home.onboarding.step.integrations",
        OnboardingStep::AgentSurface => "sidebar_home.onboarding.step.agent_surface",
        OnboardingStep::Approval => "sidebar_home.onboarding.step.approval",
        OnboardingStep::Folder => "sidebar_home.onboarding.step.folder",
    })
}

/// Widths of the stepper bars: 24 px idle and 40 px for the current step with 8 px gaps when they
/// fit next to the counter, tighter when the card is narrow.
fn bar_metrics(avail: f32) -> (f32, f32, f32) {
    let count = OnboardingStep::ALL.len() as f32;
    let roomy = 40.0 + 24.0 * (count - 1.0) + 8.0 * (count - 1.0);
    if avail >= roomy {
        return (24.0, 40.0, 8.0);
    }
    let gap = 4.0;
    let idle = ((avail - gap * (count - 1.0) - 16.0) / count)
        .floor()
        .clamp(6.0, 24.0);
    (idle, idle + 16.0, gap)
}

fn progress_row(step: OnboardingStep, width: f32) -> El {
    let current = step.index() + 1;
    let label = tr_args(
        "onboarding.step",
        &[
            ("current", Arg::Usize(current)),
            ("total", Arg::Usize(OnboardingStep::ALL.len())),
        ],
    );
    let label = fit_text(&label, FS_CAPTION, (width * 0.3).max(40.0), false);
    let label_w = text_width_px(&label, FS_CAPTION, false) + 1.0;
    let (idle_w, active_w, gap) = bar_metrics(width - 12.0 - label_w);
    let mut bars = row()
        .size(Size::Auto, Size::Fixed(18.0))
        .gap(gap)
        .align(Align::Center);
    let active_fill = t().foreground;
    let done_base = muted();
    let done_fill =
        crate::view::theme::wash(done_base, (f32::from(done_base.a) * 0.7).round() as u8);
    let upcoming_fill =
        crate::view::theme::wash(done_base, (f32::from(done_base.a) * 0.25).round() as u8);
    for candidate in OnboardingStep::ALL {
        let active = candidate == step;
        let done = candidate.index() < step.index();
        let fill = if active {
            active_fill
        } else if done {
            done_fill
        } else {
            upcoming_fill
        };
        let bar_w = if active { active_w } else { idle_w };
        let title = tr_args(
            "sidebar_home.onboarding.step.go",
            &[
                ("n", Arg::Usize(candidate.index() + 1)),
                ("title", Arg::Str(&step_name(candidate))),
            ],
        );
        let key = format!("onboarding.step.{}", candidate.index());
        let mut item = crate::view::widgets::press::Pressable::new(key, title)
            .frame(row())
            .size(Size::Fixed(bar_w), Size::Fixed(18.0))
            .align(Align::Center)
            .on_press(move |s: &mut State| s.onboarding_go(candidate))
            .child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                    .radius(RADIUS_XXS)
                    .fill(fill),
            );
        if active {
            item = item.checked(true);
        }
        bars = bars.child(item);
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(12.0)
        .align(Align::Center)
        .child(bars)
        .child(spacer())
        .child(fixed_label(&label, FS_CAPTION, muted(), 16.0))
}

fn title_block(step: OnboardingStep, width: f32) -> El {
    let (title_id, subtitle_id) = match step {
        OnboardingStep::Welcome => ("onboarding.welcome.title", "onboarding.welcome.subtitle"),
        OnboardingStep::Language => (
            "sidebar_home.onboarding.language.title",
            "sidebar_home.onboarding.language.subtitle",
        ),
        OnboardingStep::Theme => (
            "sidebar_home.onboarding.theme.title",
            "sidebar_home.onboarding.theme.subtitle",
        ),
        OnboardingStep::Notifications => (
            "sidebar_home.onboarding.notifications.title",
            "sidebar_home.onboarding.notifications.subtitle",
        ),
        OnboardingStep::Integrations => (
            "sidebar_home.onboarding.integrations.title",
            "sidebar_home.onboarding.integrations.subtitle",
        ),
        OnboardingStep::AgentSurface => (
            "sidebar_home.onboarding.agent_surface.title",
            "sidebar_home.onboarding.agent_surface.subtitle",
        ),
        OnboardingStep::Provider => ("onboarding.provider.title", "onboarding.provider.subtitle"),
        OnboardingStep::Approval => ("onboarding.approval.title", "onboarding.approval.subtitle"),
        OnboardingStep::Folder => ("onboarding.folder.title", "onboarding.folder.subtitle"),
    };
    let title = tr(title_id);
    let subtitle = tr(subtitle_id);
    col()
        .size(Size::Grow(1.0), Size::Fixed(50.0))
        .gap(4.0)
        .child(
            El::text(fit_text(&title, 18.0, width, true), FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(width), Size::Fixed(26.0)),
        )
        .child(
            El::text(fit_text(&subtitle, FS_BODY, width, false), FS_BODY, muted())
                .size(Size::Fixed(width), Size::Fixed(18.0)),
        )
}

fn bullet_line(id: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(5.0), Size::Fixed(5.0))
                .radius(RADIUS_CHIP)
                .fill(t().ring),
        )
        .child(fixed_label(
            &fit_text(&tr(id), FS_SMALL, (width - 14.0).max(40.0), false),
            FS_SMALL,
            fg_body(),
            16.0,
        ))
}

fn check_row(label: &str, value: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(22.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label_medium(label, FS_SMALL, muted(), 16.0))
        .child(fixed_label(
            &fit_text(value, FS_SMALL, (width - 90.0).max(60.0), false),
            FS_SMALL,
            fg_text(),
            16.0,
        ))
}

fn step_body(state: &State, step: OnboardingStep, width: f32) -> El {
    let body_h = if step == OnboardingStep::Provider {
        180.0 + DEMO_EXTRA_H
    } else {
        180.0
    };
    let mut body = col().size(Size::Grow(1.0), Size::Fixed(body_h)).gap(6.0);
    match step {
        OnboardingStep::Welcome => {
            body = body
                .child(bullet_line("onboarding.welcome.bullet_chat", width))
                .child(bullet_line("onboarding.welcome.bullet_edit", width))
                .child(bullet_line("onboarding.welcome.bullet_privacy", width));
        }
        OnboardingStep::Language => body = onboarding_steps::language_body(state, width),
        OnboardingStep::Theme => body = onboarding_steps::theme_body(state, width),
        OnboardingStep::Notifications => {
            body = onboarding_steps::notifications_body(state, width);
        }
        OnboardingStep::Integrations => body = onboarding_steps::integrations_body(state, width),
        OnboardingStep::AgentSurface => body = onboarding_steps::agent_surface_body(state, width),
        OnboardingStep::Provider => {
            let check: ProviderCheck = state.onboarding_provider_check();
            let (status_text, status_color) = if check.ready {
                (tr("onboarding.provider.ready"), green())
            } else {
                (tr("onboarding.provider.key_needed"), yellow())
            };
            let provider_label = tr("onboarding.provider.label");
            let model_label = tr("onboarding.provider.model");
            let hint = match check.env_key {
                Some(name) => tr_args(
                    "onboarding.env_name",
                    &[
                        ("label", Arg::Str(&tr("onboarding.provider.environment"))),
                        ("name", Arg::Str(name)),
                    ],
                ),
                None => tr("onboarding.provider.env_hint"),
            };
            body = body
                .child(check_row(&provider_label, &check.provider, width))
                .child(check_row(&model_label, &check.model, width))
                .child(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(22.0))
                        .gap(6.0)
                        .align(Align::Center)
                        .child(
                            row()
                                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                                .radius(RADIUS_CHIP)
                                .fill(status_color),
                        )
                        .child(fixed_label_medium(
                            &status_text,
                            FS_SMALL,
                            status_color,
                            16.0,
                        ))
                        .child(fixed_label(
                            &fit_text(&check.detail, FS_CAPTION, (width - 180.0).max(60.0), false),
                            FS_CAPTION,
                            muted(),
                            16.0,
                        )),
                )
                .child(fixed_label(
                    &fit_text(&hint, FS_CAPTION, width, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                ))
                .child(card_button(
                    state,
                    "onboarding.provider_settings",
                    &tr("onboarding.provider.open_settings"),
                    false,
                    true,
                    |s: &mut State| s.onboarding_open_settings(),
                ))
                .child(launch_demo());
        }
        OnboardingStep::Approval => {
            let current = state.settings().approval_mode;
            let modes = [
                (
                    ApprovalMode::Ask,
                    "onboarding.approval.ask",
                    tr("onboarding.approval.ask.title"),
                    tr("onboarding.approval.ask.desc"),
                ),
                (
                    ApprovalMode::Auto,
                    "onboarding.approval.auto",
                    tr("onboarding.approval.auto.title"),
                    tr("onboarding.approval.auto.desc"),
                ),
                (
                    ApprovalMode::Deny,
                    "onboarding.approval.deny",
                    tr("onboarding.approval.deny.title"),
                    tr("onboarding.approval.deny.desc"),
                ),
            ];
            for (mode, key, label, desc) in modes {
                let selected = current == mode;
                let hovered = state.input().hovered == Some(key);
                let fill = if selected {
                    fg_u8(ALPHA_SOFT)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                };
                body = body.child(
                    crate::view::widgets::press::Pressable::new(key, label.to_owned())
                        .rest(fill)
                        .build(
                            row()
                                .pressed(selected)
                                .size(Size::Fixed(width), Size::Fixed(44.0))
                                .border(
                                    if selected {
                                        t().ring
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                    1.0,
                                )
                                .radius(RADIUS_SM)
                                .padding(Edges::xy(10.0, 4.0))
                                .gap(8.0)
                                .align(Align::Center)
                                .child(
                                    col()
                                        .size(Size::Grow(1.0), Size::Fixed(32.0))
                                        .justify(Justify::Center)
                                        .gap(2.0)
                                        .child(
                                            El::text(label.clone(), FS_SMALL, fg_text())
                                                .medium()
                                                .fit_content()
                                                .height(Size::Fixed(16.0)),
                                        )
                                        .child(fixed_label(&desc, FS_CAPTION, muted(), 14.0)),
                                )
                                .child(
                                    row()
                                        .size(Size::Fixed(12.0), Size::Fixed(12.0))
                                        .radius(RADIUS_SM)
                                        .border(
                                            if selected {
                                                t().primary
                                            } else {
                                                fg_u8(ALPHA_DIM)
                                            },
                                            1.5,
                                        )
                                        .center()
                                        .then_if(selected, |dot| {
                                            dot.child(
                                                row()
                                                    .size(Size::Fixed(5.0), Size::Fixed(5.0))
                                                    .radius(RADIUS_CHIP)
                                                    .fill(t().primary),
                                            )
                                        }),
                                ),
                            move |s: &mut State| s.onboarding_set_approval(mode),
                        ),
                );
            }
        }
        OnboardingStep::Folder => {
            let field_label = tr("onboarding.folder.path_label");
            let budget = (width - 24.0).max(60.0);
            let body_el = state
                .field_by_key("onboarding.folder")
                .map(|field| {
                    single_line_body(
                        state,
                        "onboarding.folder",
                        field,
                        true,
                        &tr("onboarding.folder.placeholder"),
                        budget,
                        FieldLook {
                            font: FS_BODY,
                            color: fg_text(),
                            placeholder_color: dim(),
                            height: 18.0,
                        },
                        None,
                    )
                })
                .unwrap_or_else(|| row().size(Size::Fixed(budget), Size::Fixed(18.0)));
            let field = crate::view::widgets::press::Pressable::new(
                "onboarding.folder",
                field_label.to_owned(),
            )
            .rest(t().background)
            .build(
                row()
                    .role("text")
                    .size(Size::Fixed(width), Size::Fixed(36.0))
                    .border(t().ring, 1.0)
                    .radius(RADIUS_MD)
                    .padding(Edges::xy(10.0, 0.0))
                    .gap(2.0)
                    .align(Align::Center)
                    .child(body_el),
                |_s: &mut State| {},
            );
            let current_label = tr("onboarding.folder.current_label");
            let current = tr_args(
                "onboarding.folder.current",
                &[
                    ("label", Arg::Str(&current_label)),
                    ("path", Arg::Str(&state.cwd_display())),
                ],
            );
            body = body
                .child(fixed_label_medium(&field_label, FS_SMALL, fg_body(), 16.0))
                .child(field)
                .child(fixed_label(
                    &fit_text(&current, FS_CAPTION, width, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                ));
            if let Some(error) = state.onboarding().folder_error() {
                body = body.child(fixed_label(
                    &fit_text(error, FS_SMALL, width, false),
                    FS_SMALL,
                    red(),
                    16.0,
                ));
            }
        }
    }
    body
}

fn footer_block(state: &State, step: OnboardingStep, width: f32) -> El {
    col()
        .size(Size::Grow(1.0), Size::Fixed(45.0))
        .gap(0.0)
        .child(hairline(divider(), 1.0))
        .child(
            footer_row(state, step, width)
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .padding(edges(0.0, 12.0, 0.0, 0.0)),
        )
}

/// The skip confirmation: the question on the left, "No, keep going" and Skip on the right.
fn skip_confirm_row(state: &State, width: f32) -> El {
    let question = format!(
        "{} {}",
        tr("sidebar_home.onboarding.skip_title"),
        tr("sidebar_home.onboarding.skip_body")
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(&question, FS_SMALL, (width - 220.0).max(60.0), false),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(spacer())
        .child(card_button(
            state,
            "onboarding.keep_going",
            &tr("sidebar_home.onboarding.keep_going"),
            true,
            true,
            |s: &mut State| s.onboarding_cancel_skip(),
        ))
        .child(card_button(
            state,
            "onboarding.skip_confirm",
            &tr("onboarding.skip"),
            false,
            true,
            |s: &mut State| s.onboarding_skip(),
        ))
}

fn footer_row(state: &State, step: OnboardingStep, width: f32) -> El {
    if state.onboarding().skip_confirming() {
        return skip_confirm_row(state, width);
    }
    let mut row_el = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .align(Align::Center)
        .child(card_button(
            state,
            "onboarding.skip",
            &tr("onboarding.skip"),
            false,
            true,
            |s: &mut State| s.onboarding_request_skip(),
        ))
        .child(spacer());
    if step.previous().is_some() {
        row_el = row_el.child(card_button_with(
            state,
            "onboarding.back",
            &tr("onboarding.back"),
            false,
            true,
            Some(AppIcon::ChevronLeft),
            None,
            |s: &mut State| s.onboarding_back(),
        ));
    }
    if step == OnboardingStep::Folder {
        row_el = row_el
            .child(card_button(
                state,
                "onboarding.open_folder",
                &tr("onboarding.open_folder"),
                true,
                true,
                |s: &mut State| s.onboarding_open_folder(),
            ))
            .child(card_button(
                state,
                "onboarding.next",
                &tr("onboarding.finish"),
                false,
                true,
                |s: &mut State| s.onboarding_next(),
            ));
    } else {
        row_el = row_el.child(card_button_with(
            state,
            "onboarding.next",
            &tr("onboarding.next"),
            true,
            true,
            None,
            Some("↵"),
            |s: &mut State| s.onboarding_next(),
        ));
    }
    row_el
}

/// The dialog shown on the first start after a crash (built with the shared dialog parts in
/// `overlay_dialogs::platform`).
pub(in crate::view) fn crash_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    crate::view::overlay_dialogs::crash_overlay(state, width, height)
}
