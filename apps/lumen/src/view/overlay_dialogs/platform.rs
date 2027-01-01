//! Platform dialogs: the first-run telemetry consent card, the local telemetry log viewer and the
//! update pill that sits under the sidebar. Built from the same dialog parts as the other
//! product overlays (see the parent module).

use super::*;
use crate::icons::{self, AppIcon};
use crate::state::{TelemetryPane, UpdateAction, UpdatePill, UpdateStage};
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::dialog_scroll::fit_panel;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, RADIUS_SM, TEXT_PAIR_H, accent, wash,
};

/// A bordered block of wrapped mono-spaced text lines, at most `max_lines` tall.
fn mono_block(text: &str, width: f32, max_lines: usize) -> (El, f32) {
    let lines = wrap_mono(text, FS_CAPTION, width - 24.0);
    let shown = lines.len().min(max_lines);
    let height = shown as f32 * 16.0 + 16.0;
    let mut body = col()
        .size(Size::Fixed(width - 24.0), Size::Fixed(shown as f32 * 16.0))
        .gap(0.0);
    for line in lines.iter().take(shown) {
        body = body.child(
            El::mono(line.clone(), FS_CAPTION, muted())
                .size(Size::Fixed(width - 24.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let block = row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(t().surface)
        .border(over(t().border_raised, t().surface), 1.0)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .child(body);
    (block, height)
}

/// The first-run consent card. Both answers are equal buttons; Enter and Escape decline.
pub(super) fn consent_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(340.0, 520.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("platform.consent.title");
    let (body_el, body_h) = wrapped_lines(
        &tr("platform.consent.body"),
        FS_BODY,
        muted(),
        inner_w,
        LINE_H_BODY,
    );
    let panel_h = (2.0 * PANEL_PAD + 2.0 + 24.0 + DIALOG_GAP + body_h + DIALOG_GAP + BUTTON_H)
        .min((height - 48.0).max(220.0));
    let content = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(title_line(&label, inner_w))
        .child(body_el)
        .child(spacer())
        .child(footer_row(
            inner_w,
            vec![
                dialog_button(
                    state,
                    "consent.preview",
                    &tr("platform.consent.preview"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.set_telemetry_viewer(true),
                ),
                spacer(),
                dialog_button(
                    state,
                    "consent.no",
                    &tr("platform.consent.no"),
                    ButtonTone::Outline,
                    true,
                    |s: &mut State| s.set_telemetry_choice(false),
                ),
                dialog_button(
                    state,
                    "consent.yes",
                    &tr("platform.consent.yes"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.set_telemetry_choice(true),
                ),
            ],
        ));
    let panel = dialog_surface("consent.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content);
    modal_frame(
        "consent.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| {
            s.set_telemetry_choice(false);
        },
    )
}

fn off_reason(pane: &TelemetryPane) -> String {
    pane.off_reason.map(tr).unwrap_or_default()
}

/// The local event log: state line, destination, newest events and the exact next upload.
pub(super) fn telemetry_viewer_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(360.0, 640.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("platform.viewer.title");
    let pane = state.telemetry_pane();
    let status = if pane.enabled {
        tr_args(
            "platform.viewer.state_on",
            &[
                ("logged", Arg::Str(&pane.logged.to_string())),
                ("queued", Arg::Str(&pane.queued.to_string())),
            ],
        )
    } else {
        tr_args(
            "platform.viewer.state_off",
            &[("reason", Arg::Str(&off_reason(&pane)))],
        )
    };
    let destination = if pane.endpoint.is_empty() {
        tr("platform.viewer.not_sent")
    } else {
        tr_args(
            "platform.viewer.sent_to",
            &[("endpoint", Arg::Str(&pane.endpoint))],
        )
    };
    let mut list = state.telemetry_event_lines(8).join("\n");
    if list.is_empty() {
        list = tr("platform.viewer.empty");
    }
    let (list_el, list_h) = mono_block(list.trim_end(), inner_w, 8);
    let preview = state.telemetry_preview();
    let preview_part = preview.as_ref().map(|text| {
        let (block, block_h) = mono_block(text, inner_w, 6);
        (block, block_h)
    });
    let preview_h = preview_part
        .as_ref()
        .map_or(0.0, |(_, h)| LINE_H_SMALL + h + 2.0 * DIALOG_GAP);
    let panel_h = (2.0 * PANEL_PAD
        + 24.0
        + LINE_H_BODY
        + LINE_H_SMALL
        + LINE_H_SMALL
        + list_h
        + DIALOG_GAP * 6.0
        + preview_h
        + BUTTON_H)
        .min((height - 48.0).max(260.0));
    let mut content = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(title_line(&label, inner_w))
        .child(fixed_label(
            &fit_text(&status, FS_BODY, inner_w, false),
            FS_BODY,
            fg_text(),
            LINE_H_BODY,
        ))
        .child(fixed_label(
            &fit_text(&destination, FS_SMALL, inner_w, false),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(fixed_label_medium(
            &tr("platform.viewer.recent"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(list_el);
    if let Some((block, _)) = preview_part {
        content = content
            .child(fixed_label_medium(
                &tr("platform.viewer.preview_title"),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ))
            .child(block);
    }
    content = content.child(spacer()).child(footer_row(
        inner_w,
        vec![
            dialog_button(
                state,
                "telemetry.delete",
                &tr("platform.viewer.delete"),
                ButtonTone::Danger,
                false,
                |s: &mut State| s.delete_telemetry_data(),
            ),
            spacer(),
            dialog_button(
                state,
                "telemetry.close",
                &tr("overlay.action.close"),
                ButtonTone::Primary,
                false,
                |s: &mut State| s.set_telemetry_viewer(false),
            ),
        ],
    ));
    let panel = dialog_surface("telemetry.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content);
    modal_frame(
        "telemetry.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| {
            s.set_telemetry_viewer(false);
        },
    )
}

/// The text of the sidebar pill for an update in `pill.stage`.
fn pill_text(pill: &UpdatePill) -> String {
    match &pill.stage {
        UpdateStage::Downloading => tr_args(
            "platform.update.pill_downloading",
            &[("percent", Arg::Str(&pill.percent.unwrap_or(0).to_string()))],
        ),
        UpdateStage::Ready | UpdateStage::Installing => tr("platform.update.pill_ready"),
        UpdateStage::Blocked(_) | UpdateStage::Failed(_) => tr("platform.update.pill_attention"),
        UpdateStage::None => tr("platform.update.pill_available"),
    }
}

/// The pill row under the sidebar's session list: a split trigger (opens the update dialog) with
/// a phase icon and a compact action button (Update / Restart / Retry).
pub(in crate::view) fn update_pill_row(state: &State, width: f32) -> Option<El> {
    let pill = state.update_pill()?;
    let text = pill_text(&pill);
    let hovered = state.input().hovered == Some("sidebar.update");
    let failed = matches!(pill.stage, UpdateStage::Blocked(_) | UpdateStage::Failed(_));
    let tone = if failed { t().danger } else { accent() };
    let tone_ink = if failed { t().danger } else { fg_text() };
    // The button is there only for a step that works here; otherwise the row opens the dialog.
    let step = match state.update_main_action() {
        Some(UpdateAction::Download | UpdateAction::Retry) => {
            Some((tr("agents.update"), true, "download"))
        }
        Some(UpdateAction::Install) => Some((tr("settings.restart"), true, "install")),
        Some(UpdateAction::Cancel) => Some((tr("agents.update"), false, "busy")),
        None if pill.stage == UpdateStage::Installing => Some((tr("agents.update"), false, "busy")),
        None => None,
    };
    let action_w = step.as_ref().map_or(0.0, |(label, ..)| {
        (text_width_px(label, FS_SMALL, true) + 16.0).ceil()
    });
    let icon_w = 14.0 + 6.0;
    let inner_w = width - 2.0 * 8.0 - 2.0 * 12.0;
    let shown = fit_text(
        &text,
        FS_SMALL,
        (inner_w - icon_w - action_w - 12.0).max(24.0),
        true,
    );
    let phase_icon = match &pill.stage {
        UpdateStage::Downloading => crate::view::widgets::loading_spinner(ICON_MD, tone_ink),
        UpdateStage::Ready | UpdateStage::Installing => {
            El::icon(icons::svg(AppIcon::CircleCheck), ICON_MD, tone_ink)
        }
        UpdateStage::Blocked(_) | UpdateStage::Failed(_) => {
            El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, tone_ink)
        }
        UpdateStage::None => El::icon(icons::svg(AppIcon::ArrowDown), ICON_MD, tone_ink),
    };
    let action = step.map(|(action_label, action_enabled, action_key)| {
        let button = crate::view::widgets::press::Pressable::new(
            format!("sidebar.update.action.{action_key}"),
            action_label.clone(),
        )
        .frame(row())
        .size(
            Size::Fixed(action_w.max(44.0)),
            Size::Fixed(CONTROL_COMPACT),
        )
        .radius(RADIUS_SM)
        .fill(if failed {
            wash(tone, if action_enabled { 31 } else { 18 })
        } else {
            wash(tone, if action_enabled { 64 } else { 28 })
        })
        .padding(Edges::xy(SPACE_MD, 0.0))
        .center()
        .child(fixed_label_medium(
            &action_label,
            FS_SMALL,
            tone_ink,
            LINE_H_SMALL,
        ));
        let stage = pill.stage.clone();
        crate::view::widgets::press::gate(button, action_enabled, move |s: &mut State| match &stage
        {
            UpdateStage::Ready => s.install_update(),
            _ => s.download_update(),
        })
    });
    Some(
        row()
            .size(Size::Grow(1.0), Size::Fixed(crate::state::PILL_ROW_H))
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, SPACE_MD))
            .align(Align::Center)
            .gap(SPACE_XS)
            .child(
                crate::view::widgets::press::Pressable::new("sidebar.update", text)
                    .rest(if hovered {
                        over(tone, t().surface)
                    } else {
                        wash(tone, if failed { 31 } else { 40 })
                    })
                    .build(
                        row()
                            .enter(crate::view::widgets::enter::update_card("sidebar.update"))
                            .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                            .radius(RADIUS_MD)
                            .border(wash(tone, if failed { 120 } else { 90 }), 1.0)
                            .padding(Edges::xy(SPACE_MD, 0.0))
                            .gap(SPACE_SM)
                            .align(Align::Center)
                            .child(phase_icon)
                            .child(fixed_label_medium(&shown, FS_SMALL, tone_ink, LINE_H_SMALL)),
                        |s: &mut State| s.open_update_popover(),
                    ),
            )
            .children(action),
    )
}

/// The first-start crash dialog: what happened, the redacted report as it would be copied or
/// sent, and the ways to deal with it.
/// Where the record lives, with the way there beside it.
fn data_folder_row(state: &State, width: f32) -> El {
    let label = tr("crash.open_folder");
    let button = dialog_button(
        state,
        "crash.open_folder",
        &label,
        ButtonTone::Outline,
        false,
        State::open_crash_folder,
    );
    let button_w = match button.style.width {
        Size::Fixed(w) => w,
        _ => 0.0,
    };
    let text_w = (width - button_w - 8.0).max(80.0);
    let path = state.data_dir().display().to_string();
    row()
        .size(Size::Fixed(width), Size::Fixed(2.0 * LINE_H_SMALL))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            col()
                .size(Size::Fixed(text_w), Size::Fixed(2.0 * LINE_H_SMALL))
                .child(fixed_label_medium(
                    &tr("ui_polish.data_folder"),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                ))
                .child(fixed_label(
                    &crate::view::text::fit_mono_left(&path, FS_SMALL, text_w),
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                )),
        )
        .child(button)
}

pub(in crate::view) fn crash_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let report = state.crash_report()?;
    let dialog = state.crash_dialog();
    let panel_w = (width - 48.0).clamp(340.0, 640.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("crash.title");
    let (subtitle_el, subtitle_h) = wrapped_lines(
        &tr("crash.subtitle"),
        FS_BODY,
        muted(),
        inner_w,
        LINE_H_BODY,
    );
    // The report keeps the platform's English record; the dialog says it in the UI language.
    let message = if report.message.is_empty() {
        tr("crash.no_message")
    } else if report
        .message
        .starts_with("previous session ended abnormally")
    {
        tr("visual_fix.crash.abnormal_exit")
    } else {
        report.message.clone()
    };
    let location = if report.location.is_empty() {
        tr("crash.unknown_location")
    } else {
        report.location.clone()
    };
    let version = if report.version.is_empty() {
        "-".to_owned()
    } else {
        report.version.clone()
    };
    let info = |name: &str, value: &str| {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(TEXT_PAIR_H))
            .gap(0.0)
            .child(fixed_label_medium(name, FS_SMALL, muted(), LINE_H_SMALL))
            .child(fixed_label(
                &fit_text(value, FS_BODY, inner_w, false),
                FS_BODY,
                fg_text(),
                LINE_H_BODY,
            ))
    };
    let mut content = dialog_surface("crash.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(DIALOG_GAP)
        .child(title_line(&label, inner_w))
        .child(subtitle_el)
        .child(info(
            &tr("crash.message"),
            message.lines().next().unwrap_or(""),
        ))
        .child(info(&tr("crash.location"), &location))
        .child(info(&tr("crash.version"), &version))
        .child(data_folder_row(state, inner_w));
    let mut preview_h = 0.0;
    if let Some(dialog) = dialog {
        let text = dialog.text();
        let (block, block_h) = mono_block(&text, inner_w, 6);
        preview_h = LINE_H_SMALL + DIALOG_GAP + block_h + DIALOG_GAP;
        content = content
            .child(fixed_label_medium(
                &tr("platform.crash.preview"),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ))
            .child(block);
    }
    // One row: the destructive action alone on the left, the answers on the right with the
    // primary one last.
    let button = |key: &str, id: &str, tone, press: fn(&mut State)| {
        dialog_button(state, key, &tr(id), tone, false, press)
    };
    let mut decide = Vec::new();
    if dialog.is_some() {
        decide.push(button(
            "crash.delete",
            "platform.crash.delete",
            ButtonTone::DangerOutline,
            State::delete_crash_report,
        ));
    }
    decide.push(spacer());
    if dialog.is_some() {
        decide.push(button(
            "crash.copy",
            "platform.crash.copy",
            ButtonTone::Outline,
            State::copy_crash_report,
        ));
    }
    decide.push(button(
        "crash.dismiss",
        "crash.dismiss",
        ButtonTone::Outline,
        State::dismiss_crash_dialog,
    ));
    if dialog.is_some() {
        let send = state.crash_endpoint_configured();
        decide.push(button(
            "crash.issue",
            "platform.crash.issue",
            if send {
                ButtonTone::Outline
            } else {
                ButtonTone::Primary
            },
            State::open_crash_issue,
        ));
        if send {
            decide.push(button(
                "crash.send",
                "platform.crash.send",
                ButtonTone::Primary,
                State::send_crash_report,
            ));
        }
    }
    content = content.child(footer_row(inner_w, decide));
    let panel_h = 2.0 * PANEL_PAD
        + 24.0
        + subtitle_h
        + 3.0 * TEXT_PAIR_H
        + 2.0 * LINE_H_SMALL
        + preview_h
        + BUTTON_H
        + 6.0 * DIALOG_GAP;
    // A short window keeps the title and the buttons and scrolls the record between them.
    let fitted = fit_panel(state, "crash", content, panel_w, panel_h, height, (1, 1));
    Some(modal_frame(
        "crash.scrim",
        &label,
        fitted.panel,
        panel_w,
        fitted.panel_h,
        width,
        height,
        |s: &mut State| s.dismiss_crash_dialog(),
    ))
}
