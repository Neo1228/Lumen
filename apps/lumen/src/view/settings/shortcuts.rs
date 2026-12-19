//! Shortcuts pane of the Settings page: every keymap action with its chords as key caps, click
//! a chord to record a new one, reset, add and remove. Layout: title left, chord recorder right,
//! hint line under the title while recording.

use crate::state::i18n::Arg;
use crate::state::{ShortcutGroup, ShortcutRow};
use crate::theme_tokens::mix;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    LABEL_H_COMFORTABLE_PX, ROW_H_COMFORTABLE_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::{settings_group_marker, settings_label_col};
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    FS_CAPTION, FS_LABEL, FS_SMALL, RADIUS_MD, RADIUS_XS, dim, fg_body, muted, over, red,
};
use crate::view::widgets::{is_hovered, small_button};

/// Height of a shortcut row; one with a hint line under the title adds [`HINT_H`].
const ROW_H: f32 = 44.0;
const HINT_H: f32 = 18.0;
const CAP_H: f32 = 20.0;
const RECORDER_H: f32 = 26.0;

pub(in crate::view) fn shortcuts_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let mut out = vec![settings_group_marker("settings.keyboard_shortcuts")];
    out.push(file_row(state, content_w, key_prefix));
    for problem in state.shortcut_diagnostics() {
        out.push(problem_row(problem, content_w));
    }
    for ShortcutGroup { title, rows } in state.shortcut_groups() {
        out.push(settings_group_marker(title));
        for shortcut in rows {
            out.push(shortcut_row(state, &shortcut, content_w, key_prefix));
        }
    }
    out
}

/// The header row: where the bindings live, plus Reload and Reset all.
fn file_row(state: &State, content_w: f32, key_prefix: &str) -> El {
    let reset_w = 68.0;
    let reload_w = 56.0;
    let desc_w = (content_w - reset_w - reload_w - 16.0 - 16.0).max(120.0);
    let description = tr_args(
        "settings.click_a_shortcut_to_rebind_it_or_edit_file_directly",
        &[("file", Arg::Str(&state.shortcuts_file()))],
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H_COMFORTABLE_PX))
        .align(Align::Center)
        .gap(8.0)
        .child(settings_label_col(
            "settings.customize_shortcuts",
            fit_text(&description, FS_LABEL, desc_w, false),
            LABEL_H_COMFORTABLE_PX,
            4.0,
        ))
        .child(
            small_button(
                state,
                &tr("settings.reload"),
                &format!("{key_prefix}settings.shortcuts.reload"),
                reload_w,
            )
            .label(tr("settings.reload_shortcuts_from_file"))
            .on_press(|s: &mut State| s.reload_shortcuts()),
        )
        .child(
            small_button(
                state,
                &tr("settings.reset_all"),
                &format!("{key_prefix}settings.shortcuts.reset_all"),
                reset_w,
            )
            .label(tr("settings.reset_all_shortcuts_to_defaults"))
            .on_press(|s: &mut State| s.reset_all_shortcuts()),
        )
}

fn problem_row(problem: &str, content_w: f32) -> El {
    El::text(
        fit_text(problem, FS_LABEL, (content_w - 8.0).max(120.0), false),
        FS_LABEL,
        red(),
    )
    .size(Size::Grow(1.0), Size::Fixed(32.0))
}

/// One key cap (`ShortcutKeyCombo`: `min-w-6 rounded border border-border/80 bg-secondary/70
/// px-1.5 py-0.5 text-xs font-medium text-muted-foreground`).
fn keycap(label: &str) -> El {
    let text_w = text_width(label, FS_SMALL, false) + 1.0;
    let width = (text_w + 12.0 + 2.0).max(24.0);
    let card = t().card;
    row()
        .size(Size::Fixed(width), Size::Fixed(CAP_H))
        .center()
        .fill(mix(t().secondary, card, 70.0))
        .border(over(t().border, card), 1.0)
        .radius(RADIUS_XS)
        .child(
            El::text(label, FS_SMALL, muted())
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
        )
}

fn caps_width(parts: &[String]) -> f32 {
    parts
        .iter()
        .map(|label| (text_width(label, FS_SMALL, false) + 15.0).max(24.0))
        .sum::<f32>()
        + 4.0 * parts.len().saturating_sub(1) as f32
}

fn caps(parts: &[String]) -> Vec<El> {
    parts.iter().map(|label| keycap(label)).collect()
}

