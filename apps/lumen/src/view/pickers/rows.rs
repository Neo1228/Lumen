//! Rows of each picker kind and the window of rows that fits the panel.

use crate::icons::{self, AppIcon};
use crate::state::{JumpEntry, JumpKind, JumpStatus, PaletteCommand, PickerKind};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::i18n::tr;
use crate::view::pickers::picker_empty;
use crate::view::pickers::{JUMP_ROW_H, JUMP_SECTION_H};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_FAINT, ALPHA_PRESSED, ALPHA_TINT, RADIUS_CHIP};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, PICKER_ROW_H, RADIUS_LG, RADIUS_MD, dim, edges,
    fg_text, muted, over, red, wash, yellow,
};
use crate::view::theme::{ICON_MD, RADIUS_SM, RADIUS_XS};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    choice_row, fixed_label, fixed_label_medium, fixed_label_semibold, small_button, spacer,
};
use lumen_framework::{AccessInfo, Live};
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
    if count == 0 && !state.has_connection() {
        return (vec![connect_empty(state, inner_w)], 0);
    }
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

/// The model list with nothing connected: why, and the one way forward.
pub(super) fn connect_empty(state: &State, width: f32) -> El {
    let label = tr("onboarding.provider.title");
    let button_w = (text_width_px(&label, FS_SMALL, true) + 24.0).ceil();
    col()
        .size(Size::Fixed(width), Size::Fixed(CONNECT_EMPTY_H))
        .gap(SPACE_MD)
        .justify(Justify::Center)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(
                &tr("sidebar_home.connect.none"),
                FS_SMALL,
                width - 16.0,
                false,
            ),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(
            Button::new(
                ButtonSpec::new("picker.connect", &label)
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Md32)
                    .height(32.0)
                    .width(button_w)
                    .font(FS_SMALL)
                    .radius(RADIUS_MD),
            )
            .on_press(|s: &mut State| s.open_onboarding())
            .build(state),
        )
}

pub(super) const CONNECT_EMPTY_H: f32 = 72.0;

fn mode_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let modes = HarnessMode::ALL;
    let count = modes.len();
    let start = picker_window_start(state, count, max_rows);
    let items = modes
        .into_iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, mode)| {
            let index = start + offset;
            let lock = state.mode_lock(mode);
            let row = choice_row(
                state.settings().mode == mode,
                index == state.picker().index,
                mode.label(),
                &lock
                    .as_ref()
                    .map_or_else(String::new, |_| tr("fixup.admin.locked")),
                format!("mode.{mode:?}"),
                inner_w,
                move |s: &mut State| s.select_mode(mode),
            );
            match lock {
                Some(reason) => row.access(
                    AccessInfo::default()
                        .with_disabled(true)
                        .with_description(reason),
                ),
                None => row,
            }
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
                &lumen_i18n::tr_source(effort.label()),
                "",
                format!("effort.{effort:?}"),
                inner_w,
                move |s: &mut State| s.select_effort(effort),
            )
        })
        .collect();
    (items, count)
}

#[allow(
    clippy::too_many_arguments,
    reason = "row builder mirrors the command columns"
)]
fn command_row(
    _state: &State,
    hovered: bool,
    label: &str,
    note: &str,
    key: String,
    row_w: f32,
    command: PaletteCommand,
    disabled: Option<String>,
) -> El {
    let label_budget = (row_w - 80.0).max(32.0);
    let shown_label = fit_text(label, FS_BODY, label_budget, false);
    let label_w = text_width_px(&shown_label, FS_BODY, false) + 1.0;
    let ink = if disabled.is_some() { dim() } else { fg_text() };
    let note_text = disabled.clone().unwrap_or_else(|| note.to_owned());
    let note_shown = fit_text(
        &note_text,
        FS_CAPTION,
        (row_w - label_w - 28.0).max(24.0),
        false,
    );
    let note_w = if note_shown.is_empty() {
        0.0
    } else {
        text_width_px(&note_shown, FS_CAPTION, false) + 1.0
    };
    let mut row_el = row()
        .key(key)
        .role("option")
        .label(if let Some(reason) = &disabled {
            format!("{shown_label}, {reason}") // i18n-ignore
        } else {
            shown_label.clone()
        })
        .access(
            AccessInfo::default()
                .with_selected(false)
                .with_disabled(disabled.is_some()),
        )
        .focusable(hovered)
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(row().size(Size::Fixed(14.0), Size::Fixed(14.0)))
        .child(El::text(shown_label, FS_BODY, ink).size(Size::Fixed(label_w), Size::Fixed(18.0)))
        .child(spacer())
        .child(
            El::text(
                note_shown,
                FS_CAPTION,
                if disabled.is_some() { red() } else { dim() },
            )
            .size(Size::Fixed(note_w.max(1.0)), Size::Fixed(17.0)),
        );
    if disabled.is_none() {
        let id = command.id;
        row_el = row_el.on_press(move |s: &mut State| s.execute_palette_command(id));
    }
    row_el
        .fill(if hovered {
            fg_u8(if t().dark { 36 } else { 20 })
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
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
            let label = state.palette_command_label(command);
            let disabled = state.palette_command_disabled_reason(*command);
            command_row(
                state,
                index == state.picker().index,
                &label,
                &shortcut,
                format!("cmd.{}", command.id),
                inner_w,
                *command,
                disabled,
            )
        })
        .collect();
    (items, count)
}

