//! Rows of each picker kind and the window of rows that fits the panel.

use crate::icons::{self, AppIcon};
use crate::state::PickerKind;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::pickers::picker_empty;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_TINY, PICKER_ROW_H, RADIUS_MD, dim, fg_text, muted, yellow,
};
use crate::view::widgets::{choice_row, fixed_label, fixed_label_medium, spacer};
use lumen_provider::{Effort, HarnessMode, ModelSpec};
/// First visible row so the selection stays centred once the list scrolls.
fn picker_window_start(state: &State, len: usize, max_rows: usize) -> usize {
    state
        .picker()
        .index
        .saturating_sub(max_rows / 2)
        .min(len.saturating_sub(max_rows))
}

pub(super) fn picker_items(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    match state.picker().kind {
        PickerKind::Models => model_rows(state, inner_w, max_rows),
        PickerKind::Modes => mode_rows(state, inner_w, max_rows),
        PickerKind::Efforts => effort_rows(state, inner_w, max_rows),
        PickerKind::Commands => command_rows(state, inner_w, max_rows),
        PickerKind::Quick => quick_rows(state, inner_w, max_rows),
        PickerKind::Jump => jump_rows(state, inner_w, max_rows),
        PickerKind::Context => super::context::context_rows(state, inner_w, max_rows),
        PickerKind::None => (Vec::new(), 0),
    }
}

fn model_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let models = state.filtered_models();
    let count = models.len();
    if count == 0 {
        return (vec![picker_empty(&tr("picker.empty.models"), inner_w)], 0);
    }
    let start = picker_window_start(state, count, max_rows);
    let items = models
        .iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, model)| {
            let index = start + offset;
            model_row(state, model, index == state.picker().index, inner_w)
        })
        .collect();
    (items, count)
}

fn mode_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let modes = [HarnessMode::Plan, HarnessMode::Build, HarnessMode::Full];
    let count = modes.len();
    let start = picker_window_start(state, count, max_rows);
    let items = modes
        .into_iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, mode)| {
            let index = start + offset;
            choice_row(
                state.settings().mode == mode,
                index == state.picker().index,
                mode.label(),
                "",
                format!("mode.{mode:?}"),
                inner_w,
                move |s: &mut State| s.select_mode(mode),
            )
        })
        .collect();
    (items, count)
}

fn effort_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let efforts = state
        .selected_model()
        .map_or(Effort::ALL.as_slice(), |m| m.efforts.as_slice());
    let count = efforts.len();
    let start = picker_window_start(state, count, max_rows);
    let items = efforts
        .iter()
        .copied()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, effort)| {
            let index = start + offset;
            choice_row(
                state.settings().effort == effort,
                index == state.picker().index,
                effort.label(),
                "",
                format!("effort.{effort:?}"),
                inner_w,
                move |s: &mut State| s.select_effort(effort),
            )
        })
        .collect();
    (items, count)
}

fn command_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let commands = state.filtered_palette_commands();
    let count = commands.len();
    if count == 0 {
        return (vec![picker_empty(&tr("picker.empty.commands"), inner_w)], 0);
    }
    let start = picker_window_start(state, count, max_rows);
    let items = commands
        .iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, command)| {
            let index = start + offset;
            let shortcut = state.palette_shortcut(command);
            let id = command.id;
            choice_row(
                false,
                index == state.picker().index,
                command.label,
                &shortcut,
                format!("cmd.{id}"),
                inner_w,
                move |s: &mut State| s.execute_palette_command(id),
            )
        })
        .collect();
    (items, count)
}

fn quick_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let count = state.picker().quick_results.len();
    if count == 0 {
        return (
            vec![picker_empty(
                &if state.quick_indexing() {
                    tr("picker.empty.loading")
                } else {
                    tr("picker.empty.files")
                },
                inner_w,
            )],
            0,
        );
    }
    let start = picker_window_start(state, count, max_rows);
    let items = state
        .picker()
        .quick_results
        .iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, path)| {
            let index = start + offset;
            let file_name = path.rsplit('/').next().unwrap_or(path);
            let parent = path
                .strip_suffix(file_name)
                .map(|prefix| prefix.trim_end_matches('/'))
                .unwrap_or("");
            // Filename first, directory inline after it (`QuickOpen.tsx:320-336`).
            let label_budget = (inner_w - 24.0 - 14.0 - 16.0).max(40.0);
            let label = fit_text(file_name, FS_BODY, label_budget, false);
            let name_w = text_width(&label, FS_BODY, false);
            let detail_budget = (label_budget - name_w - 8.0).max(0.0);
            let detail = if parent.is_empty() || detail_budget < 24.0 {
                String::new()
            } else {
                fit_text(parent, FS_BODY, detail_budget, false)
            };
            let file_icon = match path.rsplit_once('.').map(|(_, ext)| ext) {
                Some("md" | "txt" | "json" | "toml" | "yaml" | "yml" | "lock") => AppIcon::FileText,
                Some(_) => AppIcon::FileCode,
                None => AppIcon::File,
            };
            picker_option_row(
                format!("quick.{index}"),
                path.clone(),
                index,
                index == state.picker().index,
                file_icon,
                (&label, &detail),
                true,
            )
        })
        .collect();
    (items, count)
}

