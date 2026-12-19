//! Shortcuts pane of the Settings page: every keymap action with its chords as key caps, click
//! a chord to record a new one, reset, add and remove. Layout: title left, chord recorder right,
//! hint line under the title while recording.

use crate::state::i18n::Arg;
use crate::state::{SettingsField, ShortcutGroup, ShortcutRow};
use crate::theme_tokens::mix;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{outline_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, controls_width, fixed_w, settings_control_row, settings_group_marker,
};
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{FS_SMALL, RADIUS_MD, RADIUS_XS, dim, fg_body, muted, over, red};
use crate::view::widgets::{is_hovered, segment_group, segment_group_natural_width, small_button};

/// Height of a shortcut row.
const ROW_H: f32 = 48.0;
const CAP_H: f32 = 20.0;
const RECORDER_H: f32 = 28.0;

/// Whether `shortcut` passes the pane's filter chip and typed query.
fn matches_filter(shortcut: &ShortcutRow, filter: usize, query: &str) -> bool {
    let chip = match filter {
        1 => shortcut.modified,
        2 => shortcut.chords.is_empty(),
        3 => shortcut.conflict,
        _ => true,
    };
    if !chip {
        return false;
    }
    let haystack = format!("{} {}", shortcut.title, shortcut.chords.join(" ")).to_lowercase();
    query
        .split_whitespace()
        .all(|term| haystack.contains(&term.to_lowercase()))
}

pub(in crate::view) fn shortcuts_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let groups = state.shortcut_groups();
    let ui = state.settings_ui();
    let (filter, query) = (ui.shortcut_filter(), ui.text(SettingsField::ShortcutSearch));
    let all: Vec<&ShortcutRow> = groups.iter().flat_map(|group| group.rows.iter()).collect();
    let counts = [
        all.len(),
        all.iter().filter(|row| row.modified).count(),
        all.iter().filter(|row| row.chords.is_empty()).count(),
        all.iter().filter(|row| row.conflict).count(),
    ];
    let mut out = vec![settings_group_marker("settings.keyboard_shortcuts")];
    out.push(file_row(state, content_w, key_prefix));
    for problem in state.shortcut_diagnostics() {
        out.push(problem_row(problem, content_w));
    }
    out.push(filter_row(state, content_w, key_prefix, filter, counts));
    let mut shown = 0;
    for ShortcutGroup { title, rows } in &groups {
        let rows: Vec<&ShortcutRow> = rows
            .iter()
            .filter(|shortcut| matches_filter(shortcut, filter, query))
            .collect();
        if rows.is_empty() {
            continue;
        }
        out.push(settings_group_marker(title));
        for shortcut in rows {
            shown += 1;
            out.push(shortcut_row(state, shortcut, content_w, key_prefix));
        }
    }
    if shown == 0 {
        out.push(
            El::text(tr("settings.shortcuts_no_match"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(ROW_H)),
        );
    }
    out
}

/// The find box and the filter chips (All, Modified, Unassigned, Conflicts with their counts).
fn filter_row(
    state: &State,
    content_w: f32,
    key_prefix: &str,
    filter: usize,
    counts: [usize; 4],
) -> El {
    let names = [
        tr("settings.shortcuts_filter_all"),
        tr("settings.shortcuts_filter_modified"),
        tr("settings.shortcuts_filter_unassigned"),
        tr("settings.shortcuts_filter_conflicts"),
    ];
    let mut labels: Vec<String> = names
        .iter()
        .zip(counts)
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    let keys = [
        "settings.shortcuts.filter.all",
        "settings.shortcuts.filter.modified",
        "settings.shortcuts.filter.unassigned",
        "settings.shortcuts.filter.conflicts",
    ];
    let mut options: Vec<(&str, &str, bool, usize)> = (0..4)
        .map(|index| (labels[index].as_str(), keys[index], filter == index, index))
        .collect();
    let mut chips_w = segment_group_natural_width(&options, true);
    if chips_w > content_w {
        // Too narrow for the counts: the names alone still say which chip is which.
        labels = names.to_vec();
        options = (0..4)
            .map(|index| (labels[index].as_str(), keys[index], filter == index, index))
            .collect();
        chips_w = segment_group_natural_width(&options, true).min(content_w);
    }
    let stacked = content_w < chips_w + 16.0 + 160.0;
    let search_w = if stacked {
        content_w.min(320.0)
    } else {
        (content_w - chips_w - 16.0).clamp(120.0, 320.0)
    };
    let chips = segment_group(
        state,
        &tr("settings.shortcuts_filter_label"),
        &options,
        chips_w,
        key_prefix,
        true,
        State::set_shortcut_filter,
    );
    let field = text_field(
        state,
        key_prefix,
        SettingsField::ShortcutSearch,
        "settings.shortcuts_find",
        search_w,
    );
    if stacked {
        return col()
            .size(Size::Grow(1.0), Size::Fixed(32.0 + 8.0 + 28.0 + 24.0))
            .justify(Justify::Center)
            .gap(8.0)
            .child(field)
            .child(chips);
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(56.0))
        .align(Align::Center)
        .gap(16.0)
        .child(field)
        .child(chips)
}

