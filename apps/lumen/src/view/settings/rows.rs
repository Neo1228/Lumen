//! Row and group builders of the Settings page: toggle, switch, info and label rows, group markers and cards.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    CARD_PAD_X_PX, CARD_RADIUS_PX, CONTROL_W_PX, DESC_LINE_H_PX, GROUP_GAP_PX, GROUP_HEADING_FS_PX,
    GROUP_HEADING_H_PX, GROUP_SPACING_PX, LABEL_H_COMFORTABLE_PX, LABEL_H_COMPACT_PX,
    ROW_H_COMFORTABLE_PX, ROW_H_COMPACT_PX, STACKED_H_COMFORTABLE_PX, STACKED_H_COMPACT_PX,
    TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::text::{fit_text, slug};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_LABEL, FS_SMALL, RADIUS_SM, accent, control_border, divider,
    fg_text, muted, over, select_fill,
};
use crate::view::widgets::{
    blank, fixed_label_semibold, hairline, is_hovered, segment_group, segment_group_height,
    switch_control,
};
use std::cell::Cell;

thread_local! {
    static COMPACT: Cell<bool> = const { Cell::new(false) };
}

/// Set the row density of the Settings page rows built after this call.
pub(in crate::view) fn set_compact_density(compact: bool) {
    COMPACT.with(|cell| cell.set(compact));
}

fn compact() -> bool {
    COMPACT.with(Cell::get)
}

/// Standard settings row height (`58.5` comfortable, `46` compact).
fn row_h() -> f32 {
    if compact() {
        ROW_H_COMPACT_PX
    } else {
        ROW_H_COMFORTABLE_PX
    }
}

/// Two-line label column height inside a row.
fn label_h() -> f32 {
    if compact() {
        LABEL_H_COMPACT_PX
    } else {
        LABEL_H_COMFORTABLE_PX
    }
}

/// Height of a stacked settings row (label above the control).
fn stacked_h() -> f32 {
    if compact() {
        STACKED_H_COMPACT_PX
    } else {
        STACKED_H_COMFORTABLE_PX
    }
}

/// Column geometry shared by every settings row on a page.
#[derive(Clone, Copy)]
pub(in crate::view) struct SettingsCols {
    pub(in crate::view) stacked: bool,
    pub(in crate::view) content_w: f32,
    pub(in crate::view) label_w: f32,
    /// `size="sm"` segmented control (`px-2.5 py-0.5 text-xs`).
    pub(in crate::view) small: bool,
}

pub(in crate::view) fn settings_toggle_row<T: Copy + 'static>(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    options: &[(&str, &str, bool, T)],
    key_prefix: &str,
    action: fn(&mut State, T),
) -> El {
    let SettingsCols {
        stacked,
        content_w,
        label_w,
        small,
    } = cols;
    let (title, description) = (tr(title), tr(description));
    let (title, description) = (title.as_str(), description.as_str());
    let labels: Vec<String> = options.iter().map(|&(label, ..)| tr(label)).collect();
    let options: Vec<(&str, &str, bool, T)> = options
        .iter()
        .zip(&labels)
        .map(|(&(_, key, selected, value), label)| (label.as_str(), key, selected, value))
        .collect();
    let single_h = segment_group_height(&options, 10_000.0, small);
    let initial_w = if stacked {
        (content_w - 8.0).max(120.0)
    } else {
        CONTROL_W_PX
    };
    let wraps = segment_group_height(&options, initial_w, small) > single_h + 0.5;
    // A row whose options do not fit beside the label stacks them across the full card width,
    // wrapping only when even that is not wide enough.
    let stacked = stacked || wraps;
    let control_w = if stacked {
        (content_w - 8.0).max(120.0)
    } else {
        CONTROL_W_PX
    };
    let desc_w = if stacked {
        (content_w - 16.0).max(80.0)
    } else {
        label_w
    };
    // `SettingsFormControls.tsx:52-63`: growing label, `shrink-0` control pinned to the right edge.
    let label_col = col()
        .size(
            if stacked {
                Size::Fixed((content_w - 8.0).max(80.0))
            } else {
                Size::Grow(1.0)
            },
            Size::Fixed(label_h()),
        )
        .justify(Justify::Center)
        .gap(4.0)
        .child(
            El::text(title, TITLE_FS_PX, fg_text())
                .medium()
                .fit_content()
                .height(Size::Fixed(TITLE_LINE_H_PX)),
        )
        .child(
            El::text(
                fit_text(description, FS_LABEL, desc_w, false),
                FS_LABEL,
                muted(),
            )
            .fit_content()
            .height(Size::Fixed(DESC_LINE_H_PX)),
        );
    let group_h = segment_group_height(&options, control_w, small);
    let group = segment_group(state, title, &options, control_w, key_prefix, small, action);
    if stacked {
        let height = stacked_h().max(18.0 + label_h() + 8.0 + group_h);
        col()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Start)
            .gap(8.0)
            .padding(Edges::xy(0.0, 9.0))
            .child(label_col)
            .child(group)
    } else {
        let height = row_h().max(group_h + 16.0);
        row()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Center)
            .gap(16.0)
            .child(label_col)
            .child(group)
    }
}