fn quick_symbol_error_row(state: &State, inner_w: f32, missing_rg: bool, message: &str) -> El {
    let text = if missing_rg {
        tr("fixup.picker.symbol.guide")
    } else {
        format!("{} {message}", tr("fixup.picker.symbol.error")) // i18n-ignore
    };
    let retry_label = tr("fixup.picker.symbol.retry");
    let copy_label = tr("fixup.picker.symbol.copy");
    // Keep the row's children within the 68px empty slot: fold the two action lines into one.
    let mut compact = col()
        .key("quick.symbol.error")
        .role("alert")
        .label(text.clone())
        .access(AccessInfo::default().with_live(Live::Assertive))
        .size(Size::Grow(1.0), Size::Fixed(68.0))
        .padding(Edges::xy(SPACE_XL, 0.0))
        .gap(SPACE_SM)
        .justify(Justify::Center)
        .child(fixed_label(
            &fit_text(&text, FS_SMALL, (inner_w - 24.0).max(40.0), false),
            FS_SMALL,
            muted(),
            16.0,
        ));
    let mut actions = row()
        .size(Size::Fixed(inner_w), Size::Fixed(24.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            small_button(state, &retry_label, "quick.symbol.retry", 64.0)
                .on_press(|s: &mut State| s.quick_symbol_retry()),
        );
    if missing_rg {
        actions = actions.child(
            small_button(state, &copy_label, "quick.symbol.copy", 96.0).on_press(
                |s: &mut State| {
                    s.copy_text("cargo install ripgrep", "install command") // i18n-ignore
                },
            ),
        );
    }
    compact = compact.child(actions);
    compact
}

fn quick_symbol_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    if state
        .picker()
        .query
        .trim_start()
        .strip_prefix('#')
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        return (
            vec![picker_empty(&tr("fixup.picker.symbol.prompt"), inner_w)],
            0,
        );
    }
    if state.quick_symbol_loading() {
        return (vec![picker_empty(&tr("picker.empty.loading"), inner_w)], 0);
    }
    if let Some(message) = state.quick_symbol_error_message() {
        let missing = state.quick_symbol_missing_rg();
        return (
            vec![quick_symbol_error_row(state, inner_w, missing, &message)],
            0,
        );
    }
    let count = state.quick_symbol_results().len();
    if count == 0 {
        return (
            vec![picker_empty(&tr("fixup.picker.empty.symbols"), inner_w)],
            0,
        );
    }
    let start = picker_window_start(state, count, max_rows);
    let items = state
        .quick_symbol_results()
        .iter()
        .skip(start)
        .take(max_rows)
        .enumerate()
        .map(|(offset, hit)| {
            let index = start + offset;
            let label = fit_text(&hit.name, FS_BODY, (inner_w - 80.0).max(40.0), true);
            let detail = format!("{}:{} · {}", hit.path, hit.line, hit.detail);
            let detail = fit_text(&detail, FS_SMALL, (inner_w - 80.0).max(40.0), false);
            let icon = match hit.kind {
                "fn" | "function" => AppIcon::FileCode,
                "struct" | "enum" | "trait" | "interface" | "class" => AppIcon::File,
                _ => AppIcon::FileText,
            };
            picker_option_row(
                format!("quick.{index}"),
                format!("{} · {}", hit.name, hit.path),
                index,
                index == state.picker().index,
                icon,
                (&label, &detail),
                true,
            )
        })
        .collect();
    (items, count)
}