/// The header row: where the bindings live, plus Reload and Reset all.
fn file_row(state: &State, content_w: f32, key_prefix: &str) -> El {
    let reset_w = 84.0;
    let reload_w = 72.0;
    let description = tr_args(
        "settings.click_a_shortcut_to_rebind_it_or_edit_file_directly",
        &[("file", Arg::Str(&state.shortcuts_file()))],
    );
    let buttons = row()
        .gap(8.0)
        .align(Align::Center)
        .size(Size::Fixed(reload_w + reset_w + 8.0), Size::Fixed(32.0))
        .child(
            outline_button(
                state,
                &tr("settings.reload"),
                &format!("{key_prefix}settings.shortcuts.reload"),
                reload_w,
            )
            .label(tr("settings.reload_shortcuts_from_file"))
            .on_press(|s: &mut State| s.reload_shortcuts()),
        )
        .child(
            outline_button(
                state,
                &tr("settings.reset_all"),
                &format!("{key_prefix}settings.shortcuts.reset_all"),
                reset_w,
            )
            .label(tr("settings.reset_all_shortcuts_to_defaults"))
            .on_press(|s: &mut State| s.reset_all_shortcuts()),
        );
    let cols = SettingsCols {
        small: false,
        stacked: false,
        content_w,
        label_w: 0.0,
    };
    settings_control_row(
        cols,
        &tr("settings.customize_shortcuts"),
        &description,
        buttons,
        reload_w + reset_w + 8.0,
        32.0,
    )
}

fn problem_row(problem: &str, content_w: f32) -> El {
    let lines = wrap_to_width(problem, FS_SMALL, (content_w - 8.0).max(120.0), false);
    let height = lines.len() as f32 * 16.0 + 16.0;
    let mut out = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center);
    for line in lines {
        out = out.child(El::text(line, FS_SMALL, red()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    out
}

/// One key cap (`ShortcutKeyCombo`: `min-w-6 rounded border border-border/80 bg-secondary/70
/// px-1.5 py-0.5 text-xs font-medium text-muted-foreground`).
fn keycap(label: &str) -> El {
    let text_w = text_width_px(label, FS_SMALL, false).ceil() + 1.0;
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
        .map(|label| (text_width_px(label, FS_SMALL, false).ceil() + 15.0).max(24.0))
        .sum::<f32>()
        + 4.0 * parts.len().saturating_sub(1) as f32
}

fn caps(parts: &[String]) -> Vec<El> {
    parts.iter().map(|label| keycap(label)).collect()
}

/// Width of a small text button: label plus 12px padding each side.
fn small_button_width(label: &str) -> f32 {
    (text_width_px(label, FS_SMALL, false).ceil() + 24.0).max(46.0)
}

/// The clickable chord: key caps, or "Press keys..." while it records. Its width is fixed and
/// measured from its own labels, so the row reads it back instead of repeating the sum.
fn recorder(state: &State, shortcut: &ShortcutRow, slot: usize, key: &str, recording: bool) -> El {
    let id = shortcut.id;
    let name = shortcut.title;
    if recording {
        let label = tr("settings.press_keys");
        let width = text_width_px(&label, FS_SMALL, false) + 24.0;
        return row()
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
                Size::Fixed(text_width_px(&label, FS_SMALL, false) + 1.0),
                Size::Fixed(16.0),
            ));
    }
    let parts = &shortcut.parts[slot];
    let width = caps_width(parts) + 12.0;
    let hovered = is_hovered(state, key);
    row()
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
        .on_press(move |s: &mut State| s.start_shortcut_recording(id, slot))
}