/// A row whose choices live behind a compact select button. The options are hidden until
/// the button is pressed, then open as a grid under the row; choosing one applies it and closes.
#[allow(
    clippy::too_many_arguments,
    reason = "the row mirrors settings_toggle_row with a stable select id"
)]
pub(in crate::view) fn settings_select_row<T: Copy + 'static>(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    options: &[(&str, &str, bool, T)],
    select_id: &'static str,
    key_prefix: &str,
    action: fn(&mut State, T),
) -> El {
    let SettingsCols {
        stacked,
        content_w,
        label_w,
        small: _,
    } = cols;
    let (title, description) = (tr(title), tr(description));
    let (title, description) = (title.as_str(), description.as_str());
    let labels: Vec<String> = options.iter().map(|&(label, ..)| tr(label)).collect();
    let options: Vec<(&str, &str, bool, T)> = options
        .iter()
        .zip(&labels)
        .map(|(&(_, key, selected, value), label)| (label.as_str(), key, selected, value))
        .collect();
    let open = state.settings_ui().open_select() == Some(select_id);
    let control_w = if stacked {
        (content_w - 8.0).max(120.0)
    } else {
        CONTROL_W_PX
    };
    let desc_w = if stacked {
        (content_w - 16.0).max(80.0)
    } else {
        label_w
    };
    let label_col = col()
        .size(
            if stacked {
                Size::Fixed((content_w - 8.0).max(80.0))
            } else {
                Size::Grow(1.0)
            },
            Size::Fixed(label_h()),
        )
        .justify(Justify::Center)
        .gap(4.0)
        .child(
            El::text(title, TITLE_FS_PX, fg_text())
                .medium()
                .fit_content()
                .height(Size::Fixed(TITLE_LINE_H_PX)),
        )
        .child(
            El::text(
                fit_text(description, FS_LABEL, desc_w, false),
                FS_LABEL,
                muted(),
            )
            .fit_content()
            .height(Size::Fixed(DESC_LINE_H_PX)),
        );
    let selected_label = options
        .iter()
        .find(|&&(_, _, selected, _)| selected)
        .map(|&(label, ..)| label.to_owned())
        .or_else(|| options.first().map(|&(label, ..)| label.to_owned()))
        .unwrap_or_default();
    let select_key = format!("{key_prefix}settings.select.{select_id}");
    let hovered = is_hovered(state, &select_key);
    let selector = row()
        .key(select_key)
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .size(Size::Fixed(control_w), Size::Fixed(28.0))
        .fill(select_fill())
        .border(
            if open || hovered {
                t().ring
            } else {
                control_border()
            },
            1.0,
        )
        .radius(8.0)
        .padding(Edges::xy(10.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.settings_toggle_select(select_id))
        .child(
            El::text(
                fit_text(
                    &selected_label,
                    FS_SMALL,
                    (control_w - 10.0 - 10.0 - 12.0 - 6.0).max(24.0),
                    false,
                ),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Grow(1.0), Size::Fixed(16.0)),
        )
        .child(El::icon(icons::svg(AppIcon::ChevronDown), 12.0, muted()));
    let top = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h()))
        .align(Align::Center)
        .gap(16.0)
        .child(label_col)
        .child(selector);
    if !open {
        return top;
    }
    let columns = if content_w >= 360.0 { 2 } else { 1 };
    let cell_w = ((content_w - 8.0 * (columns - 1) as f32) / columns as f32).max(120.0);
    let row_count = options.len().div_ceil(columns);
    let list_h = 4.0 + row_count as f32 * 26.0 + (row_count.saturating_sub(1)) as f32 * 2.0 + 10.0;
    let mut list = col()
        .key(format!("{key_prefix}settings.select.{select_id}.group"))
        .role("group")
        .label(title.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(list_h))
        .gap(0.0)
        .child(blank(4.0));
    for (row_index, chunk) in options.chunks(columns).enumerate() {
        if row_index > 0 {
            list = list.child(blank(2.0));
        }
        let mut grid_row = row()
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .gap(8.0)
            .align(Align::Center);
        for &(label, key, selected, value) in chunk {
            let option_key = format!("{key_prefix}{key}");
            let hovered = is_hovered(state, &option_key);
            let label = fit_text(
                label,
                FS_SMALL,
                (cell_w - 8.0 - 12.0 - 6.0 - 8.0).max(24.0),
                false,
            );
            let cell = row()
                .key(option_key)
                .role("radio")
                .label(label.clone())
                .checked(selected)
                .focusable(true)
                .size(Size::Fixed(cell_w), Size::Fixed(26.0))
                .radius(RADIUS_SM)
                .fill(if hovered {
                    fg_u8(ALPHA_HOVER)
                } else if selected {
                    fg_u8(ALPHA_SOFT)
                } else {
                    Color::TRANSPARENT
                })
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(if selected {
                    El::icon(icons::svg(AppIcon::Check), 12.0, accent())
                } else {
                    row().size(Size::Fixed(12.0), Size::Fixed(12.0))
                })
                .child(
                    El::text(label, FS_SMALL, if selected { fg_text() } else { muted() })
                        .weight(if selected {
                            lumen_framework::FontWeight::Medium
                        } else {
                            lumen_framework::FontWeight::Regular
                        })
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                )
                .on_press(move |s: &mut State| {
                    s.settings_close_select();
                    action(s, value);
                });
            grid_row = grid_row.child(cell);
        }
        list = list.child(grid_row);
    }
    list = list.child(blank(10.0));
    col()
        .size(Size::Grow(1.0), Size::Fixed(row_h() + list_h))
        .align(Align::Start)
        .gap(0.0)
        .child(top)
        .child(list)
}

