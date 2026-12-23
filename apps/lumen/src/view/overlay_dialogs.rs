//! Product overlays beyond onboarding: shortcut cheat sheet, what's new, update details,
//! workspace trust, confirmations, session export, notification setup, large paste and the
//! feature gallery. Every dialog sits on the shared 140/255 scrim, traps focus through its own
//! layer and closes on Escape and a scrim press.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    ConfirmFocus, ConfirmKind, ConfirmState, ExportDialog, FeatureStep, FeatureWall, LargePaste,
    NotificationCard, OverlayDialogs, ShortcutsSheet, TrustKind, TrustState, UpdateStage,
    UpdateStatus,
};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::scroll_body;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr as sheet_text;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_code_line, wrap_to_width};
use crate::view::theme::{
    ALPHA_DIM, ALPHA_SOFT, ALPHA_TRACK, FS_HERO, RADIUS_CARD, RADIUS_CHIP, RADIUS_NONE, RADIUS_XL,
    RADIUS_XXS,
};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_SMALL, FS_TINY, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, RADIUS_MD,
    RADIUS_SM, accent, accent_ink, dim, divider, edges, fg_body, fg_text, green, muted, over, red,
    wash, yellow,
};
use crate::view::theme::{FS_3XS, FS_MD, FS_XL, ICON_LG, ICON_MD, ICON_SM, ICON_XS, RADIUS_XS};
use crate::view::widgets::checkbox;
use crate::view::widgets::enter::{
    feature_child_card, feature_click_ring, feature_marquee, feature_meta_pulse, feature_msg_pop,
};
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    icon_button, popover_surface, scroll_thumb, spacer, thumb_len,
};

mod details;
mod platform;
pub(in crate::view) use platform::{crash_overlay, update_pill_row};

const PANEL_PAD: f32 = 20.0;
const DIALOG_GAP: f32 = 12.0;
const BUTTON_H: f32 = 32.0;

fn snap4(value: f32) -> f32 {
    (value / 4.0).ceil() * 4.0
}

/// Centred panel over the dim scrim. Pressing the scrim runs `on_scrim`.
#[allow(
    clippy::too_many_arguments,
    reason = "key, label, panel and its size, window size and the scrim handler"
)]
fn modal_frame(
    scrim_key: &str,
    label: &str,
    panel: El,
    panel_w: f32,
    panel_h: f32,
    width: f32,
    height: f32,
    on_scrim: impl Fn(&mut State) + 'static,
) -> El {
    crate::view::widgets::DialogScaffold::new(
        scrim_key, label, panel, panel_w, panel_h, width, height,
    )
    .on_scrim(on_scrim)
    .build()
}

use crate::view::widgets::controls::{
    ButtonVariant as ButtonTone, dialog_button, dialog_button_sized,
};

fn title_line(title: &str, width: f32) -> El {
    let title = fit_text(title, 18.0, width, true);
    El::text(title.clone(), FS_XL, fg_text())
        .semibold()
        .size(Size::Fixed(width), Size::Fixed(24.0))
}

fn wrapped_lines(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = wrap_to_width(text, size, width, false);
    let height = (lines.len() as f32 * line_h).max(line_h);
    let mut col_el = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in lines {
        let line_w = text_width_px(&line, size, false) + 1.0;
        col_el = col_el.child(
            El::text(line, size, color).size(Size::Fixed(line_w.min(width)), Size::Fixed(line_h)),
        );
    }
    (col_el, height)
}

/// Hard-wraps monospace `text` at the column count that fits `width` at `size`.
fn wrap_mono(text: &str, size: f32, width: f32) -> Vec<String> {
    let cell = mono_width("0", size).max(1.0);
    let columns = ((width / cell).floor() as usize).max(8);
    let mut lines = Vec::new();
    for line in text.lines() {
        lines.extend(wrap_code_line(line, columns));
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn footer_row(width: f32, children: Vec<El>) -> El {
    let mut row_el = row()
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .align(Align::Center);
    for child in children {
        row_el = row_el.child(child);
    }
    row_el
}

/// The active product dialog, if any. Only one is open at a time.
pub(in crate::view) fn overlay_dialogs_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if state.agent_status_consent_pending() {
        return Some(agent_hooks_consent_overlay(state, width, height));
    }
    if let Some(prompt) = state.agent_command_prompt() {
        return Some(agent_command_overlay(state, prompt, width, height));
    }
    let dialogs: &OverlayDialogs = state.overlay_dialogs_state();
    if state.consent_dialog_open() {
        return Some(platform::consent_overlay(state, width, height));
    }
    if state.telemetry_viewer_open() {
        return Some(platform::telemetry_viewer_overlay(state, width, height));
    }
    if dialogs.shortcuts.open {
        return Some(shortcuts_overlay(state, &dialogs.shortcuts, width, height));
    }
    if dialogs.whats_new {
        return Some(whats_new_overlay(state, width, height));
    }
    if dialogs.update.open {
        if dialogs.update.popover {
            return Some(update_popover_overlay(state, width, height));
        }
        return Some(update_overlay(state, width, height));
    }
    if dialogs.trust.open {
        return Some(trust_overlay(state, &dialogs.trust, width, height));
    }
    if let Some(confirm) = &dialogs.confirm {
        if matches!(confirm.kind, ConfirmKind::RenameWorkspace { .. }) {
            return Some(details::workspace_details_overlay(
                state, confirm, width, height,
            ));
        }
        return Some(confirm_overlay(state, confirm, width, height));
    }
    if dialogs.export.open {
        return Some(export_overlay(state, &dialogs.export, width, height));
    }
    if dialogs.notifications.open {
        return Some(notifications_overlay(
            state,
            &dialogs.notifications,
            width,
            height,
        ));
    }
    if dialogs.large_paste.open {
        return Some(large_paste_overlay(
            state,
            &dialogs.large_paste,
            width,
            height,
        ));
    }
    if dialogs.feature_wall.open {
        return Some(feature_wall_overlay(
            state,
            &dialogs.feature_wall,
            width,
            height,
        ));
    }
    None
}

// ---- keyboard shortcut sheet -------------------------------------------------------

fn shortcuts_overlay(state: &State, sheet: &ShortcutsSheet, width: f32, height: f32) -> El {
    let panel_w = if width >= 900.0 {
        424.0
    } else {
        (width - 24.0).clamp(320.0, 424.0)
    };
    let panel_h = height.max(320.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.sheet.title");
    let groups = state.shortcuts_sheet_groups();
    let categories = state.shortcuts_sheet_categories();

    let header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(26.0))
        .align(Align::Center)
        .gap(8.0)
        .child(title_line(&label, inner_w - 40.0))
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "sheet.close",
                &tr("overlay.sheet.close"),
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_shortcuts_sheet()),
        );

    // Search field: 36px bordered box showing the filter query.
    let search_text = if sheet.query.is_empty() {
        tr("overlay.sheet.search_placeholder")
    } else {
        sheet.query.clone()
    };
    let search_h = 36.0;
    let search = row()
        .key("sheet.search")
        .role("searchbox")
        .label(tr("overlay.sheet.search"))
        .focusable(true)
        .size(Size::Fixed(inner_w), Size::Fixed(search_h))
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(t().input, t().background), 1.0)
        .padding(edges(12.0, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&search_text, FS_BODY, inner_w - 24.0, false),
                FS_BODY,
                if sheet.query.is_empty() {
                    dim()
                } else {
                    fg_text()
                },
            )
            .size(Size::Fixed(inner_w - 24.0), Size::Fixed(18.0)),
        )
        .on_press(|_s: &mut State| {});

    // Chips are as wide as their labels and wrap onto further lines.
    let mut chip_lines: Vec<Vec<El>> = vec![Vec::new()];
    let mut used = 0.0_f32;
    for (index, title) in categories.iter().enumerate() {
        let active = sheet.category == index;
        let key = format!("sheet.cat.{index}");
        let title = sheet_text(title);
        let text_w = text_width_px(&title, FS_SMALL, true) + 1.0;
        let chip_w = snap4(text_w + 16.0).min(inner_w);
        if used > 0.0 && used + 4.0 + chip_w > inner_w {
            chip_lines.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 4.0 + chip_w } else { chip_w };
        let hovered = state.input().hovered == Some(key.as_str());
        let chip = crate::view::widgets::press::Pressable::new(key, title.clone())
            .rest(if active {
                accent()
            } else if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(chip_w), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(
                            title.clone(),
                            FS_SMALL,
                            if active { accent_ink() } else { fg_body() },
                        )
                        .medium()
                        .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| s.set_shortcuts_sheet_category(index),
            );
        if let Some(line) = chip_lines.last_mut() {
            line.push(chip);
        }
    }
    let lines = chip_lines.len() as f32;
    let chips_h = lines * 24.0 + (lines - 1.0) * 4.0 + 4.0;
    let chips = col()
        .size(Size::Fixed(inner_w), Size::Fixed(chips_h))
        .gap(4.0)
        .justify(Justify::Center)
        .children(chip_lines.into_iter().map(|line| {
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0))
                .gap(4.0)
                .children(line)
        }));

    let footer_h = 32.0;
    // Title row, search, chips, list, footer: four 12px gaps and the panel chrome.
    let list_h =
        (panel_h - 2.0 * PANEL_PAD - 2.0 - 26.0 - search_h - chips_h - footer_h - 4.0 * DIALOG_GAP)
            .max(80.0);
    let row_h = 26.0;
    let heading_h = 24.0;
    let visible_rows = ((list_h - 8.0) / row_h).floor().max(1.0) as usize;

    let mut entries: Vec<(bool, String, String)> = Vec::new();
    for group in &groups {
        entries.push((true, sheet_text(group.title), String::new()));
        for row in &group.rows {
            let chords = if row.chords.is_empty() {
                tr("overlay.sheet.unassigned")
            } else {
                row.chords.join("  ")
            };
            entries.push((false, sheet_text(row.title), chords));
        }
    }
    let total_entries = entries.len();
    let start = sheet.scroll.min(total_entries.saturating_sub(1));
    let mut list = col()
        .key("sheet.list")
        .role("list")
        .label(label.clone())
        .size(Size::Fixed(inner_w), Size::Fixed(list_h))
        .clip()
        .gap(0.0);
    if entries.is_empty() {
        let empty = tr("overlay.sheet.empty");
        list = list.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(48.0))
                .center()
                .child(fixed_label(&empty, FS_SMALL, muted(), LINE_H_SMALL)),
        );
    } else {
        let mut y = 0.0_f32;
        for (offset, (heading, title, chords)) in
            entries.iter().skip(start).take(visible_rows).enumerate()
        {
            let h = if *heading { heading_h } else { row_h };
            if y + h > list_h {
                break;
            }
            let idx = start + offset;
            if *heading {
                let upper = title.to_uppercase();
                let shown = fit_text(&upper, FS_TINY, inner_w - 8.0, true);
                list = list.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(heading_h))
                        .padding(edges(4.0, 0.0, 0.0, 0.0))
                        .align(Align::Center)
                        .child(fixed_label_semibold(&shown, FS_TINY, muted(), LINE_H_SMALL)),
                );
            } else {
                let chord_w = (inner_w * 0.38).max(88.0);
                let title_budget = (inner_w - chord_w - 32.0).max(60.0);
                let shown_title = fit_text(title, FS_SMALL, title_budget, false);
                let shown_chords = fit_text(chords, FS_TINY, chord_w, false);
                let chords_color = if *chords == tr("overlay.sheet.unassigned") {
                    dim()
                } else {
                    muted()
                };
                let hovered = state.input().hovered == Some("sheet.row");
                list = list.child(
                    row()
                        .key(format!("sheet.row.{idx}"))
                        .role("listitem")
                        .label(format!("{title}: {chords}"))
                        .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                        .gap(8.0)
                        .padding(edges(4.0, 0.0, 8.0, 0.0))
                        .radius(RADIUS_SM)
                        .align(Align::Center)
                        .fill(if hovered {
                            fg_u8(ALPHA_HOVER)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(
                            El::text(shown_title.clone(), FS_SMALL, fg_body())
                                .size(Size::Fixed(title_budget + 1.0), Size::Fixed(16.0)),
                        )
                        .child(spacer())
                        .child(
                            El::text(shown_chords, FS_TINY, chords_color)
                                .size(Size::Fixed(chord_w + 1.0), Size::Fixed(16.0)),
                        ),
                );
            }
            y += h;
        }
        if total_entries > visible_rows {
            let track_h = list_h - 8.0;
            let thumb_h = thumb_len(track_h, visible_rows as f32, total_entries as f32);
            let travel = (track_h - thumb_h).max(0.0);
            let at = if total_entries > 1 {
                start as f32 / (total_entries - 1) as f32
            } else {
                0.0
            };
            list = list.child(scroll_thumb(
                ScrollThumb::Sleek,
                inner_w - 12.0,
                4.0,
                track_h,
                thumb_h,
                travel * at,
            ));
        }
    }

    let hint = tr("overlay.sheet.hint");
    let footer = row()
        .size(Size::Fixed(inner_w), Size::Fixed(footer_h))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label(&hint, FS_TINY, dim(), LINE_H_SMALL))
        .child(spacer())
        .child(dialog_button(
            state,
            "sheet.close.footer",
            &tr("overlay.action.close"),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.close_shortcuts_sheet(),
        ));

    let panel = dialog_surface("sheet.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(DIALOG_GAP)
        .radius(RADIUS_NONE)
        .child(header)
        .child(search)
        .child(chips)
        .child(list)
        .child(footer);
    crate::view::widgets::DialogScaffold::new(
        "sheet.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
    )
    .right_sheet()
    .on_scrim(|s: &mut State| s.close_shortcuts_sheet())
    .build()
}