/// Gap between a row's controls, and between the title and the first control.
const CONTROL_GAP: f32 = 6.0;

/// Splits `controls` into lines no wider than `max_w`, filling each line from the left. A control
/// wider than `max_w` still gets a line of its own (it cannot shrink).
fn wrap_controls(controls: Vec<El>, max_w: f32) -> Vec<Vec<El>> {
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

/// Height of `lines` stacked controls lines.
fn controls_block_height(lines: usize) -> f32 {
    lines as f32 * RECORDER_H + lines.saturating_sub(1) as f32 * CONTROL_GAP
}

/// The controls under the title, wrapped to `content_w`: one row when they fit, else a column of
/// rows. Returns the block and its height.
fn stacked_controls(controls: Vec<El>, content_w: f32) -> (El, f32) {
    let lines = wrap_controls(controls, content_w);
    let height = controls_block_height(lines.len());
    let line_row = |children: Vec<El>| {
        row()
            .size(Size::Fixed(content_w), Size::Fixed(RECORDER_H))
            .gap(CONTROL_GAP)
            .align(Align::Center)
            .children(children)
    };
    let mut lines = lines;
    if lines.len() == 1 {
        return (line_row(lines.remove(0)), height);
    }
    let block = col()
        .size(Size::Fixed(content_w), Size::Fixed(height))
        .gap(CONTROL_GAP)
        .children(lines.into_iter().map(line_row));
    (block, height)
}

pub(in crate::view) fn shortcut_row(
    state: &State,
    shortcut: &ShortcutRow,
    content_w: f32,
    key_prefix: &str,
) -> El {
    let id = shortcut.id;
    let slug = |part: &str| format!("{key_prefix}settings.shortcut.{id}.{part}");
    let mut controls: Vec<El> = Vec::new();
    let editing = shortcut.recording;
    let count = shortcut.chords.len();
    if shortcut.fixed {
        for parts in &shortcut.parts {
            controls.push(
                row()
                    .size(Size::Fixed(caps_width(parts)), Size::Fixed(CAP_H))
                    .gap(4.0)
                    .align(Align::Center)
                    .children(caps(parts)),
            );
        }
    } else {
        for slot in 0..count {
            let recording = editing == Some(slot);
            controls.push(recorder(
                state,
                shortcut,
                slot,
                &slug(&slot.to_string()),
                recording,
            ));
            // Several chords: each can be dropped without opening the recorder.
            if count > 1 && editing.is_none() {
                controls.push(
                    small_button(state, "\u{d7}", &slug(&format!("drop.{slot}")), 24.0)
                        .label(tr_args(
                            "settings.remove_this_shortcut_of_name",
                            &[("name", Arg::Str(shortcut.title))],
                        ))
                        .on_press(move |s: &mut State| s.remove_shortcut(id, slot)),
                );
            }
        }
        match editing {
            Some(slot) if slot >= count => {
                controls.push(recorder(state, shortcut, slot, &slug("new"), true));
            }
            None if count == 0 => {
                let label = if shortcut.modified {
                    "settings.disabled_2"
                } else {
                    "settings.unassigned"
                };
                let width = text_width_px(label, FS_SMALL, false) + 1.0;
                controls.push(
                    El::text(label, FS_SMALL, dim()).size(Size::Fixed(width), Size::Fixed(16.0)),
                );
            }
            _ => {}
        }
        if editing.is_some() {
            controls.push(
                small_button(state, &tr("settings.cancel"), &slug("cancel"), 52.0)
                    .label(tr_args(
                        "settings.cancel_recording_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(|s: &mut State| s.cancel_shortcut_recording()),
            );
            if let Some(slot) = editing.filter(|slot| *slot < count) {
                controls.push(
                    small_button(state, &tr("settings.remove"), &slug("remove"), 58.0)
                        .label(tr_args(
                            "settings.remove_this_shortcut_of_name",
                            &[("name", Arg::Str(shortcut.title))],
                        ))
                        .on_press(move |s: &mut State| s.remove_shortcut(id, slot)),
                );
            }
        } else {
            controls.push(
                small_button(state, "+", &slug("add"), 24.0)
                    .label(tr_args(
                        "settings.add_shortcut_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(move |s: &mut State| s.start_shortcut_recording(id, count)),
            );
        }
        if editing.is_none() && count > 0 {
            let label = tr("settings.shortcuts_disable");
            let width = small_button_width(&label);
            controls.push(
                small_button(state, &label, &slug("disable"), width)
                    .label(format!("{} {}", label, shortcut.title))
                    .on_press(move |s: &mut State| s.disable_shortcut(id)),
            );
        } else if editing.is_none() && count == 0 && shortcut.restorable {
            let label = tr("settings.shortcuts_enable");
            let width = small_button_width(&label);
            controls.push(
                small_button(state, &label, &slug("enable"), width)
                    .label(format!("{} {}", label, shortcut.title))
                    .on_press(move |s: &mut State| s.enable_shortcut(id)),
            );
        }
        if shortcut.modified {
            controls.push(
                small_button(state, &tr("settings.reset"), &slug("reset"), 46.0)
                    .label(tr_args(
                        "settings.reset_shortcut_for_name",
                        &[("name", Arg::Str(shortcut.title))],
                    ))
                    .on_press(move |s: &mut State| s.reset_shortcut(id)),
            );
        }
    }
    // The controls' width is read back from the elements themselves, whatever labels the key
    // caps carry (glyphs on macOS, words such as "Ctrl" and "Shift" elsewhere).
    // The title wraps; when the chords leave it less than 140px they drop under it instead.
    let controls_w = controls_width(&controls) + CONTROL_GAP;
    let title_w = (content_w - controls_w - 12.0).max(80.0);
    let stacked = title_w < 140.0;
    let lines = wrap_to_width(
        shortcut.title,
        TITLE_FS_PX,
        if stacked { content_w } else { title_w },
        false,
    );
    let title_h = lines.len() as f32 * TITLE_LINE_H_PX;
    let mut title = col()
        .size(
            if stacked {
                Size::Fixed(content_w)
            } else {
                Size::Grow(1.0)
            },
            Size::Fixed(title_h),
        )
        .justify(Justify::Center);
    for text in lines {
        title = title.child(
            El::text(text, TITLE_FS_PX, fg_body())
                .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
        );
    }
    let line = if stacked {
        // Controls that outgrow the pane wrap onto further lines instead of running past its edge.
        let (block, controls_h) = stacked_controls(controls, content_w);
        col()
            .size(
                Size::Grow(1.0),
                Size::Fixed(title_h + 8.0 + controls_h + 16.0),
            )
            .justify(Justify::Center)
            .gap(8.0)
            .child(title)
            .child(block)
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H.max(title_h + 16.0)))
            .align(Align::Center)
            .gap(CONTROL_GAP)
            .child(title)
            .children(controls)
    };
    let line_h = match line.style.height {
        Size::Fixed(h) => h,
        _ => ROW_H,
    };
    let hint = match (&shortcut.error, editing) {
        (Some(error), _) => Some((error.clone(), red())),
        (None, Some(_)) => Some((tr("settings.press_the_new_shortcut_esc_cancels"), muted())),
        (None, None) if shortcut.conflict => Some((tr("settings.shortcuts_conflict_note"), red())),
        _ => None,
    };
    let Some((text, color)) = hint else {
        return line;
    };
    let hint_lines = wrap_to_width(&text, FS_SMALL, (content_w - 8.0).max(80.0), false);
    let hint_h = hint_lines.len() as f32 * 16.0 + 4.0;
    let mut hint_col = col().size(Size::Grow(1.0), Size::Fixed(hint_h - 4.0));
    for hint_line in hint_lines {
        hint_col = hint_col
            .child(El::text(hint_line, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    col()
        .key(slug("row"))
        .size(Size::Grow(1.0), Size::Fixed(line_h + hint_h))
        .child(line)
        .child(hint_col)
        .gap(0.0)
}
