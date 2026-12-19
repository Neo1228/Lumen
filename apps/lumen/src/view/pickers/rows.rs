//! Rows of each picker kind and the window of rows that fits the panel.

use crate::icons::{self, AppIcon};
use crate::state::{JumpEntry, JumpKind, JumpStatus, PickerKind};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::pickers::picker_empty;
use crate::view::pickers::{JUMP_ROW_H, JUMP_SECTION_H};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, PICKER_ROW_H, RADIUS_LG, RADIUS_MD, dim, edges,
    fg_text, muted, over, yellow,
};
use crate::view::widgets::{
    choice_row, fixed_label, fixed_label_medium, fixed_label_semibold, spacer,
};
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
            let name_w = text_width_px(&label, FS_BODY, false);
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
    let (items, count, _height) = jump_list_items(state, inner_w, max_rows);
    (items, count)
}

/// The Jump dialog list: uppercase section headers on a browse (empty query) list and one 48px
/// bordered row per selectable entry. Returns the elements, total count and the height of the
/// visible window (rows plus section headers).
pub(super) fn jump_list_items(
    state: &State,
    inner_w: f32,
    max_rows: usize,
) -> (Vec<El>, usize, f32) {
    let entries = &state.picker().jump_results;
    let count = entries.len();
    if count == 0 {
        return (
            vec![picker_empty(&tr("picker.empty.jump"), inner_w)],
            0,
            0.0,
        );
    }
    let start = picker_window_start(state, count, max_rows);
    let end = (start + max_rows).min(count);
    let grouped = state.picker().query.trim().is_empty();
    let mut items = Vec::with_capacity(end - start + 2);
    let mut headers = 0usize;
    let mut rows_h = 0.0f32;
    let mut previous: Option<JumpKind> = None;
    for index in start..end {
        let entry = &entries[index];
        let kind = entry.kind();
        if grouped && previous != Some(kind) {
            items.push(jump_section_header(kind, inner_w));
            headers += 1;
        }
        previous = Some(kind);
        rows_h += jump_row_h(kind);
        items.push(jump_option_row(
            state,
            index,
            index == state.picker().index,
            entry,
            inner_w,
        ));
    }
    (items, count, headers as f32 * JUMP_SECTION_H + rows_h)
}

/// Row height by kind: chat and tab rows are 43px, workspace and task rows 48px (`py-2.5`
/// around a 20px name line, plus the taller workspace secondary line).
pub(super) fn jump_row_h(kind: JumpKind) -> f32 {
    match kind {
        JumpKind::Session | JumpKind::Tab => JUMP_ROW_H,
        _ => JUMP_ROW_H,
    }
}

/// Section heading above a run of jump rows: 11px medium uppercase muted text (`Recent
/// workspaces` while browsing).
fn jump_section_header(kind: JumpKind, inner_w: f32) -> El {
    let id = match kind {
        JumpKind::Session => "picker.section.sessions",
        JumpKind::Workspace => "picker.section.recent_workspaces",
        JumpKind::PullRequest => "picker.section.prs",
        JumpKind::Issue => "picker.section.issues",
        JumpKind::Tab => "picker.section.tabs",
    };
    let label = tr(id);
    let shown = fit_text(
        &label.to_uppercase(),
        FS_TINY,
        (inner_w - 24.0).max(40.0),
        true,
    );
    let color = muted();
    let faded = Color::rgba(
        color.r,
        color.g,
        color.b,
        (f32::from(color.a) * 0.8).round() as u8,
    );
    row()
        .role("presentation")
        .size(Size::Grow(1.0), Size::Fixed(JUMP_SECTION_H))
        .padding(edges(12.0, 12.0, 6.0, 0.0))
        .align(Align::Center)
        .child(El::text(shown.clone(), FS_TINY, faded).medium().size(
            Size::Fixed(text_width_px(&shown, FS_TINY, true) + 2.0),
            Size::Fixed(16.0),
        ))
}

/// The dot (or kind glyph) in the row's 16px leading slot.
fn jump_leading(entry: &JumpEntry, selected: bool) -> El {
    let slot = row().size(Size::Fixed(16.0), Size::Fixed(20.0)).center();
    let glyph_color = if selected { fg_text() } else { muted() };
    match entry.kind() {
        JumpKind::Workspace => {
            let color = match entry.meta.status {
                JumpStatus::Working => yellow(),
                JumpStatus::Unread => t().ring,
                JumpStatus::Sleeping => dim(),
                JumpStatus::Idle => Color::rgba(
                    t().muted_foreground.r,
                    t().muted_foreground.g,
                    t().muted_foreground.b,
                    150,
                ),
            };
            slot.child(
                row()
                    .size(Size::Fixed(6.0), Size::Fixed(6.0))
                    .radius(3.0)
                    .fill(color),
            )
        }
        JumpKind::Session => slot.child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            14.0,
            if entry.meta.status == JumpStatus::Unread {
                t().ring
            } else {
                glyph_color
            },
        )),
        JumpKind::PullRequest => slot.child(El::icon(
            include_str!("../../../../../assets/icons/git-pull-request.svg"),
            14.0,
            glyph_color,
        )),
        JumpKind::Issue => slot.child(El::icon(icons::svg(AppIcon::CircleDot), 14.0, glyph_color)),
        JumpKind::Tab => slot.child(El::icon(
            icons::svg(AppIcon::LayoutPanelLeft),
            14.0,
            glyph_color,
        )),
    }
}