pub(in crate::view) fn settings_switch_row(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    on: bool,
    key: &str,
    action: fn(&mut State, bool),
) -> El {
    let (title, description) = (tr(title), tr(description));
    let (title, description) = (title.as_str(), description.as_str());
    let desc_w = if cols.stacked {
        (cols.content_w - 16.0).max(80.0)
    } else {
        (cols.content_w - 32.0 - 16.0 - 8.0).max(120.0)
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(row_h()))
        .align(Align::Center)
        .gap(16.0)
        .child(settings_label_col(
            title,
            fit_text(description, FS_LABEL, desc_w, false),
            label_h(),
            4.0,
        ))
        .child(
            switch_control(state, key, title, on, action)
                .access(lumen_framework::AccessInfo::default().with_description(description)),
        )
}

/// The label column of a settings row: a 14px medium title over a 12.5px muted description.
pub(in crate::view) fn settings_label_col(
    title: &str,
    description: String,
    height: f32,
    gap: f32,
) -> El {
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center)
        .gap(gap)
        .child(
            El::text(tr(title).to_string(), TITLE_FS_PX, fg_text())
                .medium()
                .fit_content()
                .height(Size::Fixed(TITLE_LINE_H_PX)),
        )
        .child(
            El::text(tr(&description).to_string(), FS_LABEL, muted())
                .fit_content()
                .height(Size::Fixed(DESC_LINE_H_PX)),
        )
}

/// A standard Settings row with a 14px medium label over a 12.5px muted description
/// (`SettingsRow`, `main.css:4326-4376`).
pub(in crate::view) fn settings_info_row(title: &str, description: String) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(row_h()))
        .align(Align::Center)
        .child(settings_label_col(title, description, label_h(), 4.0))
}

/// Placeholder `settings_group_cards` replaces with a group heading and card.
pub(in crate::view) const SETTINGS_GROUP_MARKER: &str = "__settings_group:";

pub(in crate::view) fn settings_group_marker(title: &str) -> El {
    let source = lumen_state::i18n::lookup(title).map_or(title, |message| message.source);
    row()
        .key(format!("{SETTINGS_GROUP_MARKER}{source}")) // i18n-ignore
        .size(Size::Grow(1.0), Size::Fixed(0.0))
}

