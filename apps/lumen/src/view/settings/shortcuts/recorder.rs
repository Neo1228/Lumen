//! Key caps, the chord recorder and conflict actions.

use super::*;
use crate::view::theme::SPACE_XS;
use crate::view::theme::{FS_SMALL, ICON_SM};
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::theme::{LINE_H_SMALL, SPACE_SM};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_INNER};

pub(super) const CAP_H: f32 = CONTROL_INNER;

pub(super) const RECORDER_H: f32 = CONTROL;

pub(super) const CONTROL_GAP: f32 = SPACE_SM;

pub(super) const HINT_LINE_H: f32 = LINE_H_SMALL;

// ---- row ---------------------------------------------------------------------------------

pub(super) fn caps_width(parts: &[String]) -> f32 {
    parts
        .iter()
        .map(|label| (text_width_px(label, FS_SMALL, false).ceil() + 15.0).max(24.0))
        .sum::<f32>()
        + 4.0 * parts.len().saturating_sub(1) as f32
}

pub(super) fn caps(parts: &[String]) -> Vec<El> {
    parts
        .iter()
        .map(|label| key_cap(label, KeyStyle::shortcut_list(CAP_H)))
        .collect()
}

/// The clickable chord: key caps, or "Press keys..." while it records.
pub(super) fn recorder(
    state: &State,
    shortcut: &ShortcutRow,
    slot: usize,
    key: &str,
    recording: bool,
) -> El {
    let id = shortcut.id;
    let name = tr(shortcut.title);
    if recording {
        let label = tr("settings.press_keys");
        let width = text_width_px(&label, FS_SMALL, false) + 24.0;
        return crate::view::widgets::press::Pressable::new(
            key,
            fmt(
                "settings.press_shortcut_keys_for_name_escape_cancels",
                &[("name", &name)],
            ),
        )
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
        .center()
        .fill(t().selected)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .child(El::text(label.clone(), FS_SMALL, fg_text()).size(
            Size::Fixed(text_width_px(&label, FS_SMALL, false) + 1.0),
            Size::Fixed(LINE_H_SMALL),
        ));
    }
    let parts = &shortcut.parts[slot];
    let width = caps_width(parts) + 12.0;
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(
        key,
        fmt(
            "settings.change_shortcut_for_name_shortcut",
            &[("name", &name), ("shortcut", &shortcut.chords[slot])],
        ),
    )
    .rest(if hovered {
        t().selected
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
            .align(Align::Center)
            .justify(Justify::Center)
            .gap(SPACE_XS)
            .radius(RADIUS_MD)
            .children(caps(parts)),
        move |s: &mut State| s.start_shortcut_recording(id, slot),
    )
}

/// Pill with a short 11px text, optionally led by an icon.
pub(super) fn shortcut_pill(text: &str, icon: Option<&'static str>, color: Color) -> El {
    let text_w = crate::view::text::text_width_px_weight(
        text,
        FS_SMALL,
        lumen_framework::FontWeight::Medium,
    )
    .ceil();
    let icon_w = if icon.is_some() {
        ICON_SM + SPACE_XS
    } else {
        0.0
    };
    let mut chip = Chip::new(text)
        .tone(ChipTone::Custom(
            Color::TRANSPARENT,
            color,
            over(t().border, t().surface_raised),
        ))
        .width(text_w + icon_w + 29.0);
    if let Some(svg) = icon {
        chip = chip.icon(svg);
    }
    chip.view()
}

/// The per-row menu button; its list (edit, add, reset, disable, remove) opens under it.
pub(super) fn menu_button(state: &State, kp: &str, shortcut: &ShortcutRow) -> El {
    let id = shortcut.id;
    let key = select::trigger_key(kp, id);
    let open = state.settings_ui().open_select() == Some(id);
    let hovered = is_hovered(state, &key);
    let row_prefix = format!("{kp}settings.shortcut.{id}.");
    let focus_within = state
        .keyboard_focused_key()
        .is_some_and(|focused| focused.starts_with(&row_prefix));
    let lit = open || hovered || focus_within;
    let title = fmt(
        "settings.shortcuts_actions_for",
        &[("name", &tr(shortcut.title))],
    );
    if open {
        select::open_panel(state, kp, id, &title, 24.0, menu_entries(kp, shortcut));
    }
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(&key, &title, ELLIPSIS)
            .icon_size(ICON_MD)
            .ink(if lit { fg_text() } else { dim() })
            .fill(if lit {
                t().selected
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        move |s: &mut State| s.settings_toggle_select(id),
    )
}

pub(super) fn menu_entries(kp: &str, shortcut: &ShortcutRow) -> Vec<Entry> {
    let id = shortcut.id;
    let count = shortcut.chords.len();
    let mut entries: Vec<Entry> = Vec::new();
    let mut add = |slug: String, label: String, action: Arc<dyn Fn(&mut State) + Send + Sync>| {
        entries.push(Entry {
            key: format!("{kp}settings.shortcut.{id}.menu.{slug}"),
            label,
            selected: false,
            action,
        });
    };
    for (slot, chord) in shortcut.chords.iter().enumerate() {
        let label = if count > 1 {
            fmt("settings.shortcuts_edit_chord", &[("chord", chord)])
        } else {
            tr("settings.shortcuts_edit_shortcut")
        };
        add(
            format!("edit.{slot}"),
            label,
            Arc::new(move |s: &mut State| s.start_shortcut_recording(id, slot)),
        );
    }
    add(
        "add".to_owned(),
        if count == 0 {
            tr("settings.shortcuts_add_shortcut")
        } else {
            tr("settings.shortcuts_add_another_shortcut")
        },
        Arc::new(move |s: &mut State| s.start_shortcut_recording(id, count)),
    );
    if shortcut.modified {
        add(
            "reset".to_owned(),
            tr("settings.shortcuts_reset_to_default"),
            Arc::new(move |s: &mut State| s.reset_shortcut(id)),
        );
    }
    if count > 0 {
        add(
            "disable".to_owned(),
            tr("settings.shortcuts_disable_shortcut"),
            Arc::new(move |s: &mut State| s.disable_shortcut(id)),
        );
    } else if shortcut.restorable {
        add(
            "enable".to_owned(),
            tr("settings.shortcuts_enable_shortcut"),
            Arc::new(move |s: &mut State| s.enable_shortcut(id)),
        );
    }
    if count > 1 {
        for (slot, chord) in shortcut.chords.iter().enumerate() {
            add(
                format!("remove.{slot}"),
                fmt("settings.shortcuts_remove_chord", &[("chord", chord)]),
                Arc::new(move |s: &mut State| s.remove_shortcut(id, slot)),
            );
        }
    }
    entries
}

/// Splits `controls` into lines no wider than `max_w`; a control wider than that gets its own.
pub(super) fn wrap_controls(controls: Vec<El>, max_w: f32) -> Vec<Vec<El>> {
    let mut lines: Vec<Vec<El>> = Vec::new();
    let mut line_w = 0.0_f32;
    for el in controls {
        let width = fixed_w(&el);
        match lines.last_mut() {
            Some(line) if line_w + CONTROL_GAP + width <= max_w => {
                line_w += CONTROL_GAP + width;
                line.push(el);
            }
            _ => {
                line_w = width;
                lines.push(vec![el]);
            }
        }
    }
    lines
}

/// Right-aligned chord controls, wrapped to `width`. Returns the block and its height.
pub(super) fn controls_block(controls: Vec<El>, width: f32) -> (El, f32) {
    let lines = wrap_controls(controls, width);
    let height =
        lines.len().max(1) as f32 * RECORDER_H + lines.len().saturating_sub(1) as f32 * CONTROL_GAP;
    let mut block = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(CONTROL_GAP);
    for line in lines {
        block = block.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
                .gap(CONTROL_GAP)
                .align(Align::Center)
                .justify(Justify::End)
                .children(line),
        );
    }
    (block, height)
}

/// Text of the line under a row: the conflict prompt, an error, the recorder hint or a clash note.
pub(super) fn hint_text(shortcut: &ShortcutRow) -> Option<(String, Color)> {
    if let Some(pending) = &shortcut.pending {
        return Some((
            fmt(
                "settings.shortcuts_chord_used",
                &[("chord", &pending.chord), ("other", &tr(pending.other))],
            ),
            red(),
        ));
    }
    if shortcut.needs_modifier {
        let mods = if cfg!(target_os = "macos") {
            "\u{2318}, \u{2325}, \u{21e7}"
        } else {
            "Ctrl, Alt, Shift"
        };
        return Some((
            crate::view::i18n::tr_args(
                "a11y_i18n.josa.shortcuts_needs_modifier",
                &[("mods", lumen_i18n::Arg::Str(mods))],
            ),
            red(),
        ));
    }
    if let Some(error) = &shortcut.error {
        let message = translate_error(error);
        if shortcut.recording.is_some() {
            return Some((
                format!(
                    "{} {}",
                    message,
                    tr("fixup.settings.shortcuts_recording_retry")
                ),
                red(),
            ));
        }
        return Some((message, red()));
    }
    if shortcut.recording.is_some() {
        let mods = if cfg!(target_os = "macos") {
            "\u{21e7}\u{21e7}"
        } else {
            "Shift Shift" // i18n-ignore
        };
        return Some((
            crate::view::i18n::tr_args(
                "fixup.settings.shortcuts_recording_hint",
                &[("mods", lumen_i18n::Arg::Str(mods))],
            ),
            muted(),
        ));
    }
    if shortcut.conflict && !shortcut.clashes.is_empty() {
        let names = shortcut
            .clashes
            .iter()
            .map(|title| tr(title))
            .collect::<Vec<_>>()
            .join(", ");
        return Some((
            fmt("settings.shortcuts_shares_chord", &[("names", &names)]),
            red(),
        ));
    }
    None
}

/// The keymap's English refusal ("X is already used by Y") in the page language.
pub(super) fn translate_error(error: &str) -> String {
    if let Some((chord, other)) = error.split_once(" is already used by ") {
        return fmt(
            "settings.shortcuts_chord_used",
            &[("chord", chord), ("other", &tr(other))],
        );
    }
    tr(error)
}

/// The Swap, Reassign and Cancel buttons of a pending conflict.
pub(super) fn conflict_buttons(
    state: &State,
    kp: &str,
    id: &str,
    pending: &ShortcutConflict,
) -> El {
    let mut buttons: Vec<El> = Vec::new();
    let mut add = |label: String, slug: &str, press: Arc<dyn Fn(&mut State) + Send + Sync>| {
        let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
        buttons.push(
            small_button(
                state,
                &label,
                &format!("{kp}settings.shortcut.{id}.{slug}"),
                width,
            )
            .on_press(move |s: &mut State| press(s)),
        );
    };
    if pending.can_swap {
        add(
            tr("settings.shortcuts_swap"),
            "swap",
            Arc::new(|s: &mut State| s.resolve_shortcut_conflict(true)),
        );
    }
    add(
        tr("settings.shortcuts_reassign"),
        "reassign",
        Arc::new(|s: &mut State| s.resolve_shortcut_conflict(false)),
    );
    add(
        tr("common.cancel"),
        "dismiss",
        Arc::new(|s: &mut State| s.cancel_shortcut_recording()),
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .gap(CONTROL_GAP)
        .align(Align::Center)
        .children(buttons)
}