// ---- what's new --------------------------------------------------------------------

/// Release highlights shown in the what's new dialog: (title id, body id).
const WHATS_NEW: [(&str, &str); 4] = [
    (
        "overlay.whatsnew.item1.title",
        "overlay.whatsnew.item1.body",
    ),
    (
        "overlay.whatsnew.item2.title",
        "overlay.whatsnew.item2.body",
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

fn whats_new_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 520.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.whatsnew.title");
    let version = env!("CARGO_PKG_VERSION");
    let subtitle = tr_args(
        "overlay.whatsnew.subtitle",
        &[("version", Arg::Str(version))],
    );
    let mut body = col().size(Size::Grow(1.0), Size::Auto).gap(12.0);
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
        let row_h = 20.0 + 2.0 + text_h;
        if made > 0 {
            body_h += 12.0;
        }
        body_h += row_h;
        body = body.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(row_h))
                .gap(8.0)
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
                        .padding(edges(16.0, 0.0, 0.0, 0.0))
                        .gap(2.0)
                        .child(fixed_label_medium(&title, FS_BODY, fg_text(), 20.0))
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
                    "whatsnew.tour",
                    &tr("overlay.whatsnew.tour"),
                    ButtonTone::Ghost,
                    false,
                    |s: &mut State| {
                        s.close_whats_new();
                        s.open_tour();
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

/// `SidebarUpdatePill` PopoverContent: `w-80` (320px) panel, `side=top align=start`,
/// 36px header (phase icon, app/version, action) and a Later footer that dismisses the version.
fn update_popover_overlay(state: &State, width: f32, height: f32) -> El {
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
        UpdateStage::Downloading => crate::view::widgets::loading_spinner(14.0, tone_ink),
        UpdateStage::Ready | UpdateStage::Installing => {
            El::icon(icons::svg(AppIcon::CircleCheck), ICON_MD, tone_ink)
        }
        UpdateStage::Blocked(_) | UpdateStage::Failed(_) => {
            El::icon(icons::svg(AppIcon::CircleAlert), ICON_MD, tone_ink)
        }
        UpdateStage::None => El::icon(icons::svg(AppIcon::ArrowDown), ICON_MD, tone_ink),
    };
    let (action_label, action_key) = match &stage {
        UpdateStage::None | UpdateStage::Blocked(_) | UpdateStage::Failed(_) => {
            (tr("agents.update"), "download")
        }
        UpdateStage::Ready => (tr("settings.restart"), "install"),
        UpdateStage::Downloading | UpdateStage::Installing => (tr("agents.update"), "busy"),
    };
    let action_enabled = !matches!(stage, UpdateStage::Downloading | UpdateStage::Installing);
    let mut action = dialog_button(
        state,
        &format!("update.popover.action.{action_key}"),
        &action_label,
        if failed {
            ButtonTone::Danger
        } else {
            ButtonTone::Outline
        },
        false,
        move |s: &mut State| {
            if !action_enabled {
                return;
            }
            match &s.update_stage().clone() {
                UpdateStage::Ready => s.install_update(),
                _ => s.download_update(),
            }
        },
    );
    if !action_enabled {
        action = action.access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    let header = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(36.0))
        .padding(edges(12.0, 0.0, 8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(phase_icon)
        .child(
            crate::view::widgets::press::Pressable::new(
                "update.popover.card",
                tr("overlay.update.title"),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .padding(edges(0.0, 0.0, 0.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &fit_text(&tr("overlay.update.title"), FS_SMALL, 150.0, true),
                        FS_SMALL,
                        fg_text(),
                        17.0,
                    )),
                |s: &mut State| s.open_update_dialog(),
            ),
        )
        .child(fixed_label(
            &format!("v{}", version.trim_start_matches('v')),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(action);
    let footer = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(34.0))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .justify(Justify::End)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(
                "update.popover.later",
                tr("fixup.platform.update.later"),
            )
            .build(
                row()
                    .size(Size::Fixed(56.0), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .center()
                    .child(fixed_label(
                        &tr("fixup.platform.update.later"),
                        FS_SMALL,
                        muted(),
                        16.0,
                    )),
                |s: &mut State| s.close_update_dialog(),
            ),
        );
    let panel_h = 38.0 + 34.0;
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

fn update_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 500.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let status = state.update_status().clone();
    let (label, heading, body, url, outcome_color) = match &status {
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
    };
    let (body_el, body_h) = wrapped_lines(&body, FS_BODY, muted(), inner_w, LINE_H_BODY);
    let url_h = if url.is_some() { 32.0 + 8.0 } else { 0.0 };
    // Platform extras: how the release is vouched for, the download stage and the release notes.
    let stage = state.update_stage().clone();
    let available = matches!(status, UpdateStatus::Available { .. });
    let assurance_line = state
        .update_assurance()
        .filter(|_| available)
        .map(|assurance| {
            use crate::state::Assurance;
            match assurance {
                Assurance::Signed => (tr("platform.update.assurance_signed"), green()),
                Assurance::Checksum => (tr("platform.update.assurance_checksum"), yellow()),
                Assurance::None => (tr("platform.update.assurance_none"), yellow()),
            }
        });
    let stage_line: Option<(String, Color)> = match &stage {
        UpdateStage::None => None,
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
    };
    let notes_text = state
        .update_notes()
        .filter(|notes| available && !notes.trim().is_empty())
        .map(str::to_owned);
    let notes_lines: Vec<String> = notes_text
        .as_deref()
        .map(|notes| {
            wrap_to_width(notes, FS_SMALL, inner_w, false)
                .into_iter()
                .take(6)
                .collect()
        })
        .unwrap_or_default();
    let mut extras_h = 0.0;
    if assurance_line.is_some() {
        extras_h += 18.0 + 8.0;
    }
    if stage_line.is_some() {
        extras_h += 18.0 + 8.0;
    }
    if !notes_lines.is_empty() {
        extras_h += 18.0 + 8.0 + notes_lines.len() as f32 * 16.0 + 8.0;
    }
    let panel_h = (2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + 8.0
        + 22.0
        + 6.0
        + body_h
        + url_h
        + extras_h
        + 16.0
        + BUTTON_H
        + 12.0)
        .min((height - 48.0).max(220.0));
    let mut content = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(8.0)
        .child(title_line(&label, inner_w))
        .child(fixed_label_medium(&heading, FS_BODY, outcome_color, 22.0))
        .child(body_el);
    if let Some(url) = url.clone() {
        let shown = fit_text(&url, FS_TINY, inner_w - 24.0, false);
        content = content.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .radius(RADIUS_MD)
                .fill(t().background)
                .border(over(t().input, t().background), 1.0)
                .padding(edges(12.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(&shown, FS_TINY, muted(), LINE_H_SMALL)),
        );
    }
    if let Some((text, color)) = assurance_line {
        content = content.child(fixed_label(
            &fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            18.0,
        ));
    }
    if let Some((text, color)) = stage_line {
        content = content.child(fixed_label_medium(
            &fit_text(&text, FS_SMALL, inner_w, false),
            FS_SMALL,
            color,
            18.0,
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
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
            );
        }
        content = content
            .child(fixed_label_medium(
                &tr("platform.update.notes"),
                FS_SMALL,
                fg_text(),
                18.0,
            ))
            .child(notes_col);
    }
    content = content.child(spacer());
    let notes_label = tr("overlay.update.release_notes");
    let busy = matches!(
        stage,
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
    if available {
        buttons.push(dialog_button(
            state,
            "update.notes",
            &notes_label,
            ButtonTone::Outline,
            false,
            |s: &mut State| s.update_open_release_notes(),
        ));
    }
    if let Some(pane) = crate::state::i18n::referenced_pane(&body) {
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
    let can_download = available
        && state
            .update_assurance()
            .is_some_and(|a| a != crate::state::Assurance::None);
    match &stage {
        UpdateStage::None | UpdateStage::Failed(_) if can_download => buttons.push(dialog_button(
            state,
            "update.download",
            &tr(if matches!(stage, UpdateStage::Failed(_)) {
                "platform.update.retry"
            } else {
                "platform.update.download"
            }),
            ButtonTone::Primary,
            false,
            |s: &mut State| s.download_update(),
        )),
        UpdateStage::Downloading => buttons.push(dialog_button(
            state,
            "update.cancel",
            &tr("platform.update.cancel"),
            ButtonTone::Outline,
            false,
            |s: &mut State| s.cancel_update_download(),
        )),
        UpdateStage::Ready => buttons.push(dialog_button(
            state,
            "update.install",
            &tr("platform.update.install"),
            ButtonTone::Primary,
            false,
            |s: &mut State| s.install_update(),
        )),
        _ => {}
    }
    if let Some(version) = state.update_rollback_version().filter(|_| !busy) {
        buttons.push(dialog_button(
            state,
            "update.rollback",
            &tr_args(
                "platform.update.rollback",
                &[("version", Arg::Str(&version))],
            ),
            ButtonTone::Ghost,
            false,
            |s: &mut State| s.rollback_update(),
        ));
    }
    buttons.push(spacer());
    buttons.push(dialog_button(
        state,
        "update.close",
        &tr("overlay.action.close"),
        ButtonTone::Primary,
        false,
        |s: &mut State| s.close_update_dialog(),
    ));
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

// ---- workspace trust ---------------------------------------------------------------

fn trust_overlay(state: &State, trust_state: &TrustState, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(360.0, 560.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.trust.title");
    let (intro_el, intro_h) = wrapped_lines(
        &tr("overlay.trust.body"),
        FS_BODY,
        muted(),
        inner_w,
        LINE_H_BODY,
    );
    let workspace = fit_text(&trust_state.workspace, FS_TINY, inner_w - 16.0, false);
    let mut items_col = col().size(Size::Grow(1.0), Size::Grow(1.0)).gap(8.0);
    let mut item_heights = 0.0_f32;
    for item in trust_state.items.iter().take(2) {
        let kind = match item.kind {
            TrustKind::Hooks => tr("overlay.trust.hooks"),
            TrustKind::Mcp => tr("overlay.trust.mcp"),
        };
        let path = fit_text(&item.path, FS_TINY, inner_w - 16.0, false);
        let preview_lines = wrap_to_width(&item.preview, FS_TINY, inner_w - 24.0, true);
        let preview_h = (preview_lines.len() as f32 * 16.0).min(64.0);
        let mut preview_col = col()
            .size(Size::Fixed(inner_w - 32.0), Size::Fixed(preview_h))
            .gap(0.0);
        for line in preview_lines.iter().take(4) {
            preview_col = preview_col.child(
                El::mono(line.clone(), FS_TINY, muted())
                    .size(Size::Fixed(inner_w - 32.0), Size::Fixed(16.0)),
            );
        }
        let box_h = preview_h + 8.0;
        let block_h = 22.0 + 18.0 + 8.0 + box_h + 8.0;
        item_heights += block_h + 8.0;
        items_col = items_col.child(
            col()
                .size(Size::Fixed(inner_w), Size::Fixed(block_h))
                .gap(2.0)
                .child(fixed_label_medium(&kind, FS_BODY, fg_text(), 22.0))
                .child(fixed_label(&path, FS_TINY, muted(), 16.0))
                .child(
                    col()
                        .size(Size::Fixed(inner_w), Size::Fixed(box_h))
                        .fill(t().background)
                        .border(over(t().input, t().background), 1.0)
                        .radius(RADIUS_SM)
                        .padding(edges(8.0, 4.0, 8.0, 4.0))
                        .gap(0.0)
                        .child(preview_col),
                ),
        );
    }
    if trust_state.items.len() > 2 {
        let more = tr_args(
            "a11y_i18n.plural.overlay.trust.more_files",
            &[("count", Arg::Usize(trust_state.items.len() - 2))],
        );
        item_heights += 18.0;
        items_col = items_col.child(fixed_label(&more, FS_TINY, dim(), LINE_H_SMALL));
    }
    let panel_h = (2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + 8.0
        + intro_h
        + 8.0
        + 24.0
        + 8.0
        + item_heights
        + 12.0
        + BUTTON_H
        + 12.0)
        .min((height - 48.0).max(280.0));
    let cancel_focus = trust_state.focus == 0;
    let trust_focus = trust_state.focus == 1;
    let panel = dialog_surface("trust.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(8.0)
        .child(title_line(&label, inner_w))
        .child(intro_el)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .fill(t().background)
                .border(over(t().input, t().background), 1.0)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(&workspace, FS_TINY, muted(), LINE_H_SMALL)),
        )
        .child(items_col)
        .child(spacer())
        .child(footer_row(
            inner_w,
            vec![
                fixed_label(&tr("overlay.trust.hint"), FS_TINY, dim(), LINE_H_SMALL),
                spacer(),
                dialog_button(
                    state,
                    "trust.cancel",
                    &tr("overlay.trust.cancel"),
                    ButtonTone::Outline,
                    cancel_focus,
                    |s: &mut State| s.trust_cancel(),
                ),
                dialog_button(
                    state,
                    "trust.accept",
                    &tr("overlay.trust.trust"),
                    ButtonTone::Primary,
                    trust_focus,
                    |s: &mut State| s.trust_accept(),
                ),
            ],
        ));
    modal_frame(
        "trust.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.trust_cancel(),
    )
}

// ---- confirmation ------------------------------------------------------------------

fn confirm_checkbox(state: &State, confirm: &ConfirmState) -> El {
    let focused = confirm.focus == ConfirmFocus::DontAsk;
    let hovered = state.input().hovered == Some("confirm.dont_ask");
    let boxed = checkbox(confirm.dont_ask, false);
    crate::view::widgets::press::Pressable::new("confirm.dont_ask", tr("overlay.confirm.dont_ask"))
        .rest(if focused || hovered {
            fg_u8(if t().dark { 20 } else { 12 })
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .role("checkbox")
                .checked(confirm.dont_ask)
                .size(
                    Size::Fixed(snap4(
                        16.0 + 8.0
                            + text_width_px(&tr("overlay.confirm.dont_ask"), FS_BODY, false)
                            + 8.0,
                    )),
                    Size::Fixed(24.0),
                )
                .radius(RADIUS_SM)
                .gap(8.0)
                .align(Align::Center)
                .child(boxed)
                .child(fixed_label(
                    &tr("overlay.confirm.dont_ask"),
                    FS_BODY,
                    muted(),
                    18.0,
                )),
            |s: &mut State| {
                s.confirm_toggle_dont_ask();
                s.confirm_set_focus(ConfirmFocus::DontAsk);
            },
        )
}

fn confirm_warning_row(warning: &str, inner_w: f32) -> El {
    let (head, note) = warning
        .split_once(" · ")
        .map_or((warning, ""), |(head, note)| (head, note));
    let head_fit = fit_text(head, FS_BODY, inner_w - 56.0, false);
    let head_w = text_width_px(&head_fit, FS_BODY, true) + 1.0;
    let mut line = row()
        .size(Size::Fixed(inner_w), Size::Fixed(20.0))
        .gap(6.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Folder), ICON_LG, muted()))
        .child(
            El::text(head_fit, FS_BODY, yellow())
                .medium()
                .size(Size::Fixed(head_w), Size::Fixed(20.0)),
        );
    if !note.is_empty() {
        let room = (inner_w - 16.0 - 6.0 - head_w - 6.0 - 14.0 - 6.0).max(24.0);
        let shown = fit_text(&format!("· {note}"), FS_BODY, room, false);
        let note_w = text_width_px(&shown, FS_BODY, false) + 1.0;
        line = line.child(
            El::text(shown, FS_BODY, muted())
                .size(Size::Fixed(note_w.min(room)), Size::Fixed(20.0)),
        );
        line = line.child(spacer());
    } else {
        line = line.child(spacer());
    }
    line.child(El::icon(icons::svg(AppIcon::ChevronRight), ICON_MD, dim()))
}

fn confirm_overlay(state: &State, confirm: &ConfirmState, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 420.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let focus = confirm.focus;
    // Unified dialog typography: 15px semibold title over a 13px/19.5 description line.
    let title_h = 21.0;
    let desc_line_h = 19.5;
    let (body_el, body_h) = wrapped_lines(&confirm.body, FS_BODY, muted(), inner_w, desc_line_h);
    let title_fit = fit_text(&confirm.title, 15.0, inner_w, true);
    let header_h = title_h + 2.0 + body_h;
    let mut content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(12.0)
        .child(
            col()
                .size(Size::Fixed(inner_w), Size::Fixed(header_h))
                .gap(2.0)
                .child(
                    El::text(title_fit, FS_MD, fg_text())
                        .semibold()
                        .size(Size::Fixed(inner_w), Size::Fixed(title_h)),
                )
                .child(body_el),
        );
    let mut used_h = 2.0 + 2.0 * PANEL_PAD + header_h;
    if let Some(warning) = &confirm.warning {
        content = content.child(confirm_warning_row(warning, inner_w));
        used_h += 12.0 + 20.0;
    }
    if let Some(input) = &confirm.input {
        let focused = focus == ConfirmFocus::Input;
        let border = if focused {
            over(t().ring, t().background)
        } else {
            over(t().input, t().background)
        };
        let shown = fit_text(input.trim(), FS_BODY, inner_w - 24.0, false);
        let text = if shown.is_empty() {
            tr("overlay.confirm.rename_placeholder")
        } else {
            shown
        };
        let color = if input.is_empty() { dim() } else { fg_text() };
        content = content.child(
            row()
                .key("confirm.field")
                .role("textbox")
                .label(tr("overlay.confirm.rename_label"))
                .focusable(true)
                .size(Size::Fixed(inner_w), Size::Fixed(36.0))
                .radius(RADIUS_MD)
                .fill(t().background)
                .border(border, 1.0)
                .padding(edges(12.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .on_press(|s: &mut State| s.confirm_set_focus(ConfirmFocus::Input))
                .child(
                    El::text(text, FS_BODY, color)
                        .size(Size::Fixed(inner_w - 24.0), Size::Fixed(18.0)),
                ),
        );
        used_h += 12.0 + 36.0;
    }
    if let Some(error) = &confirm.error {
        let shown = fit_text(error, FS_BODY, inner_w, false);
        content = content.child(fixed_label(&shown, FS_BODY, red(), 18.0));
        used_h += 12.0 + 18.0;
    }
    let cancel_focus = focus == ConfirmFocus::Cancel;
    let confirm_focus = focus == ConfirmFocus::Confirm;
    let tone = if confirm.destructive {
        ButtonTone::Danger
    } else {
        ButtonTone::Primary
    };
    let mut footer_items = vec![];
    if confirm.show_dont_ask {
        footer_items.push(confirm_checkbox(state, confirm));
    }
    footer_items.push(spacer());
    footer_items.push(dialog_button_sized(
        state,
        "confirm.cancel",
        &tr("overlay.action.cancel"),
        ButtonTone::Outline,
        cancel_focus,
        FS_BODY,
        |s: &mut State| s.confirm_cancel(),
    ));
    if confirm.kind.has_save_all() {
        let quitting = confirm.kind == ConfirmKind::QuitUnsaved;
        footer_items.push(dialog_button_sized(
            state,
            "confirm.save_all",
            &tr(if quitting {
                "editor_files.quit.save_all"
            } else {
                "editor_files.switch.save_all"
            }),
            ButtonTone::Primary,
            focus == ConfirmFocus::Alt,
            FS_BODY,
            move |s: &mut State| {
                if quitting {
                    s.quit_saving_all();
                } else {
                    s.switch_saving_all();
                }
            },
        ));
    }
    footer_items.push(dialog_button_sized(
        state,
        "confirm.accept",
        &confirm.confirm_label,
        tone,
        confirm_focus,
        FS_BODY,
        |s: &mut State| s.confirm_accept(),
    ));
    let footer_el = footer_row(inner_w, footer_items);
    content = content.child(footer_el);
    used_h += 12.0 + BUTTON_H;
    let panel_h = used_h.min(height - 32.0);
    let panel = dialog_surface("confirm.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(0.0)
        .child(content)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h));
    modal_frame(
        "confirm.scrim",
        &confirm.title,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.confirm_cancel(),
    )
}

// ---- session export ----------------------------------------------------------------

fn export_overlay(state: &State, export: &ExportDialog, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 480.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.export.title");
    let title = fit_text(&export.title, FS_BODY, inner_w, true);
    let messages = tr_args(
        "a11y_i18n.plural.overlay.export.messages",
        &[("count", Arg::Usize(export.messages))],
    );
    let chars = tr_args(
        "a11y_i18n.plural.overlay.export.characters",
        &[("count", Arg::Usize(export.characters))],
    );
    let path_lines = wrap_mono(&export.path, FS_TINY, inner_w - 24.0);
    let path_h = (path_lines.len() as f32 * 16.0 + 16.0).min(80.0);
    let note = tr("overlay.export.note");
    let (note_el, note_h) = wrapped_lines(&note, FS_SMALL, muted(), inner_w, LINE_H_SMALL);
    let panel_h = (2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + 8.0
        + 20.0
        + 8.0
        + 20.0
        + 8.0
        + 20.0
        + 8.0
        + path_h
        + 8.0
        + note_h
        + 12.0
        + BUTTON_H
        + 12.0)
        .min((height - 48.0).max(220.0));
    let mut path_col = col()
        .size(Size::Fixed(inner_w), Size::Fixed(path_h))
        .fill(t().background)
        .border(over(t().input, t().background), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(8.0, 4.0, 8.0, 4.0))
        .gap(0.0);
    for line in path_lines.iter().take(4) {
        path_col = path_col.child(
            El::mono(line.clone(), FS_TINY, muted())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(16.0)),
        );
    }
    let panel = dialog_surface("export.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(8.0)
        .child(title_line(&label, inner_w))
        .child(fixed_label_medium(&title, FS_BODY, fg_text(), 20.0))
        .child(fixed_label(&messages, FS_SMALL, muted(), LINE_H_SMALL))
        .child(fixed_label(&chars, FS_SMALL, muted(), LINE_H_SMALL))
        .child(path_col)
        .child(note_el)
        .child(spacer())
        .child(footer_row(
            inner_w,
            vec![
                spacer(),
                dialog_button(
                    state,
                    "export.cancel",
                    &tr("overlay.action.cancel"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.export_cancel(),
                ),
                dialog_button(
                    state,
                    "export.share",
                    &tr("overlay.export.share"),
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| {
                        s.share_active_session();
                    },
                ),
                dialog_button(
                    state,
                    "export.accept",
                    &tr("overlay.export.confirm"),
                    ButtonTone::Primary,
                    false,
                    |s: &mut State| s.export_accept(),
                ),
            ],
        ));
    modal_frame(
        "export.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.export_cancel(),
    )
}

// ---- notification setup ------------------------------------------------------------

fn notifications_overlay(state: &State, card: &NotificationCard, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 500.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.notify.title");
    let status = state.notification_status();
    let enabled = status.enabled;
    let (head, detail, tone) = if !enabled {
        (
            tr("overlay.notify.off"),
            tr("overlay.notify.off_body"),
            muted(),
        )
    } else if !status.desktop_supported || !status.tool_available {
        (
            tr("overlay.notify.unsupported"),
            crate::state::i18n::tr_source(status.permission_note),
            yellow(),
        )
    } else if let Some(block) = status.blocked_by
        && block != crate::state::DeliveryBlock::WindowFocused
    {
        (
            tr("overlay.notify.blocked"),
            crate::state::i18n::tr_source(block.label()),
            yellow(),
        )
    } else {
        (
            tr("overlay.notify.on"),
            crate::state::i18n::tr_source(status.permission_note),
            green(),
        )
    };
    let (detail_el, detail_h) =
        wrapped_lines(&detail, FS_SMALL, muted(), inner_w - 40.0, LINE_H_SMALL);
    let backend = tr_args(
        "overlay.notify.backend",
        &[
            ("platform", Arg::Str(status.platform)),
            ("backend", Arg::Str(status.backend)),
        ],
    );
    let (backend_el, backend_h) = wrapped_lines(&backend, FS_TINY, dim(), inner_w, LINE_H_SMALL);
    let result_h = if card.result.is_some() { 20.0 } else { 0.0 };
    let result_el = card.result.as_ref().map_or_else(
        || row().size(Size::Fixed(0.0), Size::Fixed(0.0)),
        |result| {
            let shown = fit_text(result, FS_TINY, inner_w, false);
            fixed_label(&shown, FS_TINY, fg_body(), 18.0)
        },
    );
    let panel_h = 2.0 * PANEL_PAD
        + 2.0
        + 24.0
        + 12.0
        + 24.0
        + 4.0
        + detail_h
        + 8.0
        + backend_h
        + 8.0
        + result_h
        + 12.0
        + 2.0 * BUTTON_H
        + 8.0;
    let card_block = row()
        .size(
            Size::Fixed(inner_w),
            Size::Fixed(20.0 + 2.0 + detail_h + 16.0),
        )
        .radius(RADIUS_MD)
        .border(over(t().input, t().dialog_surface), 1.0)
        .padding(edges(12.0, 8.0, 12.0, 8.0))
        .align(Align::Start)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .radius(RADIUS_XS)
                .fill(tone)
                .absolute(0.0, 6.0),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(22.0 + detail_h))
                .padding(edges(16.0, 0.0, 0.0, 0.0))
                .gap(2.0)
                .child(fixed_label_medium(&head, FS_BODY, fg_text(), 20.0))
                .child(detail_el),
        );
    let toggle_label = if enabled {
        tr("overlay.notify.turn_off")
    } else {
        tr("overlay.notify.turn_on")
    };
    let settings = tr("overlay.notify.open_settings");
    let test = tr("overlay.notify.send_test");
    let close = tr("overlay.action.close");
    let row_one_w = snap4((text_width_px(&toggle_label, FS_SMALL, true) + 24.0).max(52.0))
        + snap4((text_width_px(&test, FS_SMALL, true) + 24.0).max(52.0))
        + 8.0;
    let row_two_w = snap4((text_width_px(&settings, FS_SMALL, true) + 24.0).max(52.0))
        + snap4((text_width_px(&close, FS_SMALL, true) + 24.0).max(52.0))
        + 8.0;
    let actions = if row_one_w + 8.0 + row_two_w <= inner_w {
        footer_row(
            inner_w,
            vec![
                dialog_button(
                    state,
                    "notify.toggle",
                    &toggle_label,
                    if enabled {
                        ButtonTone::Outline
                    } else {
                        ButtonTone::Primary
                    },
                    false,
                    |s: &mut State| s.notification_toggle(),
                ),
                dialog_button(
                    state,
                    "notify.test",
                    &test,
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.notification_send_test(),
                ),
                dialog_button(
                    state,
                    "notify.settings",
                    &settings,
                    ButtonTone::Outline,
                    false,
                    |s: &mut State| s.notification_open_settings(),
                ),
                spacer(),
                dialog_button(
                    state,
                    "notify.close",
                    &close,
                    ButtonTone::Ghost,
                    false,
                    |s: &mut State| s.close_notification_setup(),
                ),
            ],
        )
    } else {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(2.0 * BUTTON_H + 8.0))
            .gap(8.0)
            .child(footer_row(
                inner_w,
                vec![
                    dialog_button(
                        state,
                        "notify.toggle",
                        &toggle_label,
                        if enabled {
                            ButtonTone::Outline
                        } else {
                            ButtonTone::Primary
                        },
                        false,
                        |s: &mut State| s.notification_toggle(),
                    ),
                    dialog_button(
                        state,
                        "notify.test",
                        &test,
                        ButtonTone::Outline,
                        false,
                        |s: &mut State| s.notification_send_test(),
                    ),
                ],
            ))
            .child(footer_row(
                inner_w,
                vec![
                    dialog_button(
                        state,
                        "notify.settings",
                        &settings,
                        ButtonTone::Outline,
                        false,
                        |s: &mut State| s.notification_open_settings(),
                    ),
                    spacer(),
                    dialog_button(
                        state,
                        "notify.close",
                        &close,
                        ButtonTone::Ghost,
                        false,
                        |s: &mut State| s.close_notification_setup(),
                    ),
                ],
            ))
    };
    let panel = dialog_surface("notify.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(8.0)
        .child(title_line(&label, inner_w))
        .child(card_block)
        .child(backend_el)
        .child(result_el)
        .child(spacer())
        .child(actions);
    modal_frame(
        "notify.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.close_notification_setup(),
    )
}

// ---- large paste -------------------------------------------------------------------

fn large_paste_overlay(state: &State, paste: &LargePaste, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(360.0, 520.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let label = tr("overlay.paste.title");
    let (chars, lines) = state.large_paste_info();
    let body = tr_args(
        "a11y_i18n.plural.overlay.paste.body",
        &[("chars", Arg::Usize(chars)), ("lines", Arg::Usize(lines))],
    );
    let (body_el, body_h) = wrapped_lines(&body, FS_BODY, muted(), inner_w, LINE_H_BODY);
    let preview_lines = wrap_mono(&state.large_paste_preview(), FS_TINY, inner_w - 24.0);
    let preview_h = 96.0;
    let mut preview_col = col()
        .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
        .fill(t().background)
        .border(over(t().input, t().background), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(8.0, 4.0, 8.0, 4.0))
        .gap(0.0)
        .clip();
    for line in preview_lines.iter().take(5) {
        preview_col = preview_col.child(
            El::mono(line.clone(), FS_TINY, muted())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(16.0)),
        );
    }
    let note = tr("overlay.paste.note");
    let (note_el, note_h) = wrapped_lines(&note, FS_SMALL, dim(), inner_w, LINE_H_SMALL);
    let panel_h = 2.0 * PANEL_PAD + 2.0 + 24.0 + body_h + preview_h + note_h + BUTTON_H + 5.0 * 8.0;
    let focus = paste.focus;
    let panel = dialog_surface("paste.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(8.0)
        .child(title_line(&label, inner_w))
        .child(body_el)
        .child(preview_col)
        .child(note_el)
        .child(spacer())
        .child(footer_row(
            inner_w,
            vec![
                dialog_button(
                    state,
                    "paste.insert",
                    &tr("overlay.paste.insert"),
                    ButtonTone::Primary,
                    focus == 0,
                    |s: &mut State| s.large_paste_insert(),
                ),
                dialog_button(
                    state,
                    "paste.save",
                    &tr("overlay.paste.save"),
                    ButtonTone::Outline,
                    focus == 1,
                    |s: &mut State| s.large_paste_save_file(),
                ),
                spacer(),
                dialog_button(
                    state,
                    "paste.cancel",
                    &tr("overlay.action.cancel"),
                    ButtonTone::Ghost,
                    focus == 2,
                    |s: &mut State| s.large_paste_cancel(),
                ),
            ],
        ));
    modal_frame(
        "paste.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.large_paste_cancel(),
    )
}

// ---- feature gallery ---------------------------------------------------------------

fn feature_icon(step: FeatureStep) -> AppIcon {
    use AppIcon;
    match step {
        FeatureStep::Workspaces => AppIcon::Workspaces,
        FeatureStep::Tasks => AppIcon::ListChecks,
        FeatureStep::Agents => AppIcon::Bot,
        FeatureStep::Workbench => AppIcon::Terminal,
        FeatureStep::Review => AppIcon::GitBranch,
    }
}

fn feature_status_dot(done: bool) -> El {
    if done {
        row()
            .size(Size::Fixed(16.0), Size::Fixed(16.0))
            .center()
            .child(El::icon(icons::svg(AppIcon::Check), ICON_SM, muted()))
    } else {
        row()
            .size(Size::Fixed(16.0), Size::Fixed(16.0))
            .center()
            .child(
                row()
                    .size(Size::Fixed(8.0), Size::Fixed(8.0))
                    .radius(RADIUS_XS)
                    .border(yellow(), 1.5),
            )
    }
}

fn feature_agent_glyph(kind: &str) -> El {
    let slot = row().size(Size::Fixed(16.0), Size::Fixed(16.0)).center();
    match kind {
        "claude" => slot.child(El::icon(
            crate::view::brand::CLAUDE_GLYPH,
            ICON_SM,
            crate::view::brand::CLAUDE_ORANGE,
        )),
        "opencode" => slot.child(
            row()
                .size(Size::Fixed(9.0), Size::Fixed(9.0))
                .radius(RADIUS_XXS)
                .border(muted(), 1.5),
        ),
        _ => slot.child(El::icon(icons::svg(AppIcon::Bot), ICON_MD, fg_text())),
    }
}

/// The Workspaces storyboard: three workspace cards with agent strips (`WorkspacesAnimatedVisual`).
fn feature_preview_workspaces(width: f32) -> El {
    type Card = (&'static str, f32, &'static [(&'static str, bool)]);
    const CARDS: [Card; 3] = [
        ("a", 66.0, &[("claude", true)]),
        (
            "b",
            120.0,
            &[("claude", true), ("opencode", false), ("codex", true)],
        ),
        ("c", 92.0, &[("claude", false), ("codex", true)]),
    ];
    let names = [
        tr("overlay.feature.preview.task1"),
        tr("overlay.feature.preview.task2"),
        tr("overlay.feature.preview.task3"),
    ];
    let mut cards = col().size(Size::Grow(1.0), Size::Fixed(286.0)).gap(4.0);
    for (index, (_, card_h, agents)) in CARDS.iter().enumerate() {
        let selected = index == 0;
        let inner_w = width - 20.0 - 2.0 - 16.0;
        let head = row()
            .size(Size::Fixed(inner_w - 12.0), Size::Fixed(22.0))
            .padding(edges(6.0, 0.0, 6.0, 0.0))
            .gap(12.0)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(9.0), Size::Fixed(9.0))
                    .radius(RADIUS_SM)
                    .fill(crate::view::brand::SUCCESS_DOT),
            )
            .child(
                El::text(names[index].clone(), FS_MD, fg_text())
                    .semibold()
                    .size(Size::Fixed(inner_w - 40.0), Size::Fixed(22.0)),
            );
        let mut agents_col = col()
            .size(Size::Fixed(inner_w), Size::Fixed((*card_h) - 42.0))
            .padding(edges(30.0, 10.0, 8.0, 2.0))
            .gap(10.0);
        for (agent_kind, done) in *agents {
            let row_w = inner_w - 38.0;
            agents_col = agents_col.child(
                row()
                    .size(Size::Fixed(row_w), Size::Fixed(16.0))
                    .gap(10.0)
                    .align(Align::Center)
                    .child(feature_status_dot(*done))
                    .child(feature_agent_glyph(agent_kind))
                    .child(
                        row()
                            .size(Size::Fixed((row_w * 0.64).round()), Size::Fixed(9.0))
                            .radius(RADIUS_SM)
                            .fill(fg_u8(ALPHA_TRACK)),
                    ),
            );
        }
        cards = cards.child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(*card_h))
                .radius(RADIUS_LG)
                .fill(if selected { t().accent } else { t().card })
                .padding(edges(8.0, 10.0, 8.0, 10.0))
                .gap(0.0)
                .child(head)
                .child(agents_col),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(308.0))
        .radius(RADIUS_CARD)
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .padding(Edges::all(10.0))
        .child(cards)
}

/// `SupportedAgentsMarquee`: the agent pills twice on one track, 36 s linear infinite,
/// translating the track by half its own width (`-50%`) inside an overflow-hidden strip.
fn feature_marquee_strip(width: f32) -> El {
    const AGENTS: [&str; 6] = [
        "Claude",
        "Codex",
        "Copilot",
        "Antigravity",
        "OpenCode",
        "Gemini",
    ];
    let gap = 6.0;
    let mut pills: Vec<(&str, f32, f32)> = Vec::new();
    let mut unit = 0.0;
    for name in AGENTS {
        let label_w = text_width_px(name, 11.0, false) + 1.0;
        let pill_w = label_w + 12.0 + 4.0 + 16.0;
        unit += pill_w + gap;
        pills.push((name, pill_w, label_w));
    }
    let pill = |name: &'static str, pill_w: f32, label_w: f32| -> El {
        row()
            .size(Size::Fixed(pill_w), Size::Fixed(20.0))
            .radius(RADIUS_LG)
            .fill(fg_u8(ALPHA_SOFT))
            .border(fg_u8(ALPHA_HOVER), 1.0)
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(AppIcon::Bot), ICON_SM, muted()))
            .child(
                El::text(name.to_owned(), FS_TINY, fg_text())
                    .size(Size::Fixed(label_w), Size::Fixed(16.0)),
            )
    };
    if width < 430.0 {
        let mut still = row()
            .key("feature.marquee.track")
            .size(Size::Fixed(width), Size::Fixed(26.0))
            .gap(gap)
            .align(Align::Center);
        let mut used = 0.0;
        for (name, pill_w, label_w) in &pills {
            let next = if used > 0.0 { gap + *pill_w } else { *pill_w };
            if used > 0.0 && used + next > width {
                break;
            }
            used += next;
            still = still.child(pill(name, *pill_w, *label_w));
        }
        return still;
    }
    let mut track = row()
        .key("feature.marquee.track")
        .size(Size::Fixed(unit * 2.0), Size::Fixed(20.0))
        .gap(gap)
        .align(Align::Center)
        .flash(feature_marquee());
    for _ in 0..2 {
        for (name, pill_w, label_w) in &pills {
            track = track.child(pill(name, *pill_w, *label_w));
        }
    }
    row()
        .size(Size::Fixed(width), Size::Fixed(26.0))
        .clip()
        .align(Align::Center)
        .child(track)
}

fn feature_preview(step: FeatureStep, width: f32, height: f32) -> El {
    if step == FeatureStep::Workspaces {
        return feature_preview_workspaces(width);
    }
    let names = [
        tr("overlay.feature.preview.task1"),
        tr("overlay.feature.preview.task2"),
        tr("overlay.feature.preview.task3"),
    ];
    let agents = step == FeatureStep::Agents;
    let inner_h = (height - 24.0).max(80.0);
    let marquee_h = if agents && inner_h >= 190.0 {
        34.0
    } else {
        0.0
    };
    let rows_h = inner_h - marquee_h;
    let row_count = if rows_h >= 200.0 { 3 } else { 2 };
    let gap = 8.0;
    let row_h = ((rows_h - gap * (row_count as f32 - 1.0)) / row_count as f32)
        .floor()
        .clamp(40.0, 68.0);
    let meta_label = tr("motion.feature.meta_zero");
    let meta_w = if agents {
        text_width_px(&meta_label, 11.0, true) + 14.0
    } else {
        0.0
    };
    let mut rows = col().size(Size::Fixed(width), Size::Fixed(rows_h)).gap(gap);
    for (index, name) in names.iter().take(row_count).enumerate() {
        let selected = index == 0;
        // Row width less the padding, dot, icon, four gaps and the meta text.
        let meta_slot = if agents && index == 0 {
            meta_w - 6.0
        } else {
            0.0
        };
        let name_w = (width - 24.0 - 8.0 - 16.0 - 4.0 * 8.0 - meta_slot).max(0.0);
        let name = fit_text(name, FS_BODY, name_w, selected);
        let mut line = col()
            .size(Size::Fixed(width), Size::Fixed(row_h))
            .radius(RADIUS_MD)
            .fill(if selected {
                fg_u8(if t().dark { 30 } else { 18 })
            } else {
                Color::TRANSPARENT
            })
            .padding(edges(12.0, 8.0, 12.0, 8.0))
            .gap(4.0);
        let mut head = row()
            .size(Size::Fixed(width - 24.0), Size::Fixed(20.0))
            .gap(8.0)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(8.0), Size::Fixed(8.0))
                    .radius(RADIUS_XS)
                    .fill(green()),
            )
            .child(
                El::text(name, FS_BODY, fg_text())
                    .semibold()
                    .size(Size::Fixed(name_w), Size::Fixed(20.0)),
            );
        if agents && index == 0 {
            let ring_base = fg_text();
            head = head.child(
                row()
                    .key("feature.click.ring")
                    .size(Size::Fixed(28.0), Size::Fixed(28.0))
                    .radius(RADIUS_XL)
                    .border(wash(ring_base, 128), 2.0)
                    .absolute(-10.0, -10.0)
                    .flash(feature_click_ring()),
            );
        }
        head = head.child(spacer());
        if agents && index == 0 {
            head = head.child(
                El::text(meta_label.clone(), FS_TINY, fg_text())
                    .semibold()
                    .size(Size::Fixed(meta_w - 6.0), Size::Fixed(16.0))
                    .key("feature.meta.pulse")
                    .flash(feature_meta_pulse()),
            );
        }
        head = head.child(El::icon(icons::svg(feature_icon(step)), ICON_MD, muted()));
        line = line.child(head);
        let bars = if row_h >= 60.0 { 2 } else { 1 };
        for (row_index, fraction) in [0.64_f32, 0.82].iter().take(bars).enumerate() {
            if agents && index == 1 && row_index == 0 {
                let msg = fit_text(
                    &tr("motion.onboarding.demo.agent"),
                    11.0,
                    width - 90.0,
                    false,
                );
                line = line.child(
                    row()
                        .size(Size::Fixed(width - 24.0), Size::Fixed(16.0))
                        .padding(edges(12.0, 0.0, 0.0, 0.0))
                        .align(Align::Center)
                        .child(
                            El::text(msg.clone(), FS_TINY, fg_text())
                                .size(
                                    Size::Fixed(text_width_px(&msg, 11.0, false) + 1.0),
                                    Size::Fixed(16.0),
                                )
                                .key("feature.msg.pop")
                                .flash(feature_msg_pop(fg_text())),
                        ),
                );
                continue;
            }
            let bar_w = ((width - 44.0) * fraction).round();
            let mut bar = row()
                .size(Size::Fixed(width - 24.0), Size::Fixed(12.0))
                .padding(edges(12.0, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .gap(8.0);
            if row_index == 0 {
                bar = bar.child(El::icon(icons::svg(AppIcon::Check), ICON_XS, dim()));
            } else {
                bar = bar.child(row().size(Size::Fixed(10.0), Size::Fixed(10.0)));
            }
            bar = bar.child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(6.0))
                    .radius(RADIUS_CHIP)
                    .fill(fg_u8(if selected { 44 } else { 30 })),
            );
            line = line.child(bar);
        }
        if agents && index == 2 {
            line = line.enter(feature_child_card(&format!(
                "feature.child.{}",
                step.index()
            )));
        }
        rows = rows.child(line);
    }
    let mut preview = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().background)
        .border(over(t().input, t().background), 1.0)
        .radius(RADIUS_LG)
        .padding(edges(16.0, 12.0, 16.0, 12.0))
        .gap(0.0);
    if marquee_h > 0.0 {
        preview = preview
            .child(feature_marquee_strip(width - 28.0))
            .child(row().size(Size::Fixed(width - 28.0), Size::Fixed(8.0)));
    }
    preview.child(rows)
}

fn centered_lines(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = wrap_to_width(text, size, width, false);
    let height = (lines.len() as f32 * line_h).max(line_h);
    let mut col_el = col().size(Size::Fixed(width), Size::Fixed(height)).gap(0.0);
    for line in lines {
        let line_w = text_width_px(&line, size, false) + 1.0;
        col_el = col_el.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(line_h))
                .align(Align::Center)
                .justify(Justify::Center)
                .child(
                    El::text(line, size, color)
                        .size(Size::Fixed(line_w.min(width)), Size::Fixed(line_h)),
                ),
        );
    }
    (col_el, height)
}