/// Wrap each run of settings rows under a marker in a group card: a `text-settings-heading font-semibold` title (15px on a 21px line), `space-y-3`
/// (12px), then a `rounded-xl border border-border bg-card px-5` card whose rows are split by
/// `border-t border-border`. `shadow-xs` (a 1px sub-perceptual shadow) is not drawn. Groups sit
/// 40px apart (`SettingsSection.tsx:163` `gap-10`).
pub(in crate::view) fn settings_group_cards(mut page: El, outer_w: f32, key_prefix: &str) -> El {
    let children = std::mem::take(&mut page.children);
    let mut out: Vec<El> = Vec::new();
    let mut group: Option<(String, Vec<El>)> = None;
    let flush = |group: &mut Option<(String, Vec<El>)>, out: &mut Vec<El>| {
        let Some((title, rows)) = group.take() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let slug = slug(&title);
        let mut card = col()
            .key(format!("{key_prefix}settings.card.{slug}"))
            .role("group")
            .label(title.clone())
            .size(Size::Fixed(outer_w), Size::Fixed(0.0))
            .fill(t().card)
            .border(over(t().border, t().card), 1.0)
            .radius(CARD_RADIUS_PX)
            .padding(Edges::xy(CARD_PAD_X_PX, 1.0))
            .gap(0.0)
            .clip();
        let mut card_h = 2.0;
        for (index, row_el) in rows.into_iter().enumerate() {
            if index > 0 {
                card = card.child(hairline(divider(), 1.0));
                card_h += 1.0;
            }
            if let Size::Fixed(h) = row_el.style.height {
                card_h += h;
            }
            card = card.child(row_el);
        }
        card = card.size(Size::Fixed(outer_w), Size::Fixed(card_h));
        out.push(
            row()
                .key(format!("{key_prefix}settings.group.{slug}"))
                .heading(2)
                .label(title.clone())
                .size(Size::Grow(1.0), Size::Fixed(GROUP_HEADING_H_PX))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &tr(&title),
                    GROUP_HEADING_FS_PX,
                    fg_text(),
                    GROUP_HEADING_H_PX,
                )),
        );
        out.push(blank(GROUP_GAP_PX));
        out.push(card);
        out.push(blank(GROUP_SPACING_PX));
    };
    for child in children {
        if let Some(title) = child
            .key
            .as_deref()
            .and_then(|key| key.strip_prefix(SETTINGS_GROUP_MARKER))
        {
            flush(&mut group, &mut out);
            group = Some((title.to_owned(), Vec::new()));
            continue;
        }
        let height = match child.style.height {
            Size::Fixed(h) => h,
            _ => 1.0,
        };
        match group.as_mut() {
            // Dividers and empty placeholders are replaced by the card's own row rules.
            Some((_, rows)) if height > 1.0 => rows.push(child),
            Some(_) => {}
            None => out.push(child),
        }
    }
    flush(&mut group, &mut out);
    page.children = out;
    page
}

/// Marks `el` as the row a search result or deep link opens: keyed `settings.row.<anchor>` and,
/// while the highlight lasts, tinted as the target highlight.
pub(in crate::view) fn anchored(state: &State, key_prefix: &str, anchor: &str, el: El) -> El {
    let el = el.key(format!("{key_prefix}settings.row.{anchor}"));
    if state.settings_ui().highlighted(anchor) {
        el.fill(fg_u8(ALPHA_SOFT))
    } else {
        el
    }
}

/// Width of `el` when it has a fixed one, else 0.
fn fixed_w(el: &El) -> f32 {
    match el.style.width {
        Size::Fixed(w) => w,
        _ => 0.0,
    }
}

/// Total width of `controls` laid out with 6px gaps.
pub(in crate::view) fn controls_width(controls: &[El]) -> f32 {
    controls.iter().map(fixed_w).sum::<f32>() + 6.0 * controls.len().saturating_sub(1) as f32
}

/// A settings row whose controls are buttons or a field: growing label, controls pinned right
/// (stacked under the label when the pane is narrow). Controls must have fixed widths.
pub(in crate::view) fn settings_action_row(
    cols: SettingsCols,
    title: &str,
    description: &str,
    controls: Vec<El>,
) -> El {
    let (title, description) = (tr(title), tr(description));
    let controls_w = controls_width(&controls);
    let desc_w = if cols.stacked {
        (cols.content_w - 16.0).max(80.0)
    } else {
        (cols.content_w - controls_w - 16.0 - 8.0).max(80.0)
    };
    let label = settings_label_col(
        &title,
        fit_text(&description, FS_LABEL, desc_w, false),
        label_h(),
        4.0,
    );
    let group = row().gap(6.0).align(Align::Center).children(controls);
    if cols.stacked {
        col()
            .size(Size::Grow(1.0), Size::Fixed(stacked_h()))
            .align(Align::Start)
            .gap(8.0)
            .padding(Edges::xy(0.0, 9.0))
            .child(label)
            .child(group.size(Size::Fixed(controls_w), Size::Fixed(34.0)))
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(row_h()))
            .align(Align::Center)
            .gap(16.0)
            .child(label)
            .child(group.size(Size::Fixed(controls_w), Size::Fixed(34.0)))
    }
}

/// Gives the first row after a pane's leading group marker its search anchor (panes built from
/// lists, such as Plugins and Shortcuts, anchor their first row).
pub(in crate::view) fn anchor_first_row(
    state: &State,
    key_prefix: &str,
    anchor: &str,
    rows: Vec<El>,
) -> Vec<El> {
    rows.into_iter()
        .enumerate()
        .map(|(index, el)| {
            if index == 1 {
                anchored(state, key_prefix, anchor, el)
            } else {
                el
            }
        })
        .collect()
}