/// The clickable chord: key caps, or "Press keys..." while it records.
fn recorder(
    state: &State,
    shortcut: &ShortcutRow,
    slot: usize,
    key: &str,
    recording: bool,
) -> (El, f32) {
    let id = shortcut.id;
    let name = shortcut.title;
    if recording {
        let label = tr("settings.press_keys");
        let width = text_width(&label, FS_SMALL, false) + 24.0;
        let el = row()
            .button(
                key,
                tr_args(
                    "settings.press_shortcut_keys_for_name_escape_cancels",
                    &[("name", Arg::Str(name))],
                ),
            )
            .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
            .center()
            .fill(t().accent)
            .border(t().ring, 1.0)
            .radius(RADIUS_MD)
            .child(El::text(label.clone(), FS_SMALL, muted()).size(
                Size::Fixed(text_width(&label, FS_SMALL, false) + 1.0),
                Size::Fixed(16.0),
            ));
        return (el, width);
    }
    let parts = &shortcut.parts[slot];
    let width = caps_width(parts) + 12.0;
    let hovered = is_hovered(state, key);
    let el = row()
        .button(
            key,
            tr_args(
                "settings.change_shortcut_for_name_shortcut",
                &[
                    ("name", Arg::Str(name)),
                    ("shortcut", Arg::Str(&shortcut.chords[slot])),
                ],
            ),
        )
        .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(4.0)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .children(caps(parts))
        .on_press(move |s: &mut State| s.start_shortcut_recording(id, slot));
    (el, width)
}

fn shortcut_row(state: &State, shortcut: &ShortcutRow, content_w: f32, key_prefix: &str) -> El {
    let id = shortcut.id;
    let slug = |part: &str| format!("{key_prefix}settings.shortcut.{id}.{part}");
    let mut controls: Vec<El> = Vec::new();
    let mut controls_w = 0.0_f32;
    let mut push = |el: El, width: f32, controls: &mut Vec<El>| {
        controls_w += width + 6.0;
        controls.push(el);
    };
    let editing = shortcut.recording;
    let count = shortcut.chords.len();
    if shortcut.fixed {
        for parts in &shortcut.parts {
            let width = caps_width(parts);
            let el = row()
                .size(Size::Fixed(width), Size::Fixed(CAP_H))
                .gap(4.0)
                .align(Align::Center)
                .children(caps(parts));
            push(el, width, &mut controls);
        }
    } else {
        for slot in 0..count {
            let recording = editing == Some(slot);
            let (el, width) = recorder(state, shortcut, slot, &slug(&slot.to_string()), recording);
            push(el, width, &mut controls);
        }
        match editing {
            Some(slot) if slot >= count => {
                let (el, width) = recorder(state, shortcut, slot, &slug("new"), true);
                push(el, width, &mut controls);
            }
            None if count == 0 => {
                let label = if shortcut.modified {
                    "settings.disabled_2"
                } else {
                    "settings.unassigned"
                };
                let width = text_width(label, FS_SMALL, false) + 1.0;
                push(
                    El::text(label, FS_SMALL, dim()).size(Size::Fixed(width), Size::Fixed(16.0)),
                    width,
                    &mut controls,
                );
            }
            _ => {}
        }
        if editing.is_some() {
            push(
                small_button(state, &tr("settings.cancel"), &slug("cancel"), 52.0)
                    .label(tr_args(
                        "settings.cancel_recording_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(|s: &mut State| s.cancel_shortcut_recording()),
                52.0,
                &mut controls,
            );
            if let Some(slot) = editing.filter(|slot| *slot < count) {
                push(
                    small_button(state, &tr("settings.remove"), &slug("remove"), 58.0)
                        .label(tr_args(
                            "settings.remove_this_shortcut_of_name",
                            &[("name", Arg::Str(shortcut.title))],
                        ))
                        .on_press(move |s: &mut State| s.remove_shortcut(id, slot)),
                    58.0,
                    &mut controls,
                );
            }
        } else {
            push(
                small_button(state, "+", &slug("add"), 24.0)
                    .label(tr_args(
                        "settings.add_shortcut_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(move |s: &mut State| s.start_shortcut_recording(id, count)),
                24.0,
                &mut controls,
            );
        }
        if shortcut.modified {
            push(
                small_button(state, &tr("settings.reset"), &slug("reset"), 46.0)
                    .label(tr_args(
                        "settings.reset_shortcut_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(move |s: &mut State| s.reset_shortcut(id)),
                46.0,
                &mut controls,
            );
        }
    }
    let title_w = (content_w - controls_w - 12.0).max(80.0);
    let title = El::text(
        fit_text(shortcut.title, TITLE_FS_PX, title_w, false),
        TITLE_FS_PX,
        fg_body(),
    )
    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX));
    let line = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(6.0)
        .child(title)
        .children(controls);
    let hint = match (&shortcut.error, editing) {
        (Some(error), _) => Some((error.clone(), red())),
        (None, Some(_)) => Some((tr("settings.press_the_new_shortcut_esc_cancels"), muted())),
        _ => None,
    };
    let Some((text, color)) = hint else {
        return line;
    };
    col()
        .key(slug("row"))
        .size(Size::Grow(1.0), Size::Fixed(ROW_H + HINT_H))
        .child(line)
        .child(
            El::text(
                fit_text(&text, FS_CAPTION, (content_w - 8.0).max(80.0), false),
                FS_CAPTION,
                color,
            )
            .size(Size::Grow(1.0), Size::Fixed(HINT_H - 4.0)),
        )
        .gap(0.0)
}