fn quick_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    if state.quick_symbol_mode() {
        return quick_symbol_rows(state, inner_w, max_rows);
    }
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
        JumpKind::Session | JumpKind::Tab | JumpKind::Bot => JUMP_ROW_H,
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
        JumpKind::Bot => "bots.bots",
        JumpKind::Prompt => "chat_agents.ux.outline.section",
    };
    let label = tr(id);
    let shown = fit_text(
        &label.to_uppercase(),
        FS_TINY,
        (inner_w - 24.0).max(40.0),
        true,
    );
    let color = muted();
    let faded = wash(color, (f32::from(color.a) * 0.8).round() as u8);
    row()
        .role("presentation")
        .size(Size::Grow(1.0), Size::Fixed(JUMP_SECTION_H))
        .padding(edges(SPACE_XL, SPACE_XL, SPACE_SM, 0.0))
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
                JumpStatus::Idle => wash(t().muted_foreground, 150),
            };
            slot.child(
                row()
                    .size(Size::Fixed(6.0), Size::Fixed(6.0))
                    .radius(RADIUS_CHIP)
                    .fill(color),
            )
        }
        JumpKind::Session => slot.child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            ICON_MD,
            if entry.meta.status == JumpStatus::Unread {
                t().ring
            } else {
                glyph_color
            },
        )),
        JumpKind::PullRequest => slot.child(El::icon(
            include_str!("../../../../../assets/icons/git-pull-request.svg"),
            ICON_MD,
            glyph_color,
        )),
        JumpKind::Issue => slot.child(El::icon(
            icons::svg(AppIcon::CircleDot),
            ICON_MD,
            glyph_color,
        )),
        JumpKind::Tab => slot.child(El::icon(
            icons::svg(AppIcon::LayoutPanelLeft),
            ICON_MD,
            glyph_color,
        )),
        JumpKind::Bot => slot.child(El::icon(icons::svg(AppIcon::Bot), ICON_MD, glyph_color)),
        JumpKind::Prompt => slot.child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            ICON_MD,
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
    let badge = crate::view::brand::MONOGRAM_INK.get();
    let chip = row()
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .radius(RADIUS_MD)
        .border(over(t().border, t().dialog_surface), 1.0)
        .fill(fg_u8(ALPHA_FAINT))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(18.0), Size::Fixed(18.0))
                .radius(RADIUS_XS)
                .fill(wash(badge, 60))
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
    let row_inner = (inner_w - 2.0 - 24.0).max(120.0);
    let (chip, chip_w) = jump_chip(&entry.meta.project, row_inner * 0.28).unzip();
    let chip_w = chip_w.unwrap_or(0.0);
    // The first six rows carry the chord that opens them.
    let chord = (index < 6).then(|| format!("\u{2318}{}", index + 1));
    let chord_w = chord.as_ref().map_or(0.0, |_| 30.0);
    let text_budget = (row_inner - 16.0 - 12.0 - chip_w - 12.0 - chord_w).max(80.0);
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
        .gap(SPACE_MD)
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
                .radius(RADIUS_SM)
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
        .label(entry.label.clone())
        .access(AccessInfo::default().with_description(entry.detail.clone()))
        .selected(selected)
        .focusable(selected)
        .size(Size::Grow(1.0), Size::Fixed(jump_row_h(entry.kind())))
        .radius(RADIUS_LG)
        .padding(Edges::xy(SPACE_XL, 0.0))
        .gap(SPACE_XL)
        .align(Align::Center)
        .border(
            if selected {
                // `data-[selected=true]:border-border` reads 15% white on the accent fill.
                over(fg_u8(ALPHA_PRESSED), t().accent)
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
    if let Some(chord) = chord {
        item = item.child(
            row()
                .size(Size::Fixed(26.0), Size::Fixed(20.0))
                .radius(RADIUS_SM)
                .border(over(t().border, t().dialog_surface), 1.0)
                .center()
                .child(fixed_label(
                    &crate::state::localize_keys(&chord, crate::state::DesktopOs::current()),
                    FS_TINY,
                    muted(),
                    16.0,
                )),
        );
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
        .selected(selected)
        // Roving focus: only the active row is in the focus order.
        .focusable(selected)
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_XL, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .then_if(selected, |el| el.fill(t().accent))
        .on_press(move |s: &mut State| {
            s.picker_pick(index);
        })
        .child(El::icon(
            icons::svg(icon),
            ICON_MD,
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
    let label_raw = format!("{}{}", model.label, suffix);
    // The name has priority: the provider takes what is left, and a missing key is a short badge
    // (the variable name stays in the accessible name).
    let name_w = text_width_px(&label_raw, FS_BODY, true) + 1.0;
    // A model that cannot answer names the step that makes it usable; its row runs it.
    let fix = (!model.available)
        .then(|| super::composer_popover::connect_action(state.provider_fix(&model.provider)).1);
    let note = if model.available {
        let budget = row_w - 63.0 - name_w;
        if budget < 24.0 {
            String::new()
        } else {
            fit_text(&model.provider_label, FS_CAPTION, budget, false)
        }
    } else {
        super::composer_popover::connect_action(state.provider_fix(&model.provider)).0
    };
    let label_budget = (row_w - 63.0 - text_width_px(&note, FS_CAPTION, false)).max(32.0);
    let label_text = fit_text(&label_raw, FS_BODY, label_budget, false);
    let accessible = if model.available {
        label_raw
    } else {
        format!(
            "{} ({} · {})",
            label_raw,
            model.provider_label,
            state.provider_fix(&model.provider).map_or_else(
                // No step of its own: the reason, then the way in.
                || format!(
                    "{} · {}",
                    crate::state::localized_error(&model.note),
                    tr("surfaces.picker.connect")
                ),
                |fix| tr(fix.label_id())
            )
        )
    };
    let mut item = row()
        .key(format!("pick.{}::{}", model.provider, model.id))
        .role("option")
        .label(accessible)
        .selected(selected)
        .focusable(hovered)
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(if selected {
            // Dimmed for a model that cannot answer: chosen, not usable.
            let ink = if model.available {
                t().accent_foreground
            } else {
                dim()
            };
            El::icon(icons::svg(AppIcon::Check), ICON_MD, ink)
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
        item = item.fill(fg_u8(ALPHA_TINT));
    }
    item = crate::view::widgets::press::gate(item, true, move |s: &mut State| {
        s.select_model(&provider, &id);
        if let Some(fix) = fix {
            s.apply_provider_fix(&provider, fix);
        }
    });
    item
}