/// The project chip at the row's right end: `rounded-md border bg-muted px-2 py-1 text-[11px]
/// font-semibold`, led by a 14px badge with the first letters of the name.
fn jump_chip(project: &str, max_w: f32) -> Option<(El, f32)> {
    if project.is_empty() {
        return None;
    }
    let initials: String = project
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .take(2)
        .filter_map(|part| part.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    let name = fit_text(
        project,
        FS_TINY,
        (max_w - 16.0 - 18.0 - 6.0).max(24.0),
        true,
    );
    let width = (16.0 + 18.0 + 6.0 + text_width_px(&name, FS_TINY, true) + 2.0).ceil();
    // The sidebar's repository badge: violet ink on a violet wash.
    let badge = if t().dark {
        Color::rgb(214, 198, 252)
    } else {
        Color::rgb(56, 37, 98)
    };
    let chip = row()
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .radius(RADIUS_MD)
        .border(over(t().border, t().dialog_surface), 1.0)
        .fill(fg_u8(10))
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(18.0), Size::Fixed(18.0))
                .radius(4.0)
                .fill(Color::rgba(badge.r, badge.g, badge.b, 60))
                .center()
                .child(El::text(initials.clone(), FS_TINY, badge).semibold().size(
                    Size::Fixed(text_width_px(&initials, FS_TINY, true) + 1.0),
                    Size::Fixed(15.0),
                )),
        )
        .child(fixed_label_semibold(&name, FS_TINY, fg_text(), 16.0));
    Some((chip, width))
}

/// One Jump palette row (`palette-row`: `rounded-lg border border-transparent px-3 py-2.5`),
/// selected rows get the accent fill and a visible border.
fn jump_option_row(
    state: &State,
    index: usize,
    selected: bool,
    entry: &JumpEntry,
    inner_w: f32,
) -> El {
    let key = format!("jump.{index}");
    let aria = if entry.detail.is_empty() {
        entry.label.clone()
    } else {
        format!("{} · {}", entry.label, entry.detail)
    };
    let row_inner = (inner_w - 2.0 - 24.0).max(120.0);
    let (chip, chip_w) = jump_chip(&entry.meta.project, row_inner * 0.28).unzip();
    let chip_w = chip_w.unwrap_or(0.0);
    let text_budget = (row_inner - 16.0 - 12.0 - chip_w - 12.0).max(80.0);
    // Name first (up to 62% of the line), then age and the second text in what is left.
    let name = fit_text(&entry.label, FS_BODY + 1.0, text_budget * 0.62, true);
    let mut used = text_width_px(&name, FS_BODY + 1.0, true) + 2.0;
    let name_color = if selected {
        t().accent_foreground
    } else {
        fg_text()
    };
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(20.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label_semibold(&name, FS_BODY + 1.0, name_color, 20.0));
    if !entry.meta.age.is_empty() {
        let age_w = text_width_px(&entry.meta.age, FS_TINY, true) + 1.0;
        used += 8.0 + age_w;
        line = line.child(fixed_label_medium(&entry.meta.age, FS_TINY, dim(), 16.0));
    }
    if entry.meta.current {
        let word = tr("picker.jump.current");
        let w = text_width_px(&word, FS_TINY, false) + 12.0;
        used += 8.0 + w;
        line = line.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(16.0))
                .radius(6.0)
                .border(over(t().border, t().dialog_surface), 1.0)
                .center()
                .child(fixed_label(&word, FS_TINY, muted(), 16.0)),
        );
    }
    let second = match entry.kind() {
        JumpKind::Workspace => entry.meta.branch.clone(),
        _ => entry.detail.clone(),
    };
    if !second.is_empty() {
        let remaining = (text_budget - used - 8.0 - 10.0).max(0.0);
        let shown = fit_text(&second, FS_SMALL, remaining, false);
        if !shown.is_empty() {
            line = line
                .child(fixed_label("·", FS_SMALL, dim(), 16.0))
                .child(fixed_label_medium(&shown, FS_SMALL, muted(), 16.0));
        }
    }
    let mut item = row()
        .key(key)
        .role("option")
        .label(aria)
        .checked(selected)
        .focusable(selected)
        .size(Size::Grow(1.0), Size::Fixed(jump_row_h(entry.kind())))
        .radius(RADIUS_LG)
        .padding(Edges::xy(12.0, 0.0))
        .gap(12.0)
        .align(Align::Center)
        .border(
            if selected {
                // `data-[selected=true]:border-border` reads 15% white on the accent fill.
                over(fg_u8(37), t().accent)
            } else {
                Color::TRANSPARENT
            },
            1.0,
        )
        .then_if(selected, |el| el.fill(t().accent))
        .on_press(move |s: &mut State| s.picker_pick(index))
        .child(jump_leading(entry, selected))
        .child(line.size(Size::Grow(1.0), Size::Fixed(20.0)));
    if let Some(chip) = chip {
        item = item.child(chip);
    }
    let _ = state;
    item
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
        .child(El::icon(
            icons::svg(icon),
            14.0,
            if selected {
                t().accent_foreground
            } else {
                muted()
            },
        ))
        .child(fixed_label_medium(
            label,
            FS_BODY,
            if selected {
                t().accent_foreground
            } else {
                fg_text()
            },
            18.0,
        ));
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
    let label_budget = (row_w - 63.0 - text_width_px(&note, FS_CAPTION, false)).max(32.0);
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
