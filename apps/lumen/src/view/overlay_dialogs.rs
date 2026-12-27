//! Product overlays beyond onboarding: shortcut cheat sheet, what's new, update details,
//! workspace trust, confirmations, session export, notification setup and large paste. Every dialog sits on the shared 140/255 scrim, traps focus through its own
//! layer and closes on Escape and a scrim press.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    ConfirmFocus, ConfirmKind, ConfirmState, ExportDialog, LargePaste, NotificationCard,
    OverlayDialogs, ShortcutsSheet, TrustChange, TrustGate, TrustItem, TrustKind, TrustState,
    UpdateStage, UpdateStatus,
};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::fit_panel;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr as sheet_text;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_code_line, wrap_to_width};
use crate::view::theme::RADIUS_NONE;
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_SMALL, FS_TINY, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM,
    accent, accent_ink, dim, divider, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::theme::{FS_XL, ICON_LG, ICON_MD, RADIUS_XS};
use crate::view::widgets::checkbox;
use crate::view::widgets::switch_control;
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    popover_surface, scroll_thumb, spacer, thumb_len,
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
        let mut wrapped = wrap_code_line(line, columns);
        // A path must not end on an orphan such as a bare extension: the last row borrows the
        // end of the one above it.
        if let [.., above, last] = wrapped.as_mut_slice() {
            let missing = 8_usize.saturating_sub(last.chars().count());
            let keep = above.chars().count().saturating_sub(missing);
            if missing > 0 && keep >= missing {
                let tail: String = above.chars().skip(keep).collect();
                *above = above.chars().take(keep).collect();
                last.insert_str(0, &tail);
            }
        }
        lines.extend(wrapped);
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
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "sheet.close",
            &tr("overlay.sheet.close"),
            |s: &mut State| s.close_shortcuts_sheet(),
        ));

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
            // The chords take what they need at the right edge; the name gets the rest and
            // wraps, so two long names are never cut down to the same text.
            let chord_w = text_width_px(chords, FS_TINY, false).min(inner_w * 0.38) + 1.0;
            let title_w = (inner_w - chord_w - 4.0 - 8.0 - 2.0 * 8.0).max(60.0);
            let names = if *heading {
                Vec::new()
            } else {
                wrap_to_width(title, FS_SMALL, title_w, false)
            };
            let h = if *heading {
                heading_h
            } else {
                row_h + 16.0 * names.len().saturating_sub(1) as f32
            };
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
                let shown_chords = fit_text(chords, FS_TINY, inner_w * 0.38, false);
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
                        .size(Size::Fixed(inner_w), Size::Fixed(h))
                        .gap(8.0)
                        .padding(edges(4.0, 0.0, 8.0, 0.0))
                        .radius(RADIUS_SM)
                        .align(Align::Center)
                        .fill(if hovered {
                            fg_u8(ALPHA_HOVER)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(names.into_iter().fold(
                            col().size(Size::Fixed(title_w), Size::Fixed(h - 10.0)),
                            |column, line| {
                                column.child(
                                    El::text(line, FS_SMALL, fg_body())
                                        .size(Size::Fixed(title_w), Size::Fixed(16.0)),
                                )
                            },
                        ))
                        .child(spacer())
                        .child(
                            El::text(shown_chords, FS_TINY, chords_color)
                                .size(Size::Fixed(chord_w), Size::Fixed(16.0)),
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
const WHATS_NEW: [(&str, &str); 3] = [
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

const TRUST_ROW_H: f32 = 40.0;
const TRUST_LINE_H: f32 = 16.0;
/// Lines of one file shown on the trust screen; the rest is named, not drawn.
const TRUST_MAX_LINES: usize = 40;

fn trust_kind_label(kind: TrustKind) -> String {
    match kind {
        TrustKind::Hooks => tr("overlay.trust.hooks"),
        TrustKind::Mcp => tr("overlay.trust.mcp"),
        TrustKind::RepoSettings => tr("chat_agents.ux.trust.kind_repo"),
        TrustKind::Plugin => tr("chat_agents.ux.trust.kind_plugin"),
        TrustKind::Tasks => tr("chat_agents.ux.trust.kind_tasks"),
        TrustKind::Launch => tr("chat_agents.ux.trust.kind_launch"),
        TrustKind::GitHook => tr("chat_agents.ux.trust.kind_githook"),
        TrustKind::Envrc => tr("chat_agents.ux.trust.kind_envrc"),
        TrustKind::Devcontainer => tr("chat_agents.ux.trust.kind_devcontainer"),
        TrustKind::AgentConfig => tr("chat_agents.ux.trust.kind_agent"),
        TrustKind::Endpoint => tr("chat_agents.ux.trust.kind_endpoint"),
    }
}

fn trust_gate_label(gate: TrustGate) -> String {
    match gate {
        TrustGate::AsksFirst => tr("chat_agents.ux.trust.gate_trust"),
        TrustGate::PluginSettings => tr("chat_agents.ux.trust.gate_plugins"),
        TrustGate::OnDemand => tr("chat_agents.ux.trust.gate_on_demand"),
        TrustGate::Git => tr("chat_agents.ux.trust.gate_git"),
        TrustGate::OtherTools => tr("chat_agents.ux.trust.gate_other"),
    }
}

/// One row (kind, path, who decides, change badge) with its contents below when open.
fn trust_row(index: usize, item: &TrustItem, width: f32) -> (El, f32) {
    let badge = match item.change {
        TrustChange::New => Some((tr("chat_agents.ux.trust.change_new"), yellow())),
        TrustChange::Changed => Some((tr("chat_agents.ux.trust.change_changed"), yellow())),
        TrustChange::Removed => Some((tr("chat_agents.ux.trust.change_removed"), muted())),
        TrustChange::Unchanged => None,
    };
    let badge_w = badge.as_ref().map_or(0.0, |(text, _)| {
        text_width_px(text, FS_TINY, true).ceil() + 2.0
    });
    let text_w = width - 16.0 - badge_w - 8.0;
    let kind = trust_kind_label(item.kind);
    let heading = fit_text(&format!("{kind} · {}", item.path), FS_SMALL, text_w, true);
    let gate = fit_text(&trust_gate_label(item.kind.gate()), FS_TINY, text_w, false);
    let mut header = row()
        .key(format!("trust.item.{index}"))
        .role("button")
        .label(heading.clone())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(TRUST_ROW_H))
        .radius(RADIUS_SM)
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.trust_toggle_item(index))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .child(fixed_label_medium(&heading, FS_SMALL, fg_text(), 20.0))
                .child(fixed_label(&gate, FS_TINY, muted(), TRUST_LINE_H)),
        );
    if let Some((text, color)) = badge {
        header = header.child(fixed_label_semibold(&text, FS_TINY, color, TRUST_LINE_H));
    }
    let mut block = col().gap(4.0).child(header);
    let mut height = TRUST_ROW_H;
    if item.open && !item.preview.is_empty() {
        let mut lines = wrap_mono(&item.preview, FS_TINY, width - 24.0);
        if lines.len() > TRUST_MAX_LINES {
            lines.truncate(TRUST_MAX_LINES);
            lines.push("…".to_owned());
        }
        let box_h = lines.len() as f32 * TRUST_LINE_H + 8.0;
        let mut preview = col()
            .size(Size::Fixed(width), Size::Fixed(box_h))
            .fill(t().background)
            .border(over(t().input, t().background), 1.0)
            .radius(RADIUS_SM)
            .padding(edges(8.0, 4.0, 8.0, 4.0))
            .gap(0.0);
        for line in lines {
            preview = preview.child(
                El::mono(line, FS_TINY, muted())
                    .size(Size::Fixed(width - 24.0), Size::Fixed(TRUST_LINE_H)),
            );
        }
        block = block.child(preview);
        height += 4.0 + box_h;
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

fn trust_overlay(state: &State, trust_state: &TrustState, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(360.0, 600.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let granting = trust_state.needs_grant();
    let label = if granting {
        tr("overlay.trust.title")
    } else {
        tr("chat_agents.ux.trust.title_review")
    };
    let (intro_el, intro_h) = wrapped_lines(
        &tr("chat_agents.ux.trust.body"),
        FS_BODY,
        muted(),
        inner_w,
        LINE_H_BODY,
    );
    let workspace = fit_text(&trust_state.workspace, FS_TINY, inner_w - 16.0, false);
    let mut panel = dialog_surface("trust.dialog")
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
        );
    let mut panel_h = 2.0 * PANEL_PAD + 2.0 + 24.0 + 8.0 + intro_h + 8.0 + 24.0 + 8.0 + BUTTON_H;
    for (index, item) in trust_state.items.iter().enumerate() {
        let (block, block_h) = trust_row(index, item, inner_w);
        panel = panel.child(block);
        panel_h += block_h + 8.0;
    }
    let cancel_focus = trust_state.focus == 0;
    let trust_focus = trust_state.focus == 1;
    let hint = if granting {
        fit_text(&tr("overlay.trust.hint"), FS_TINY, inner_w - 260.0, false)
    } else {
        String::new()
    };
    let accept = if granting {
        tr("overlay.trust.trust")
    } else {
        tr("chat_agents.ux.trust.mark_reviewed")
    };
    panel = panel.child(footer_row(
        inner_w,
        vec![
            fixed_label(&hint, FS_TINY, dim(), LINE_H_SMALL),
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
                &accept,
                ButtonTone::Primary,
                trust_focus,
                |s: &mut State| s.trust_accept(),
            ),
        ],
    ));
    let fitted = fit_panel(state, "trust", panel, panel_w, panel_h, height, (3, 1));
    modal_frame(
        "trust.scrim",
        &label,
        fitted.panel,
        panel_w,
        fitted.panel_h,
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

/// What deleting would lose: every part is read whole, the headline and each note on its own
/// lines, because this is the text the decision rests on.
fn confirm_warning_row(warning: &str, inner_w: f32) -> (El, f32) {
    let (head, note) = warning.split_once(" · ").unwrap_or((warning, ""));
    let room = (inner_w - ICON_LG - 6.0).max(24.0);
    let head = wrap_to_width(head, FS_BODY, room, true)
        .into_iter()
        .map(|line| (line, yellow()));
    let note = if note.is_empty() {
        Vec::new()
    } else {
        wrap_to_width(note, FS_BODY, room, false)
    };
    let lines: Vec<(String, Color)> = head
        .chain(note.into_iter().map(|line| (line, muted())))
        .collect();
    let height = 20.0 * lines.len().max(1) as f32;
    let words = lines.into_iter().fold(
        col().size(Size::Fixed(room), Size::Fixed(height)),
        |words, (line, color)| {
            words.child(El::text(line, FS_BODY, color).size(Size::Fixed(room), Size::Fixed(20.0)))
        },
    );
    let block = row()
        .size(Size::Fixed(inner_w), Size::Fixed(height))
        .gap(6.0)
        .child(El::icon(icons::svg(AppIcon::Folder), ICON_LG, muted()))
        .child(words);
    (block, height)
}

/// The permission list of a plugin consent: one row per permission, a warning sign on the risky
/// ones (`! ` in the dialog text) and a dot on the others (`- `).
fn consent_body(body: &str, width: f32, line_h: f32) -> (El, f32) {
    const MARK_W: f32 = 20.0;
    let mut column = col().gap(0.0);
    let mut height = 0.0_f32;
    for line in body.lines() {
        let (risky, text) = match (line.strip_prefix("! "), line.strip_prefix("- ")) {
            (Some(rest), _) => (Some(true), rest),
            (None, Some(rest)) => (Some(false), rest),
            _ => (None, line),
        };
        let text_w = if risky.is_some() {
            width - MARK_W
        } else {
            width
        };
        let ink = if risky == Some(true) {
            fg_text()
        } else {
            muted()
        };
        let (block, h) = if text.is_empty() {
            (col().size(Size::Fixed(text_w), Size::Fixed(8.0)), 8.0)
        } else {
            wrapped_lines(text, FS_BODY, ink, text_w, line_h)
        };
        let mark = risky.map(|risky| {
            row()
                .size(Size::Fixed(MARK_W), Size::Fixed(line_h))
                .align(Align::Center)
                .child(if risky {
                    El::icon(icons::svg(AppIcon::TriangleAlert), ICON_MD, yellow())
                } else {
                    El::icon(icons::svg(AppIcon::Check), ICON_MD, muted())
                })
        });
        let mut entry = row().size(Size::Fixed(width), Size::Fixed(h));
        if let Some(mark) = mark {
            entry = entry.child(mark);
        }
        column = column.child(entry.child(block));
        height += h;
    }
    (column.size(Size::Fixed(width), Size::Fixed(height)), height)
}

/// Files named in a delete confirmation; a longer list ends with how many more there are.
const CONFIRM_FILE_ROWS: usize = 8;

fn confirm_file_list(files: &[String], width: f32) -> (El, f32) {
    let line_h = 18.0;
    let mut lines: Vec<String> = files
        .iter()
        .take(CONFIRM_FILE_ROWS)
        .map(|file| fit_text(file, FS_SMALL, width, false))
        .collect();
    if files.len() > CONFIRM_FILE_ROWS {
        lines.push(tr_args(
            "git.ignored.more",
            &[("n", Arg::Usize(files.len() - CONFIRM_FILE_ROWS))],
        ));
    }
    let height = lines.len() as f32 * line_h;
    let mut list = col()
        .key("confirm.files")
        .role("list")
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(0.0);
    for line in lines {
        list = list.child(fixed_label(&line, FS_SMALL, yellow(), line_h));
    }
    (list, height)
}

fn confirm_overlay(state: &State, confirm: &ConfirmState, width: f32, height: f32) -> El {
    let panel_w = (width - 48.0).clamp(320.0, 420.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let focus = confirm.focus;
    // Unified dialog typography: 18px semibold title over a 13px/19.5 description line.
    let title_h = 24.0;
    let desc_line_h = 19.5;
    let (body_el, body_h) = if matches!(confirm.kind, ConfirmKind::PluginConsent { .. }) {
        consent_body(&confirm.body, inner_w, desc_line_h)
    } else {
        wrapped_lines(&confirm.body, FS_BODY, muted(), inner_w, desc_line_h)
    };
    let title_fit = fit_text(&confirm.title, FS_XL, inner_w, true);
    let header_h = title_h + 2.0 + body_h;
    let mut content = col()
        .size(Size::Fixed(inner_w), Size::Grow(1.0))
        .gap(12.0)
        .child(
            col()
                .size(Size::Fixed(inner_w), Size::Fixed(header_h))
                .gap(2.0)
                .child(
                    El::text(title_fit, FS_XL, fg_text())
                        .semibold()
                        .size(Size::Fixed(inner_w), Size::Fixed(title_h)),
                )
                .child(body_el),
        );
    let mut used_h = 2.0 + 2.0 * PANEL_PAD + header_h;
    if let ConfirmKind::DeleteWorkspaceIgnored { files, .. } = &confirm.kind {
        let (el, h) = confirm_file_list(files, inner_w);
        content = content.child(el);
        used_h += 12.0 + h;
    }
    if let Some(warning) = &confirm.warning {
        // A plugin's warning is a sentence about what it may do, so it is read whole; the other
        // dialogs name a folder, which fits one row.
        if matches!(confirm.kind, ConfirmKind::PluginConsent { .. }) {
            let (el, h) = wrapped_lines(warning, FS_BODY, yellow(), inner_w, desc_line_h);
            content = content.child(el);
            used_h += 12.0 + h;
        } else {
            let (el, h) = confirm_warning_row(warning, inner_w);
            content = content.child(el);
            used_h += 12.0 + h;
        }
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
        + 8.0
        + 24.0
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
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0))
                .gap(12.0)
                .align(Align::Center)
                .child(switch_control(
                    state,
                    "export.redact",
                    &tr("chat_agents.ux.export.redact"),
                    export.redact,
                    |s: &mut State, _| s.export_toggle_redact(),
                ))
                .child(fixed_label(
                    &fit_text(
                        &tr("chat_agents.ux.export.redact"),
                        FS_SMALL,
                        inner_w - 56.0,
                        false,
                    ),
                    FS_SMALL,
                    fg_body(),
                    LINE_H_SMALL,
                )),
        )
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
            tr("settings_a.notify.permission_unknown"),
            muted(),
        )
    };
    let (detail_el, detail_h) =
        wrapped_lines(&detail, FS_SMALL, muted(), inner_w - 40.0, LINE_H_SMALL);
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
                    ButtonTone::Outline,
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
                        ButtonTone::Outline,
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
                    ButtonTone::Outline,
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
            El::text(fit_text(&title, FS_XL, inner_w, true), FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0)),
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
    let panel = dialog_surface("agent_hooks.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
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
            El::text(fit_text(&title, FS_XL, inner_w, true), FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0)),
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
    let panel = dialog_surface("agent_command.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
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