fn jump_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let count = state.picker().jump_results.len();
    if count == 0 {
        return (vec![picker_empty(&tr("picker.empty.jump"), inner_w)], 0);
    }
    let start = picker_window_start(state, count, max_rows);
    let items = state
        .picker()
        .jump_results
        .iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, entry)| {
            let index = start + offset;
            let kind_icon = if entry.target_is_session() {
                AppIcon::MessageSquare
            } else {
                AppIcon::FolderOpen
            };
            let detail_budget = if inner_w >= 300.0 {
                (inner_w * 0.44).max(60.0)
            } else if inner_w >= 200.0 {
                inner_w * 0.3
            } else {
                0.0
            };
            let detail = if detail_budget < 24.0 {
                String::new()
            } else {
                fit_text(&entry.detail, FS_TINY, detail_budget, false)
            };
            let label_budget = (inner_w - 70.0 - text_width(&detail, FS_TINY, false)).max(40.0);
            let label = fit_text(&entry.label, FS_BODY, label_budget, false);
            picker_option_row(
                format!("jump.{index}"),
                format!("{} · {}", entry.label, entry.detail),
                index,
                index == state.picker().index,
                kind_icon,
                (&label, &detail),
                false,
            )
        })
        .collect();
    (items, count)
}

/// One `option` row of the Quick Open / Jump dialogs: icon, medium label, faint trailing detail.
fn picker_option_row(
    key: String,
    aria_label: String,
    index: usize,
    selected: bool,
    icon: AppIcon,
    (label, detail): (&str, &str),
    inline_detail: bool,
) -> El {
    let row_h = if inline_detail { 28.0 } else { PICKER_ROW_H };
    let detail_el = if inline_detail {
        fixed_label(detail, FS_BODY, muted(), 18.0)
    } else {
        fixed_label(detail, FS_TINY, muted(), 15.0)
    };
    let mut item = row()
        .key(key)
        .role("option")
        .label(aria_label)
        .checked(selected)
        // Roving focus: only the active row is in the focus order.
        .focusable(selected)
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .then_if(selected, |el| el.fill(t().accent))
        .on_press(move |s: &mut State| {
            s.picker_pick(index);
        })
        .child(El::icon(icons::svg(icon), 14.0, muted()))
        .child(fixed_label_medium(label, FS_BODY, fg_text(), 18.0));
    if !inline_detail {
        item = item.child(spacer());
    }
    item.child(detail_el)
}

pub(in crate::view) fn model_row(
    state: &State,
    model: &ModelSpec,
    hovered: bool,
    row_w: f32,
) -> El {
    let selected =
        state.settings().provider == model.provider && state.settings().model == model.id;
    let provider = model.provider.clone();
    let id = model.id.clone();
    let agent_suffix = if model.agentic && !model.label.to_lowercase().contains("agent") {
        tr("picker.model.agent")
    } else {
        String::new()
    };
    let suffix = agent_suffix.as_str();
    let note_text = if model.available {
        model.provider_label.clone()
    } else {
        format!("{} · {}", model.provider_label, model.note)
    };
    let note_budget = if row_w >= 300.0 {
        (row_w * 0.38).max(48.0)
    } else if row_w >= 200.0 {
        row_w * 0.28
    } else {
        0.0
    };
    let note = if note_budget < 24.0 {
        String::new()
    } else {
        fit_text(&note_text, FS_CAPTION, note_budget, false)
    };
    let label_raw = format!("{}{}", model.label, suffix);
    let label_budget = (row_w - 63.0 - text_width(&note, FS_CAPTION, false)).max(32.0);
    let label_text = fit_text(&label_raw, FS_BODY, label_budget, false);
    let mut item = row()
        .key(format!("pick.{}::{}", model.provider, model.id))
        .role("option")
        .label(label_raw)
        .checked(selected)
        .focusable(model.available && hovered)
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .child(if selected {
            El::icon(icons::svg(AppIcon::Check), 13.0, t().accent_foreground)
        } else {
            row().size(Size::Fixed(13.0), Size::Fixed(13.0))
        })
        .child(fixed_label_medium(
            &label_text,
            FS_BODY,
            if model.available { fg_text() } else { dim() },
            18.0,
        ))
        .child(spacer())
        .child(fixed_label(
            &note,
            FS_CAPTION,
            if !model.available {
                yellow()
            } else if selected {
                t().accent_foreground
            } else {
                dim()
            },
            17.0,
        ));
    if selected {
        item = item.fill(t().accent);
    } else if hovered {
        item = item.fill(fg_u8(24));
    }
    if model.available {
        item = item.on_press(move |s: &mut State| s.select_model(&provider, &id));
    }
    item
}