fn feature_continue_button(state: &State, label: &str) -> El {
    let hint = if cfg!(target_os = "macos") {
        "⌘↵"
    } else {
        "Ctrl+↵"
    };
    let text_w = text_width_px(label, 14.0, true);
    let hint_w = text_width_px(hint, 10.0, true) + 12.0;
    let width = snap4((text_w + hint_w + 48.0).max(150.0));
    let hovered = state.input().hovered == Some("feature.next");
    crate::view::widgets::press::Pressable::new("feature.next", label.to_owned())
        .rest(if hovered {
            over(fg_text(), t().dialog_surface)
        } else {
            fg_text()
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(36.0))
                .radius(RADIUS_MD)
                .center()
                .gap(8.0)
                .child(
                    El::text(label.to_owned(), FS_MD, t().dialog_surface)
                        .medium()
                        .size(Size::Fixed(text_w + 1.0), Size::Fixed(20.0)),
                )
                .child(
                    row()
                        .size(Size::Fixed(hint_w), Size::Fixed(18.0))
                        .radius(RADIUS_XS)
                        .border(over(fg_u8(ALPHA_DIM), t().dialog_surface), 1.0)
                        .center()
                        .child(
                            El::text(hint, FS_3XS, t().dialog_surface)
                                .medium()
                                .size(Size::Fixed(hint_w), Size::Fixed(14.0)),
                        ),
                ),
            |s: &mut State| s.feature_wall_next(),
        )
}

