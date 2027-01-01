//! What's New and the update dialog and popover.

use super::*;
use crate::state::UpdateAction;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, ICON_MD, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_SM, RADIUS_XS, SPACE_XS, accent, divider, green, red, yellow,
};

// ---- what's new --------------------------------------------------------------------

/// Release highlights shown in the what's new dialog: (title id, body id).
pub(super) const WHATS_NEW: [(&str, &str); 3] = [
    (
        "overlay.whatsnew.item1.title",
        "overlay.whatsnew.item1.body",
    ),
    (
        "overlay.whatsnew.item3.title",
        "overlay.whatsnew.item3.body",
    ),
    (
        "overlay.whatsnew.item4.title",
        "overlay.whatsnew.item4.body",
    ),
];

pub(super) fn whats_new_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 520.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.whatsnew.title");
    let version = env!("CARGO_PKG_VERSION");
    let subtitle = tr_args(
        "overlay.whatsnew.subtitle",
        &[("version", Arg::Str(version))],
    );
    let mut body = col().size(Size::Grow(1.0), Size::Auto).gap(SPACE_LG);
    let mut body_h = 0.0_f32;
    for (made, (title_id, body_id)) in WHATS_NEW.into_iter().enumerate() {
        let title = tr(title_id);
        let (text, text_h) = wrapped_lines(
            &tr(body_id),
            FS_SMALL,
            muted(),
            inner_w - 16.0,
            LINE_H_SMALL,
        );
        let row_h = LINE_H_BODY + SPACE_XS + text_h;
        if made > 0 {
            body_h += 12.0;
        }
        body_h += row_h;
        body = body.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                .gap(SPACE_MD)
                .align(Align::Start)
                .child(
                    row()
                        .size(Size::Fixed(8.0), Size::Fixed(8.0))
                        .radius(RADIUS_XS)
                        .fill(accent())
                        .absolute(0.0, 6.0),
                )
                .child(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(row_h))
                        .padding(edges(SPACE_XL, 0.0, 0.0, 0.0))
                        .gap(SPACE_XS)
                        .child(fixed_label_medium(&title, FS_BODY, fg_text(), LINE_H_BODY))
                        .child(text),
                ),
        );
    }
    let body = body.size(Size::Grow(1.0), Size::Fixed(body_h));
    let panel_h =
        (body_h + 2.0 * PANEL_PAD + 2.0 + 24.0 + LINE_H_SMALL + 3.0 * DIALOG_GAP + BUTTON_H)
            .min((height - 48.0).max(240.0));
    let panel = dialog_surface("whatsnew.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(DIALOG_GAP)
        .child(title_line(&label, inner_w))
        .child(fixed_label(&subtitle, FS_SMALL, muted(), LINE_H_SMALL))
        .child(body)
        .child(footer_row(
            inner_w,
            vec![
                dialog_button(
                    state,
                    "whatsnew.guide",
                    &tr("setup.title"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| {
                        s.close_whats_new();
                        s.open_setup_guide();
                    },
                ),
                spacer(),
                dialog_button(
                    state,
                    "whatsnew.close",
                    &tr("overlay.action.close"),
                    ButtonTone::Primary,
                    false,
                    |s: &mut State| s.close_whats_new(),
                ),
            ],
        ));
    modal_frame(
        "whatsnew.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.close_whats_new(),
    )
}

// ---- update available --------------------------------------------------------------

/// The update panel: 320px wide above its pill, start-aligned, with a 36px header (phase icon,
/// app/version, action) and a Later footer that dismisses the version.
pub(super) fn update_popover_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = 320.0_f32.min((width - 16.0).max(240.0));
    let pill = state.update_pill();
    let stage = state.update_stage().clone();
    let version = pill
        .as_ref()
        .map(|pill| pill.version.clone())
        .unwrap_or_default();
    let failed = matches!(stage, UpdateStage::Blocked(_) | UpdateStage::Failed(_));
    let tone_ink = if failed { red() } else { fg_text() };
    let phase_icon = match &stage {
        UpdateStage::Downloading => crate::view::widgets::loading_spinner(ICON_MD, tone_ink),
        UpdateStage::Ready | UpdateStage::Installing => {
            El::icon(icons::svg(AppIcon::CircleCheck), ICON_MD, tone_ink)
        }
        UpdateStage::Blocked(_) | UpdateStage::Failed(_) => {
            El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, tone_ink)
        }
        UpdateStage::None => El::icon(icons::svg(AppIcon::ArrowDown), ICON_MD, tone_ink),
    };
    let action = state.update_main_action().map(|step| {
        let (label, key) = match step {
            UpdateAction::Download => (tr("agents.update"), "download"),
            UpdateAction::Retry => (tr("agents.update"), "download"),
            UpdateAction::Install => (tr("settings.restart"), "install"),
            UpdateAction::Cancel => (tr("platform.update.cancel"), "cancel"),
        };
        dialog_button(
            state,
            &format!("update.popover.action.{key}"),
            &label,
            if failed {
                ButtonTone::Danger
            } else {
                ButtonTone::Outline
            },
            false,
            move |s: &mut State| match step {
                UpdateAction::Download | UpdateAction::Retry => s.download_update(),
                UpdateAction::Install => s.install_update(),
                UpdateAction::Cancel => s.cancel_update_download(),
            },
        )
    });
    let header = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(CONTROL_LARGE))
        .padding(edges(SPACE_LG, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(phase_icon)
        .child(
            crate::view::widgets::press::Pressable::new(
                "update.popover.card",
                tr("overlay.update.title"),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                    .padding(edges(0.0, 0.0, 0.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &fit_text(&tr("overlay.update.title"), FS_SMALL, 150.0, true),
                        FS_SMALL,
                        fg_text(),
                        LINE_H_SMALL,
                    )),
                |s: &mut State| s.open_update_dialog(),
            ),
        )
        .child(fixed_label(
            &format!("v{}", version.trim_start_matches('v')),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .children(action);
    let footer = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(CONTROL_LARGE))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .child(notes_link("update.popover.notes"))
        .child(spacer())
        .child(
            crate::view::widgets::press::Pressable::new(
                "update.popover.later",
                tr("fixup.platform.update.later"),
            )
            .build(
                row()
                    .size(Size::Fixed(56.0), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .center()
                    .child(fixed_label(
                        &tr("fixup.platform.update.later"),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
                    )),
                |s: &mut State| s.close_update_dialog(),
            ),
        );
    let panel_h = 2.0 * CONTROL_LARGE + 1.0;
    let widths = state.layout_widths();
    let left = (widths.rail + 8.0)
        .clamp(8.0, (width - panel_w - 8.0).max(8.0))
        .round();
    let top = (height - panel_h - 44.0).max(8.0).round();
    let panel = popover_surface("sidebar.update.popover")
        .role("dialog")
        .label(tr("overlay.update.title"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(
            row()
                .size(Size::Fixed(panel_w - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child(footer)
        .absolute(left, top);
    let scrim_el = row()
        .key("update.popover.scrim")
        .role("presentation")
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_update_popover());
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .child(scrim_el)
        .child(panel)
}

pub(super) fn update_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 500.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let status = state.update_status().clone();
    let (label, heading, body, url, outcome_color) = status_texts(&status);
    let (body_el, body_h) = wrapped_lines(&body, FS_BODY, muted(), inner_w, LINE_H_BODY);
    let url_h = if url.is_some() { LINK_H + 8.0 } else { 0.0 };
    // Platform extras: how the release is vouched for, the download stage and the release notes.
    let available = matches!(status, UpdateStatus::Available { .. });
    let assurance_line = assurance_line(state, available);
    let stage_line = stage_line(state);
    let notes_text = state
        .update_notes()
        .filter(|notes| available && !notes.trim().is_empty())
        .map(str::to_owned);
    let notes_lines: Vec<String> = notes_text
        .as_deref()
        .map(|notes| {
            crate::view::text::wrap_help(notes, FS_SMALL, inner_w)
                .into_iter()
                .take(6)
                .collect()
        })
        .unwrap_or_default();
    let mut extras_h = 0.0;
    if assurance_line.is_some() {
        extras_h += LINE_H_SMALL + SPACE_MD;
    }
    if stage_line.is_some() {
        extras_h += LINE_H_SMALL + SPACE_MD;
    }
    if !notes_lines.is_empty() {
        extras_h += LINE_H_SMALL + SPACE_MD + notes_lines.len() as f32 * 16.0 + 8.0;
    }
    let panel_h = (2.0 * PANEL_PAD
        + 24.0
        + 8.0
        + LINE_H_BODY
        + SPACE_MD
        + body_h
        + url_h
        + extras_h
        + 16.0
        + BUTTON_H
        + SPACE_MD)
        .min((height - 48.0).max(220.0));
    let mut content = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(SPACE_MD)
        .child(title_line(&label, inner_w))
        .child(fixed_label_medium(
            &heading,
            FS_BODY,
            outcome_color,
            LINE_H_BODY,
        ))
        .child(body_el);
    if url.is_some_and(|url| !url.is_empty()) {
        content = content.child(notes_link("update.notes"));
    }
    if let Some((text, color)) = assurance_line {
        content = content.child(fixed_label(
            &fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            LINE_H_SMALL,
        ));
    }
    if let Some((text, color)) = stage_line {
        content = content.child(fixed_label_medium(
            &fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            LINE_H_SMALL,
        ));
    }
    if !notes_lines.is_empty() {
        let mut notes_col = col()
            .size(
                Size::Fixed(inner_w),
                Size::Fixed(notes_lines.len() as f32 * 16.0),
            )
            .gap(0.0);
        for line in &notes_lines {
            notes_col = notes_col.child(
                El::text(line.clone(), FS_SMALL, muted())
                    .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        content = content
            .child(fixed_label_medium(
                &tr("platform.update.notes"),
                FS_SMALL,
                fg_text(),
                LINE_H_SMALL,
            ))
            .child(notes_col);
    }
    content = content.child(spacer());
    let buttons = update_buttons(state, available, &body);
    content = content.child(footer_row(inner_w, buttons));
    let panel = dialog_surface("update.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content);
    modal_frame(
        "update.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.close_update_dialog(),
    )
}

/// Dialog title, heading, explanation, address and heading colour of a check result.
fn status_texts(status: &UpdateStatus) -> (String, String, String, Option<String>, Color) {
    match &status {
        UpdateStatus::Available {
            current,
            latest,
            url,
        } => (
            tr("overlay.update.title"),
            tr_args(
                "overlay.update.available_heading",
                &[("latest", Arg::Str(latest))],
            ),
            tr_args(
                "overlay.update.body",
                &[("current", Arg::Str(current)), ("latest", Arg::Str(latest))],
            ),
            Some(url.clone()),
            fg_text(),
        ),
        UpdateStatus::UpToDate { latest, .. } => (
            tr("overlay.update.title"),
            tr("overlay.update.up_to_date"),
            tr_args(
                "overlay.update.up_to_date_body",
                &[("latest", Arg::Str(latest))],
            ),
            None,
            green(),
        ),
        UpdateStatus::Checking => (
            tr("overlay.update.title"),
            tr("overlay.update.checking"),
            tr("overlay.update.checking_body"),
            None,
            fg_text(),
        ),
        UpdateStatus::Failed(message) => (
            tr("overlay.update.title"),
            tr("overlay.update.failed_heading"),
            message.clone(),
            None,
            red(),
        ),
        UpdateStatus::NoChannel => (
            tr("overlay.update.title"),
            tr("overlay.update.no_channel"),
            tr("overlay.update.no_channel_body"),
            None,
            yellow(),
        ),
        UpdateStatus::Idle => (
            tr("overlay.update.title"),
            tr("overlay.update.idle"),
            tr("overlay.update.idle_body"),
            None,
            fg_text(),
        ),
    }
}

/// How the release is vouched for.
fn assurance_line(state: &State, available: bool) -> Option<(String, Color)> {
    state
        .update_assurance()
        .filter(|_| available)
        .map(|assurance| {
            use crate::state::Assurance;
            match assurance {
                Assurance::Signed => (tr("platform.update.assurance_signed"), green()),
                Assurance::Checksum => (tr("platform.update.assurance_checksum"), yellow()),
                Assurance::None => (tr("platform.update.assurance_none"), yellow()),
            }
        })
}

/// Where the download or installation stands.
fn stage_line(state: &State) -> Option<(String, Color)> {
    let stage = state.update_stage().clone();
    match &stage {
        UpdateStage::None => state
            .update_blocker()
            .map(|reason| (reason.to_owned(), yellow())),
        UpdateStage::Downloading => Some((
            tr_args(
                "platform.update.stage_downloading",
                &[(
                    "percent",
                    Arg::Str(&state.update_percent().unwrap_or(0).to_string()),
                )],
            ),
            fg_text(),
        )),
        UpdateStage::Ready => Some((tr("platform.update.stage_ready"), green())),
        UpdateStage::Installing => Some((tr("platform.update.stage_installing"), fg_text())),
        UpdateStage::Blocked(message) => Some((message.clone(), yellow())),
        UpdateStage::Failed(message) => Some((message.clone(), red())),
    }
}

const LINK_H: f32 = CONTROL_COMPACT;

/// The link to the notes of the offered version.
fn notes_link(key: &str) -> El {
    let label = tr("overlay.update.release_notes");
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .frame(row())
        .size(
            Size::Fixed((text_width_px(&label, FS_SMALL, false) + 4.0).ceil()),
            Size::Fixed(LINK_H),
        )
        .align(Align::Center)
        .child(fixed_label(&label, FS_SMALL, t().info, LINE_H_SMALL))
        .on_press(|s: &mut State| s.update_open_release_notes())
        .role("link")
}

fn update_buttons(state: &State, available: bool, body: &str) -> Vec<El> {
    let action = state.update_main_action();
    let busy = matches!(
        state.update_stage(),
        UpdateStage::Downloading | UpdateStage::Ready | UpdateStage::Installing
    );
    let mut buttons = Vec::new();
    if !busy {
        buttons.push(dialog_button(
            state,
            "update.check",
            &tr("overlay.update.check_again"),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.check_for_updates(),
        ));
    }
    if let Some(pane) = crate::state::i18n::referenced_pane(body) {
        buttons.push(dialog_button(
            state,
            "update.open_pane",
            &crate::state::i18n::open_pane_label(pane),
            ButtonTone::Outline,
            false,
            move |s: &mut State| {
                s.close_update_dialog();
                s.show_settings_pane(pane);
            },
        ));
    }
    match action {
        Some(UpdateAction::Download | UpdateAction::Retry) => buttons.push(dialog_button(
            state,
            "update.download",
            &tr(if action == Some(UpdateAction::Retry) {
                "platform.update.retry"
            } else {
                "platform.update.download"
            }),
            ButtonTone::Primary,
            false,
            |s: &mut State| s.download_update(),
        )),
        Some(UpdateAction::Cancel) => buttons.push(dialog_button(
            state,
            "update.cancel",
            &tr("platform.update.cancel"),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.cancel_update_download(),
        )),
        Some(UpdateAction::Install) => buttons.push(dialog_button(
            state,
            "update.install",
            &tr("platform.update.install"),
            ButtonTone::Primary,
            false,
            |s: &mut State| s.install_update(),
        )),
        None => {}
    }
    if let Some(version) = state.update_rollback_version().filter(|_| !busy) {
        buttons.push(dialog_button(
            state,
            "update.rollback",
            &tr_args(
                "platform.update.rollback",
                &[("version", Arg::Str(&version))],
            ),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.rollback_update(),
        ));
    }
    buttons.push(spacer());
    buttons.push(dialog_button(
        state,
        "update.close",
        &tr("overlay.action.close"),
        if available && action.is_some() {
            ButtonTone::Outline
        } else {
            ButtonTone::Primary
        },
        false,
        |s: &mut State| s.close_update_dialog(),
    ));
    buttons
}
