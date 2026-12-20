//! Platform dialogs: the first-run telemetry consent card, the local telemetry log viewer and the
//! update pill that sits under the sidebar. Built from the same dialog parts as the other
//! product overlays (see the parent module).

use super::*;
use crate::state::{TelemetryPane, UpdatePill, UpdateStage};

/// A bordered block of wrapped mono-spaced text lines, at most `max_lines` tall.
fn mono_block(text: &str, width: f32, max_lines: usize) -> (El, f32) {
    let lines = wrap_mono(text, FS_TINY, width - 24.0);
    let shown = lines.len().min(max_lines);
    let height = shown as f32 * 16.0 + 16.0;
    let mut body = col()
        .size(Size::Fixed(width - 24.0), Size::Fixed(shown as f32 * 16.0))
        .gap(0.0);
    for line in lines.iter().take(shown) {
        body = body.child(
            El::mono(line.clone(), FS_TINY, muted())
                .size(Size::Fixed(width - 24.0), Size::Fixed(16.0)),
        );
    }
    let block = row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(t().input, t().background), 1.0)
        .padding(edges(12.0, 8.0, 12.0, 8.0))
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
                    ButtonTone::Ghost,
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
        .map_or(0.0, |(_, h)| 18.0 + 6.0 + h + DIALOG_GAP);
    let panel_h = (2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + 18.0
        + 18.0
        + 18.0
        + 6.0
        + list_h
        + DIALOG_GAP * 5.0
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
            18.0,
        ))
        .child(fixed_label(
            &fit_text(&destination, FS_SMALL, inner_w, false),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(fixed_label_medium(
            &tr("platform.viewer.recent"),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(list_el);
    if let Some((block, _)) = preview_part {
        content = content
            .child(fixed_label_medium(
                &tr("platform.viewer.preview_title"),
                FS_SMALL,
                muted(),
                18.0,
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
        UpdateStage::None => tr_args(
            "platform.update.pill_available",
            &[("version", Arg::Str(&pill.version))],
        ),
    }
}

/// The pill row under the sidebar's session list: one button that opens the update dialog.
pub(in crate::view) fn update_pill_row(state: &State, width: f32) -> Option<El> {
    let pill = state.update_pill()?;
    let text = pill_text(&pill);
    let hovered = state.input().hovered == Some("sidebar.update");
    let inner_w = width - 2.0 * 8.0 - 2.0 * 12.0;
    let shown = fit_text(&text, FS_SMALL, inner_w, true);
    Some(
        row()
            .size(Size::Grow(1.0), Size::Fixed(crate::state::PILL_ROW_H))
            .padding(edges(8.0, 0.0, 8.0, 8.0))
            .align(Align::Center)
            .child(
                row()
                    .button("sidebar.update", text.clone())
                    .enter(crate::view::widgets::enter::update_card("sidebar.update"))
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .radius(RADIUS_MD)
                    .fill(if hovered {
                        over(accent(), t().background)
                    } else {
                        Color::rgba(accent().r, accent().g, accent().b, 40)
                    })
                    .border(Color::rgba(accent().r, accent().g, accent().b, 90), 1.0)
                    .padding(Edges::xy(12.0, 0.0))
                    .align(Align::Center)
                    .on_press(|s: &mut State| s.open_update_dialog())
                    .child(fixed_label_medium(&shown, FS_SMALL, fg_text(), 18.0)),
            ),
    )
}

/// The first-start crash dialog: what happened, the redacted report as it would be copied or
/// sent, and the ways to deal with it.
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
        "-".to_owned()
    } else {
        report.version.clone()
    };
    let info = |name: &str, value: &str| {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(40.0))
            .gap(2.0)
            .child(fixed_label_medium(name, FS_SMALL, muted(), 18.0))
            .child(fixed_label(
                &fit_text(value, FS_BODY, inner_w, false),
                FS_BODY,
                fg_text(),
                20.0,
            ))
    };
    let mut content = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(title_line(&label, inner_w))
        .child(subtitle_el)
        .child(info(
            &tr("crash.message"),
            message.lines().next().unwrap_or(""),
        ))
        .child(info(&tr("crash.location"), &location))
        .child(info(
            &tr("crash.version"),
            &format!("{version} · {}", state.data_dir().display()),
        ));
    let mut preview_h = 0.0;
    if let Some(dialog) = dialog {
        let text = dialog.text();
        let (block, block_h) = mono_block(&text, inner_w, 6);
        preview_h = 18.0 + DIALOG_GAP + block_h + DIALOG_GAP;
        content = content
            .child(fixed_label_medium(
                &tr("platform.crash.preview"),
                FS_SMALL,
                muted(),
                18.0,
            ))
            .child(block);
    }
    content = content.child(spacer());
    let mut button_rows = 1.0;
    if dialog.is_some() {
        button_rows = 2.0;
        let mut first = vec![
            dialog_button(
                state,
                "crash.delete",
                &tr("platform.crash.delete"),
                ButtonTone::Danger,
                false,
                |s: &mut State| s.delete_crash_report(),
            ),
            dialog_button(
                state,
                "crash.copy",
                &tr("platform.crash.copy"),
                ButtonTone::Outline,
                false,
                |s: &mut State| s.copy_crash_report(),
            ),
            dialog_button(
                state,
                "crash.issue",
                &tr("platform.crash.issue"),
                ButtonTone::Outline,
                false,
                |s: &mut State| s.open_crash_issue(),
            ),
        ];
        if state.crash_endpoint_configured() {
            first.push(dialog_button(
                state,
                "crash.send",
                &tr("platform.crash.send"),
                ButtonTone::Outline,
                false,
                |s: &mut State| s.send_crash_report(),
            ));
        }
        content = content.child(footer_row(inner_w, first));
    }
    content = content.child(footer_row(
        inner_w,
        vec![
            spacer(),
            dialog_button(
                state,
                "crash.dismiss",
                &tr("crash.dismiss"),
                ButtonTone::Outline,
                false,
                |s: &mut State| s.dismiss_crash_dialog(),
            ),
            dialog_button(
                state,
                "crash.open_folder",
                &tr("crash.open_folder"),
                ButtonTone::Primary,
                false,
                |s: &mut State| s.open_crash_folder(),
            ),
        ],
    ));
    let panel_h = (2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + subtitle_h
        + 3.0 * 40.0
        + preview_h
        + button_rows * BUTTON_H
        + (6.0 + button_rows) * DIALOG_GAP)
        .min((height - 48.0).max(260.0));
    let panel = dialog_surface("crash.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content);
    Some(modal_frame(
        "crash.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.dismiss_crash_dialog(),
    ))
}