fn feature_wall_overlay(state: &State, wall: &FeatureWall, width: f32, height: f32) -> El {
    let panel_w = (width - 32.0).clamp(360.0, 1240.0);
    let panel_h = (height - 48.0).clamp(320.0, 780.0);
    let label = tr("overlay.feature.title");
    let header_h = 60.0;
    let footer_h = 64.0;
    let body_h = panel_h - header_h - footer_h - 2.0;
    // At desktop width the rail column is 280px; narrow windows stack the steps above the content.
    let stacked = panel_w < 720.0;
    let tabs_h = if stacked { 50.0 } else { 0.0 };
    let rail_w = if stacked { 0.0 } else { 279.0 };
    let content_w = if stacked {
        panel_w - 2.0
    } else {
        panel_w - rail_w - 3.0
    };
    let content_h = body_h - tabs_h;

    let header = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(header_h))
        .padding(edges(28.0, 0.0, 16.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(title_line(&label, panel_w - 120.0))
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "feature.close",
                &tr("overlay.feature.close"),
                16.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_feature_wall()),
        );

    let mut rail = if stacked {
        row()
            .key("feature.rail")
            .role("tablist")
            .label(tr("overlay.feature.rail"))
            .size(Size::Fixed(content_w), Size::Fixed(tabs_h - 1.0))
            .fill(t().card)
            .gap(4.0)
            .padding(edges(8.0, 6.0, 8.0, 6.0))
            .align(Align::Center)
    } else {
        col()
            .key("feature.rail")
            .role("tablist")
            .label(tr("overlay.feature.rail"))
            .size(Size::Fixed(rail_w), Size::Fixed(body_h))
            .fill(t().card)
            .gap(6.0)
            .padding(edges(8.0, 14.0, 8.0, 8.0))
    };
    for step in FeatureStep::ALL {
        let selected = wall.step == step;
        let done = wall.visited.get(step.index()).copied().unwrap_or(false);
        let key = format!("feature.step.{}", step.index());
        let hovered = state.input().hovered == Some(key.as_str());
        let title = tr(step.title_id());
        let row_w = if stacked {
            ((content_w - 16.0 - 4.0 * 4.0) / 5.0).floor().max(48.0)
        } else {
            rail_w - 16.0
        };
        let text_w = if stacked {
            (row_w - 16.0).max(24.0)
        } else {
            (row_w - 20.0 - 28.0 - 10.0 - 4.0).max(48.0)
        };
        let shown = fit_text(&title, if stacked { FS_SMALL } else { 14.0 }, text_w, false);
        let badge_fill = if done { fg_text() } else { Color::TRANSPARENT };
        let badge_color = if done { t().dialog_surface } else { muted() };
        let badge = row()
            .size(Size::Fixed(28.0), Size::Fixed(28.0))
            .radius(RADIUS_SM)
            .fill(badge_fill)
            .border(
                over(if done { fg_text() } else { t().border }, t().card),
                1.0,
            )
            .center();
        let badge = if done {
            badge.child(El::icon(icons::svg(AppIcon::Check), ICON_MD, badge_color))
        } else {
            badge.child(
                El::text((step.index() + 1).to_string(), FS_SMALL, badge_color)
                    .medium()
                    .size(Size::Fixed(14.0), Size::Fixed(16.0)),
            )
        };
        let mut tab = crate::view::widgets::press::Pressable::new(key, title.clone())
            .rest(if selected {
                t().accent
            } else if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("tab")
                    .checked(selected)
                    .size(
                        Size::Fixed(row_w),
                        Size::Fixed(if stacked { 38.0 } else { 44.0 }),
                    )
                    .radius(RADIUS_MD)
                    .gap(if stacked { 0.0 } else { 10.0 })
                    .padding(if stacked {
                        edges(4.0, 0.0, 4.0, 0.0)
                    } else {
                        edges(10.0, 0.0, 10.0, 0.0)
                    })
                    .align(Align::Center),
                move |s: &mut State| s.feature_wall_select(step),
            );
        if !stacked {
            tab = tab.child(badge);
        }
        tab = tab.child(
            El::text(
                shown.clone(),
                if stacked { FS_TINY } else { 14.0 },
                fg_text(),
            )
            .medium()
            .size(
                Size::Fixed(
                    text_width_px(&shown, if stacked { FS_TINY } else { 14.0 }, true) + 1.0,
                ),
                Size::Fixed(if stacked { 16.0 } else { 20.0 }),
            ),
        );
        rail = rail.child(tab);
    }

    let step = wall.step;
    let step_title = tr(step.title_id());
    let lede = tr(step.lede_id());
    let text_col_w = (content_w - 64.0).clamp(120.0, 640.0);
    let (lede_el, lede_h) = centered_lines(&lede, 14.0, muted(), text_col_w, 23.0);
    let preview_w = 440.0_f32.min((content_w - 64.0).max(120.0));
    let preview_h = if step == FeatureStep::Workspaces {
        308.0
    } else {
        (content_h - 24.0 - 34.0 - 12.0 - lede_h - 12.0 - 24.0).clamp(120.0, 308.0)
    };
    let preview = feature_preview(step, preview_w, preview_h);
    let title_w = text_width_px(&step_title, 24.0, true) + 2.0;
    let content = col()
        .size(Size::Fixed(content_w), Size::Fixed(content_h))
        .padding(edges(32.0, 24.0, 32.0, 16.0))
        .gap(12.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(content_w - 64.0), Size::Fixed(34.0))
                .center()
                .child(
                    El::text(
                        fit_text(&step_title, 24.0, text_col_w, true),
                        FS_HERO,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Fixed(title_w.min(text_col_w)), Size::Fixed(34.0)),
                ),
        )
        .child(lede_el)
        .child(preview);
    // A short window scrolls the step's text and preview instead of running under the footer.
    let (content, _, _) = scroll_body(state, "feature", content, content_w, content_h);
    let is_last = step.next().is_none();
    let continue_label = if is_last {
        tr("overlay.feature.done")
    } else {
        tr("overlay.feature.continue")
    };
    let footer = row()
        .size(Size::Fixed(panel_w - 2.0), Size::Fixed(footer_h))
        .padding(edges(28.0, 0.0, 24.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label(
            &tr("overlay.feature.footer"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(spacer())
        .child(feature_continue_button(state, &continue_label));
    let body = if stacked {
        col()
            .size(Size::Fixed(panel_w - 2.0), Size::Fixed(body_h))
            .gap(0.0)
            .child(rail)
            .child(hairline(divider(), 1.0))
            .child(content)
    } else {
        row()
            .size(Size::Fixed(panel_w - 2.0), Size::Fixed(body_h))
            .gap(0.0)
            .child(rail)
            .child(hairline(divider(), body_h))
            .child(content)
    };
    let panel = dialog_surface("feature.dialog")
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body)
        .child(hairline(divider(), 1.0))
        .child(footer);
    modal_frame(
        "feature.scrim",
        &label,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.close_feature_wall(),
    )
}

/// Consent for managed agent status hooks: no third-party config is written before this.
fn agent_hooks_consent_overlay(state: &State, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(340.0, 460.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let title = tr("overlay.agent_hooks.title");
    let body = tr("overlay.agent_hooks.body");
    let (body_el, body_h) = wrapped_lines(&body, FS_SMALL, muted(), inner_w, LINE_H_SMALL);
    let content_h = 20.0 + DIALOG_GAP + body_h + DIALOG_GAP + 16.0 + BUTTON_H;
    let panel_h = snap4(content_h + 2.0 * PANEL_PAD + 2.0);
    let cancel = dialog_button(
        state,
        "agent_hooks.cancel",
        &tr("overlay.agent_hooks.cancel"),
        ButtonTone::Outline,
        false,
        |s: &mut State| s.agent_status_cancel_consent(),
    );
    let confirm = dialog_button(
        state,
        "agent_hooks.confirm",
        &tr("overlay.agent_hooks.confirm"),
        ButtonTone::Primary,
        true,
        |s: &mut State| s.agent_status_confirm_hooks(),
    );
    let content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(
            El::text(fit_text(&title, 14.0, inner_w, true), FS_MD, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(20.0)),
        )
        .child(body_el)
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
                .gap(DIALOG_GAP)
                .align(Align::Center)
                .child(spacer())
                .child(cancel)
                .child(confirm),
        );
    let panel = col()
        .key("agent_hooks.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .radius(RADIUS_LG)
        .fill(t().dialog_surface)
        .border(over(t().border, t().background), 1.0)
        .padding(edges(PANEL_PAD, PANEL_PAD, PANEL_PAD, PANEL_PAD))
        .child(content);
    modal_frame(
        "agent_hooks.scrim",
        &title,
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.agent_status_cancel_consent(),
    )
}

/// Confirmation of an agent install or update: the exact command, then Run / Cancel. Nothing
/// runs before Run.
fn agent_command_overlay(
    state: &State,
    prompt: &crate::state::AgentCommandPrompt,
    width: f32,
    height: f32,
) -> El {
    use crate::state::AgentCommandKind as CommandKind;
    let panel_w = (width - 48.0).clamp(340.0, 520.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let title = tr_args(
        match prompt.kind {
            CommandKind::Install => "overlay.agent_command.title_install",
            CommandKind::Update => "overlay.agent_command.title_update",
        },
        &[("name", Arg::Str(&prompt.name))],
    );
    let (body_el, body_h) = wrapped_lines(
        &tr("overlay.agent_command.body"),
        FS_SMALL,
        muted(),
        inner_w,
        LINE_H_SMALL,
    );
    // The command, hard-wrapped so every character of it is on screen.
    let command_lines = wrap_mono(&prompt.command, FS_SMALL, inner_w - 24.0);
    let line_h = LINE_H_SMALL;
    let command_h = command_lines.len() as f32 * line_h + 20.0;
    let mut command_col = col()
        .size(Size::Fixed(inner_w - 24.0), Size::Grow(1.0))
        .gap(0.0);
    for line in &command_lines {
        command_col = command_col.child(
            El::mono(line.clone(), FS_SMALL, fg_text())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(line_h)),
        );
    }
    let command_box = row()
        .key("agent_command.command")
        .role("text")
        .label(prompt.command.clone())
        .size(Size::Fixed(inner_w), Size::Fixed(command_h))
        .fill(t().background)
        .border(divider(), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(12.0, 10.0, 12.0, 10.0))
        .child(command_col);
    let (shell_el, shell_h) = if prompt.via_shell {
        wrapped_lines(
            &tr("overlay.agent_command.via_shell"),
            FS_SMALL,
            yellow(),
            inner_w,
            LINE_H_SMALL,
        )
    } else {
        (col().size(Size::Fixed(inner_w), Size::Fixed(0.0)), 0.0)
    };
    let gaps = if prompt.via_shell { 4.0 } else { 3.0 } * DIALOG_GAP;
    let content_h = 20.0 + body_h + command_h + shell_h + BUTTON_H + gaps;
    let panel_h = snap4(content_h + 2.0 * PANEL_PAD + 2.0).min(height - 32.0);
    let cancel = dialog_button(
        state,
        "agent_command.cancel",
        &tr("overlay.action.cancel"),
        ButtonTone::Outline,
        false,
        |s: &mut State| s.agent_command_cancel(),
    );
    let run = dialog_button(
        state,
        "agent_command.run",
        &tr("overlay.agent_command.run"),
        ButtonTone::Primary,
        true,
        |s: &mut State| s.agent_command_confirm(),
    );
    let mut content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(DIALOG_GAP)
        .child(
            El::text(fit_text(&title, 14.0, inner_w, true), FS_MD, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(20.0)),
        )
        .child(body_el)
        .child(command_box);
    if prompt.via_shell {
        content = content.child(shell_el);
    }
    content = content.child(spacer()).child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
            .gap(DIALOG_GAP)
            .align(Align::Center)
            .child(spacer())
            .child(cancel)
            .child(run),
    );
    let panel = col()
        .key("agent_command.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .radius(RADIUS_LG)
        .fill(t().dialog_surface)
        .border(over(t().border, t().background), 1.0)
        .padding(edges(PANEL_PAD, PANEL_PAD, PANEL_PAD, PANEL_PAD))
        .child(content);
    modal_frame(
        "agent_command.scrim",
        &tr("overlay.agent_command.dialog"),
        panel,
        panel_w,
        panel_h,
        width,
        height,
        |s: &mut State| s.agent_command_cancel(),
    )
}
