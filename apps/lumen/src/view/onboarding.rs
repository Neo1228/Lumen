//! First-run onboarding card and the local crash report dialog.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{ApprovalMode, CrashReport, FieldBox, OnboardingStep, ProviderCheck};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, SCRIM_ALPHA, dim,
    divider, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, hairline, modal_overlay, scrim, spacer,
};

const PANEL_PAD: f32 = 24.0;
const BODY_H: f32 = 391.0;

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
    let text_w = text_width_px(label, FS_SMALL, true);
    let icon_w = if icon.is_some() { 16.0 + 4.0 } else { 0.0 };
    let hint_w = if hint.is_some() { 20.0 + 6.0 } else { 0.0 };
    let width = ((text_w + 24.0 + icon_w + hint_w).max(48.0) / 4.0).ceil() * 4.0;
    let is_hovered = state.input().hovered == Some(key);
    let (fill, color) = if primary {
        (
            if is_hovered && enabled {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else if is_hovered && enabled {
        (fg_u8(ALPHA_HOVER), fg_text())
    } else {
        (Color::TRANSPARENT, muted())
    };
    let mut button = row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .fill(fill)
        .radius(RADIUS_MD)
        .gap(4.0)
        .center();
    if let Some(icon) = icon {
        button = button.child(El::icon(icons::svg(icon), 14.0, color));
    }
    button = button.child(
        El::text(label.to_owned(), FS_SMALL, color)
            .medium()
            .size(Size::Fixed(text_w + 1.0), Size::Fixed(16.0)),
    );
    if let Some(hint) = hint {
        button = button.child(
            row()
                .size(Size::Fixed(20.0), Size::Fixed(16.0))
                .radius(4.0)
                .border(Color::rgba(color.r, color.g, color.b, 64), 1.0)
                .center()
                .child(
                    El::text(hint.to_owned(), 10.0, color)
                        .medium()
                        .size(Size::Fixed(10.0), Size::Fixed(14.0)),
                ),
        );
    }
    if enabled {
        button = button.on_press(press);
    }
    button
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
    let panel_h = BODY_H.min((height - 48.0).max(280.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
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
        .child(footer_block(state, step));
    if step == OnboardingStep::Folder {
        // Panel border 1 + padding, then progress (18+12), title (50+12), body to the field.
        let field_y = top + 1.0 + PANEL_PAD + 18.0 + 12.0 + 50.0 + 12.0 + 16.0 + 6.0 + 9.0;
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

fn progress_row(step: OnboardingStep, width: f32) -> El {
    let mut bars = row()
        .size(Size::Auto, Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center);
    let active_fill = t().foreground;
    let done_base = muted();
    let done_fill = Color::rgba(
        done_base.r,
        done_base.g,
        done_base.b,
        (f32::from(done_base.a) * 0.7).round() as u8,
    );
    let upcoming_fill = Color::rgba(
        done_base.r,
        done_base.g,
        done_base.b,
        (f32::from(done_base.a) * 0.25).round() as u8,
    );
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
        let bar_w = if active { 40.0 } else { 24.0 };
        let title = match candidate {
            OnboardingStep::Welcome => tr("onboarding.welcome.title"),
            OnboardingStep::Provider => tr("onboarding.provider.title"),
            OnboardingStep::Approval => tr("onboarding.approval.title"),
            OnboardingStep::Folder => tr("onboarding.folder.title"),
        };
        let key = format!("onboarding.step.{}", candidate.index());
        let mut item = row()
            .button(key, title)
            .size(Size::Fixed(bar_w), Size::Fixed(18.0))
            .align(Align::Center)
            .on_press(move |s: &mut State| s.onboarding_go(candidate))
            .child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                    .radius(2.0)
                    .fill(fill),
            );
        if active {
            item = item.checked(true);
        }
        bars = bars.child(item);
    }
    let current = step.index() + 1;
    let label = tr_args(
        "onboarding.step",
        &[
            ("current", Arg::Usize(current)),
            ("total", Arg::Usize(OnboardingStep::ALL.len())),
        ],
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(12.0)
        .align(Align::Center)
        .child(bars)
        .child(spacer())
        .child(fixed_label(
            &fit_text(&label, FS_CAPTION, (width - 100.0).max(40.0), false),
            FS_CAPTION,
            muted(),
            16.0,
        ))
}

fn title_block(step: OnboardingStep, width: f32) -> El {
    let (title_id, subtitle_id) = match step {
        OnboardingStep::Welcome => ("onboarding.welcome.title", "onboarding.welcome.subtitle"),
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
            El::text(fit_text(&title, 18.0, width, true), 18.0, fg_text())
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
                .radius(2.5)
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
    let mut body = col().size(Size::Grow(1.0), Size::Fixed(180.0)).gap(6.0);
    match step {
        OnboardingStep::Welcome => {
            body = body
                .child(bullet_line("onboarding.welcome.bullet_chat", width))
                .child(bullet_line("onboarding.welcome.bullet_edit", width))
                .child(bullet_line("onboarding.welcome.bullet_privacy", width));
        }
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
                                .radius(3.0)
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
                ));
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
                    row()
                        .button(key, label.to_owned())
                        .checked(selected)
                        .size(Size::Fixed(width), Size::Fixed(44.0))
                        .fill(fill)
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
                        .on_press(move |s: &mut State| s.onboarding_set_approval(mode))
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
                                .radius(6.0)
                                .border(if selected { t().primary } else { fg_u8(70) }, 1.5)
                                .center()
                                .then_if(selected, |dot| {
                                    dot.child(
                                        row()
                                            .size(Size::Fixed(5.0), Size::Fixed(5.0))
                                            .radius(2.5)
                                            .fill(t().primary),
                                    )
                                }),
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
            let field = row()
                .button("onboarding.folder", field_label.to_owned())
                .role("text")
                .size(Size::Fixed(width), Size::Fixed(36.0))
                .fill(t().background)
                .border(t().ring, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(10.0, 0.0))
                .gap(2.0)
                .align(Align::Center)
                .on_press(|_s: &mut State| {})
                .child(body_el);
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

fn footer_block(state: &State, step: OnboardingStep) -> El {
    col()
        .size(Size::Grow(1.0), Size::Fixed(45.0))
        .gap(0.0)
        .child(hairline(divider(), 1.0))
        .child(
            footer_row(state, step)
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .padding(edges(0.0, 12.0, 0.0, 0.0)),
        )
}

fn footer_row(state: &State, step: OnboardingStep) -> El {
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
            |s: &mut State| s.onboarding_skip(),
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

/// The dialog shown on the first start after a crash: the local record and two actions.
pub(in crate::view) fn crash_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let report: &CrashReport = state.crash_report()?;
    let panel_w = (width - 48.0).clamp(320.0, 640.0);
    let dialog = state.crash_dialog();
    let preview_lines = dialog.map_or(0, |d| d.text().lines().count().clamp(1, 6));
    let preview_h = if dialog.is_some() { 18.0 + 10.0 + preview_lines as f32 * 16.0 + 16.0 } else { 0.0 };
    let button_rows = if dialog.is_some() { 2.0 } else { 1.0 };
    let panel_h = (330.0 + preview_h + (button_rows - 1.0) * 42.0).min((height - 48.0).max(260.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = tr("crash.title");
    let subtitle = tr("crash.subtitle");
    let message = if report.message.is_empty() {
        tr("crash.no_message")
    } else {
        report.message.clone()
    };
    let location = if report.location.is_empty() {
        tr("crash.unknown_location")
    } else {
        report.location.clone()
    };
    let version = if report.version.is_empty() {
        "-"
    } else {
        report.version.as_str()
    };
    let info = |label: &str, value: &str| {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(34.0))
            .gap(2.0)
            .child(fixed_label_medium(label, FS_CAPTION, muted(), 14.0))
            .child(fixed_label(
                &fit_text(value, FS_SMALL, inner_w, false),
                FS_SMALL,
                fg_text(),
                16.0,
            ))
    };
    let panel = dialog_surface("crash.dialog")
        .role("dialog")
        .label(title.clone())
        .padding(Edges::all(PANEL_PAD))
        .gap(10.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            El::text(title.clone(), 18.0, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(22.0)),
        )
        .child(
            El::text(
                fit_text(&subtitle, FS_BODY, inner_w, false),
                FS_BODY,
                muted(),
            )
            .size(Size::Fixed(inner_w), Size::Fixed(36.0)),
        )
        .child(info(&tr("crash.message"), &message))
        .child(info(&tr("crash.location"), &location))
        .child(info(
            &tr("crash.version"),
            &format!("{version} · {}", state.data_dir().display()),
        ))
        .child(preview_block(dialog, inner_w))
        .child(spacer())
        .child(crash_actions(state, inner_w));
    let scrim_el = scrim(
        "crash.scrim",
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.dismiss_crash_dialog(),
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}

/// The redacted report text (what Copy and Send use), when the store holds one.
fn preview_block(dialog: Option<&crate::state::CrashDialog>, width: f32) -> El {
    let Some(dialog) = dialog else {
        return col().size(Size::Fixed(width), Size::Fixed(0.0));
    };
    let text = dialog.text();
    let lines = text.lines().count().clamp(1, 6);
    let (block, _) = crate::view::overlay_dialogs::mono_block(&text, width, lines);
    col()
        .size(Size::Fixed(width), Size::Fixed(18.0 + 10.0 + lines as f32 * 16.0 + 16.0))
        .gap(10.0)
        .child(fixed_label_medium(&tr("platform.crash.preview"), FS_CAPTION, muted(), 18.0))
        .child(block)
}

/// Dismiss and open-folder, plus (with a stored report) copy, delete, issue and gated upload.
fn crash_actions(state: &State, width: f32) -> El {
    let has_report = state.crash_dialog().is_some();
    let mut rows = col().size(Size::Fixed(width), Size::Fixed(if has_report { 74.0 } else { 32.0 })).gap(10.0);
    if has_report {
        let mut first = row().size(Size::Fixed(width), Size::Fixed(32.0)).gap(8.0).align(Align::Center);
        first = first
            .child(card_button(state, "crash.delete", &tr("platform.crash.delete"), false, true, |s: &mut State| s.delete_crash_report()))
            .child(card_button(state, "crash.copy", &tr("platform.crash.copy"), false, true, |s: &mut State| s.copy_crash_report()))
            .child(card_button(state, "crash.issue", &tr("platform.crash.issue"), false, true, |s: &mut State| s.open_crash_issue()));
        if state.crash_endpoint_configured() {
            first = first.child(card_button(state, "crash.send", &tr("platform.crash.send"), false, true, |s: &mut State| s.send_crash_report()));
        }
        rows = rows.child(first);
    }
    rows.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(32.0))
            .gap(8.0)
            .align(Align::Center)
            .child(spacer())
            .child(card_button(state, "crash.dismiss", &tr("crash.dismiss"), false, true, |s: &mut State| s.dismiss_crash_dialog()))
            .child(card_button(state, "crash.open_folder", &tr("crash.open_folder"), true, true, |s: &mut State| s.open_crash_folder())),
    )
}
