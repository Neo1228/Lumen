//! Product overlays beyond onboarding: shortcut cheat sheet, what's new, update details,
//! workspace trust, confirmations, session export, notification setup and large paste. Every dialog sits on the shared 140/255 scrim, traps focus through its own
//! layer and closes on Escape and a scrim press.

use crate::icons::{self, AppIcon};
use crate::state::{
    ConfirmFocus, ConfirmKind, ConfirmState, ExportDialog, LargePaste, NotificationCard,
    OverlayDialogs, ShortcutsSheet, TrustChange, TrustGate, TrustItem, TrustKind, TrustState,
    UpdateStage, UpdateStatus,
};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::dialog_scroll::fit_panel;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr as sheet_text;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_code_line, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, FS_TITLE, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_SM, dim, edges, fg_text, muted, over, reading_line,
};
use crate::view::widgets::checkbox;
use crate::view::widgets::switch_control;
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    popover_surface, scroll_thumb, spacer, thumb_len,
};
use lumen_i18n::Arg;

mod details;
mod platform;
pub(in crate::view) use platform::{crash_overlay, update_pill_row};

use crate::view::widgets::controls::{DIALOG_GAP, DIALOG_PAD as PANEL_PAD};
const BUTTON_H: f32 = CONTROL_LARGE;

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

mod agent;
mod confirm;
mod export;
mod notifications;
mod shortcuts;
mod trust;
mod updates;
use agent::{agent_command_overlay, agent_hooks_consent_overlay};
use confirm::confirm_overlay;
use export::export_overlay;
use notifications::notifications_overlay;
use shortcuts::shortcuts_overlay;
use trust::trust_overlay;
use updates::{update_overlay, update_popover_overlay, whats_new_overlay};

fn title_line(title: &str, width: f32) -> El {
    let title = fit_text(title, FS_TITLE, width, true);
    El::text(title, FS_TITLE, fg_text())
        .semibold()
        .key("frame.title")
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
}

fn wrapped_lines(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = crate::view::text::wrap_help(text, size, width);
    let line_h = line_h.max(reading_line(size, lines.len()));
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

/// A file path broken after a separator (`/`, `\\`, `-`, `_`), never inside a name that fits on a
/// row of its own.
fn wrap_path(path: &str, size: f32, width: f32) -> Vec<String> {
    let cell = mono_width("0", size).max(1.0);
    let columns = ((width / cell).floor() as usize).max(8);
    let mut lines = vec![String::new()];
    for part in path.split_inclusive(['/', '\\', '-', '_']) {
        let used = lines.last().map_or(0, |line| line.chars().count());
        if used > 0 && used + part.chars().count() > columns {
            lines.push(String::new());
        }
        for ch in part.chars() {
            if lines.last().map_or(0, |line| line.chars().count()) >= columns {
                lines.push(String::new());
            }
            if let Some(line) = lines.last_mut() {
                line.push(ch);
            }
        }
    }
    lines
}

fn footer_row(width: f32, children: Vec<El>) -> El {
    let mut row_el = row()
        .key("frame.footer")
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .gap(SPACE_MD)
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

// ---- large paste -------------------------------------------------------------------

fn large_paste_overlay(state: &State, paste: &LargePaste, width: f32, height: f32) -> El {
    let panel_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let label = tr("overlay.paste.title");
    let (chars, lines) = state.large_paste_info();
    let body = tr_args(
        "a11y_i18n.plural.overlay.paste.body",
        &[("chars", Arg::Usize(chars)), ("lines", Arg::Usize(lines))],
    );
    let (body_el, body_h) = wrapped_lines(&body, FS_BODY, muted(), inner_w, LINE_H_BODY);
    let preview_lines = wrap_mono(&state.large_paste_preview(), FS_CAPTION, inner_w - 24.0);
    let preview_h = 96.0;
    let mut preview_col = col()
        .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
        .fill(t().surface)
        .border(over(t().border_raised, t().surface), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
        .gap(0.0)
        .clip();
    for line in preview_lines.iter().take(5) {
        preview_col = preview_col.child(
            El::mono(line.clone(), FS_CAPTION, muted())
                .size(Size::Fixed(inner_w - 24.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let note = tr("overlay.paste.note");
    let (note_el, note_h) = wrapped_lines(&note, FS_SMALL, dim(), inner_w, LINE_H_SMALL);
    let panel_h = 2.0 * PANEL_PAD + 2.0 + 24.0 + body_h + preview_h + note_h + BUTTON_H + 5.0 * 8.0;
    let focus = paste.focus;
    let panel = dialog_surface("paste.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_MD)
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
                    "paste.save",
                    &tr("overlay.paste.save"),
                    ButtonTone::Outline,
                    focus == 0,
                    |s: &mut State| s.large_paste_save_file(),
                ),
                spacer(),
                dialog_button(
                    state,
                    "paste.cancel",
                    &tr("overlay.action.cancel"),
                    ButtonTone::Outline,
                    focus == 1,
                    |s: &mut State| s.large_paste_cancel(),
                ),
                crate::view::widgets::frame::safe_start(dialog_button(
                    state,
                    "paste.insert",
                    &tr("overlay.paste.insert"),
                    ButtonTone::Primary,
                    focus == 2,
                    |s: &mut State| s.large_paste_insert(),
                )),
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

#[cfg(test)]
mod path_wrap_tests {
    use crate::view::theme::FS_CAPTION;
    #[test]
    fn a_path_breaks_after_separators_and_keeps_every_character() {
        let path = "/Users/dev/project/exports/session-transcript.md";
        let lines = super::wrap_path(path, FS_CAPTION, 150.0);
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.concat(), path);
        for line in &lines[..lines.len() - 1] {
            assert!(line.ends_with(['/', '-', '_']), "{lines:?}");
        }
    }
}
