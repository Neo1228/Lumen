//! Row and group builders of the Settings page: toggle, switch, info and label rows, group markers and cards.

use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    CARD_PAD_X_PX, CARD_RADIUS_PX, DESC_FS_PX, DESC_LINE_H_PX, GROUP_GAP_PX, GROUP_HEADING_FS_PX,
    GROUP_HEADING_H_PX, GROUP_SPACING_PX, LABEL_H_COMFORTABLE_PX, LABEL_H_COMPACT_PX,
    ROW_H_COMFORTABLE_PX, ROW_H_COMPACT_PX, ROW_MIN_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::select::{self, FS_TITLE};
use crate::view::text::{slug, text_width_px, text_width_px_weight, wrap_to_width};
use crate::view::theme::ICON_LG;
use crate::view::theme::{ALPHA_SOFT, divider, fg_text, muted};
use crate::view::widgets::{
    blank, fixed_label, fixed_label_semibold, hairline, segment_group_height, segment_group_locked,
    segment_group_natural_width, switch_control, switch_control_disabled,
};
use std::cell::Cell;

thread_local! {
    static COMPACT: Cell<bool> = const { Cell::new(false) };
    static CONTENT_W: Cell<f32> = const { Cell::new(560.0) };
}

/// Explicit Settings row geometry. New row specs take it directly; the compatibility shims
/// below read the current context stored by the page entry point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::view) struct SettingsCtx {
    pub compact: bool,
    pub content_w: f32,
}

impl Default for SettingsCtx {
    fn default() -> Self {
        Self {
            compact: false,
            content_w: 560.0,
        }
    }
}

impl SettingsCtx {
    pub(in crate::view) fn current() -> Self {
        Self {
            compact: compact(),
            content_w: content_w(),
        }
    }

    pub(in crate::view) fn row_h(self) -> f32 {
        if self.compact {
            ROW_H_COMPACT_PX
        } else {
            ROW_H_COMFORTABLE_PX
        }
    }

    pub(in crate::view) fn label_h(self) -> f32 {
        if self.compact {
            LABEL_H_COMPACT_PX
        } else {
            LABEL_H_COMFORTABLE_PX
        }
    }

    pub(in crate::view) fn pad_y(self) -> f32 {
        ((self.row_h() - self.label_h()) / 2.0).max(if self.compact { 5.0 } else { 9.0 })
    }
}

/// Set the card content width of the Settings rows built after this call (rows without a
/// [`SettingsCols`] argument wrap their description at it).
pub(in crate::view) fn set_content_width(width: f32) {
    CONTENT_W.with(|cell| cell.set(width));
}

fn content_w() -> f32 {
    CONTENT_W.with(Cell::get)
}

/// Card content width of the page being built: no control may be wider than it.
pub(in crate::view) fn page_content_w() -> f32 {
    content_w()
}

/// Set the row density of the Settings page rows built after this call.
pub(in crate::view) fn set_compact_density(compact: bool) {
    COMPACT.with(|cell| cell.set(compact));
}

fn compact() -> bool {
    COMPACT.with(Cell::get)
}

/// Standard settings row height (59 comfortable, 51 compact).
fn row_h() -> f32 {
    SettingsCtx::current().row_h()
}

/// Column geometry shared by every settings row on a page.
#[derive(Clone, Copy)]
pub(in crate::view) struct SettingsCols {
    pub(in crate::view) stacked: bool,
    pub(in crate::view) content_w: f32,
    #[allow(dead_code, reason = "kept for panes that size their own label column")]
    pub(in crate::view) label_w: f32,
    /// `size="sm"` segmented control (`px-2.5 py-0.5 text-xs`).
    pub(in crate::view) small: bool,
}

/// Vertical padding of a row whose label block is `label_h()` tall (59 row, 41 label).
fn pad_y() -> f32 {
    SettingsCtx::current().pad_y()
}

/// Shortest row: one without a description sits on a single line (`py-2`).
fn single_line_h() -> f32 {
    ROW_MIN_H_PX
}

/// A row title over its wrapped description: the title is a 14px medium line, the description
/// wraps at `width` onto as many 12.5px muted lines as it needs. Returns the block and its height.
pub(in crate::view) fn label_block(
    title: &str,
    description: &str,
    width: f32,
    grow: bool,
) -> (El, f32) {
    let lines: Vec<String> = if description.trim().is_empty() {
        Vec::new()
    } else {
        wrap_to_width(description, DESC_FS_PX, width.max(60.0), false)
    };
    // The title wraps too: a saved host or command label is the user's own text and can be long.
    let title_lines = wrap_to_width(title, TITLE_FS_PX, width.max(60.0), true);
    let mut height = TITLE_LINE_H_PX * title_lines.len().max(1) as f32;
    if !lines.is_empty() {
        height += 4.0 + DESC_LINE_H_PX * lines.len() as f32;
    }
    let mut block = col()
        .size(
            if grow {
                Size::Grow(1.0)
            } else {
                Size::Fixed(width)
            },
            Size::Fixed(height),
        )
        .justify(Justify::Center)
        .gap(4.0);
    let mut title_col = col().size(
        Size::Fixed(width),
        Size::Fixed(TITLE_LINE_H_PX * title_lines.len().max(1) as f32),
    );
    let mut desc_col = col().size(
        Size::Fixed(width),
        Size::Fixed(DESC_LINE_H_PX * lines.len() as f32),
    );
    // `fit_content` estimates a Latin cell at 0.58 em, which runs a little short of the shaped
    // run: measure the lines instead (the widest weight, so a medium title always fits).
    for line in title_lines {
        let w = text_width_px(&line, TITLE_FS_PX, true) + 1.0;
        title_col = title_col.child(
            El::text(line, TITLE_FS_PX, fg_text())
                .medium()
                .size(Size::Fixed(w), Size::Fixed(TITLE_LINE_H_PX)),
        );
    }
    for line in lines {
        let w = text_width_px(&line, DESC_FS_PX, false) + 1.0;
        desc_col = desc_col.child(
            El::text(line, DESC_FS_PX, muted()).size(Size::Fixed(w), Size::Fixed(DESC_LINE_H_PX)),
        );
    }
    block = block.child(title_col);
    if !description.trim().is_empty() {
        block = block.child(desc_col);
    }
    (block, height)
}

/// Flex base width of the label column (`basis-32`): below this the wrapping flex row moves the
/// control under the label.
const MIN_LABEL_W_PX: f32 = 128.0;
/// Gap between the label column and the control (`gap-x-4`).
const LABEL_CONTROL_GAP_PX: f32 = 16.0;

/// The shared row frame: a wrapping label (title over its description) at the left and a control
/// of its own natural size at the right. The label takes the width the control leaves; when
/// less than [`MIN_LABEL_W_PX`] is left the control moves under the label. The height follows
/// the content.
pub(in crate::view) fn settings_control_row(
    cols: SettingsCols,
    title: &str,
    description: &str,
    control: El,
    control_w: f32,
    control_h: f32,
) -> El {
    let content_w = cols.content_w;
    let beside_w = content_w - control_w - LABEL_CONTROL_GAP_PX;
    let min_h = if description.trim().is_empty() {
        single_line_h()
    } else {
        row_h()
    };
    if cols.stacked || beside_w < MIN_LABEL_W_PX {
        let (label, label_height) = label_block(title, description, content_w, true);
        let pad = pad_y();
        let height = (label_height + 8.0 + control_h + 2.0 * pad).max(row_h());
        return col()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Start)
            .justify(Justify::Center)
            .gap(8.0)
            .child(label.size(Size::Fixed(content_w), Size::Fixed(label_height)))
            .child(control);
    }
    let (label, label_height) = label_block(title, description, beside_w, true);
    let height = min_h
        .max(label_height + 2.0 * pad_y())
        .max(control_h + 16.0);
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .gap(LABEL_CONTROL_GAP_PX)
        .child(label)
        .child(control)
}

/// A row the reference wraps in an extra `py-2` (its content stays centred): `dy` taller.
pub(in crate::view) fn taller(mut row_el: El, dy: f32) -> El {
    if let Size::Fixed(h) = row_el.style.height {
        row_el.style.height = Size::Fixed(h + dy);
    }
    row_el
}

/// A list entry row (text column, then status and buttons). Side by side while the text column
/// keeps at least [`MIN_ENTRY_TEXT_W_PX`]; otherwise the buttons move to their own line under
/// the text so no run is squeezed to nothing. `text` receives the width its column may use.
pub(in crate::view) fn list_entry_row(
    content_w: f32,
    row_h: f32,
    text_h: f32,
    text: impl FnOnce(f32) -> El,
    trailing: Vec<El>,
) -> El {
    let inner = (content_w - 40.0).max(60.0);
    let trailing_w: f32 = trailing
        .iter()
        .map(|el| match el.style.width {
            Size::Fixed(w) => w,
            _ => 0.0,
        })
        .sum::<f32>()
        + 6.0 * trailing.len() as f32;
    let side = inner - trailing_w;
    if side >= MIN_ENTRY_TEXT_W_PX {
        return row()
            .size(Size::Grow(1.0), Size::Fixed(row_h))
            .align(Align::Center)
            .gap(6.0)
            .padding(Edges::xy(20.0, 0.0))
            .child(text(side))
            .children(trailing);
    }
    col()
        .size(Size::Grow(1.0), Size::Fixed(text_h + 6.0 + 28.0 + 16.0))
        .justify(Justify::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
        .child(text(inner))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(28.0))
                .align(Align::Center)
                .justify(Justify::End)
                .gap(6.0)
                .children(trailing),
        )
}

/// Narrowest text column of a list entry that stays beside its buttons.
const MIN_ENTRY_TEXT_W_PX: f32 = 120.0;

pub(in crate::view) fn settings_toggle_row<T: Copy + 'static>(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    options: &[(&str, &str, bool, T)],
    key_prefix: &str,
    action: fn(&mut State, T),
) -> El {
    settings_toggle_row_locked(
        state,
        cols,
        title,
        description,
        options,
        key_prefix,
        action,
        &[],
    )
}

/// [`settings_toggle_row`] with the options marked in `locked` shown as managed.
#[allow(
    clippy::too_many_arguments,
    reason = "the row's arguments plus the lock of each option"
)]
pub(in crate::view) fn settings_toggle_row_locked<T: Copy + 'static>(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    options: &[(&str, &str, bool, T)],
    key_prefix: &str,
    action: fn(&mut State, T),
    locked: &[bool],
) -> El {
    let small = cols.small;
    let (title, description) = (tr(title), tr(description));
    let labels: Vec<String> = options.iter().map(|&(label, ..)| tr(label)).collect();
    let options: Vec<(&str, &str, bool, T)> = options
        .iter()
        .zip(&labels)
        .map(|(&(_, key, selected, value), label)| (label.as_str(), key, selected, value))
        .collect();
    // The group takes its natural width, wrapping its options only when even a whole row is
    // not wide enough.
    let natural = segment_group_natural_width(&options, small);
    let max_w = (cols.content_w - 8.0).max(select::TRIGGER_CHROME_W + 12.0);
    let control_w = natural.min(max_w);
    let group_h = segment_group_height(&options, control_w, small);
    let group = segment_group_locked(
        state, &title, &options, control_w, key_prefix, small, action, locked,
    );
    settings_control_row(cols, &title, &description, group, control_w, group_h)
}

/// Options of a select: label, element key, selected flag and value.
type SelectOptions<'a, T> = &'a [(&'a str, &'a str, bool, T)];

/// A row whose choices live behind a compact select: a one-line trigger showing the current
/// choice and a chevron. Pressing it opens a floating list under the trigger (drawn by
/// [`super::select`]); choosing a row applies it and closes the list.
#[allow(
    clippy::too_many_arguments,
    reason = "the row mirrors settings_toggle_row with a stable select id"
)]
pub(in crate::view) fn settings_select_row<T: Copy + Send + Sync + 'static>(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    options: SelectOptions<'_, T>,
    select_id: &'static str,
    key_prefix: &str,
    action: fn(&mut State, T),
) -> El {
    let (title, description) = (tr(title), tr(description));
    // Language names are written in their own script and are never translated.
    let labels: Vec<String> = options
        .iter()
        .map(|&(label, ..)| {
            if select_id == "language" {
                label.to_owned()
            } else {
                tr(label)
            }
        })
        .collect();
    let options: Vec<(&str, &str, bool, T)> = options
        .iter()
        .zip(&labels)
        .map(|(&(_, key, selected, value), label)| (label.as_str(), key, selected, value))
        .collect();
    let selected_label = options
        .iter()
        .find(|&&(_, _, selected, _)| selected)
        .map(|&(label, ..)| label.to_owned())
        .or_else(|| options.first().map(|&(label, ..)| label.to_owned()))
        .unwrap_or_default();
    // Like the reference select trigger (`w-fit`), the box follows the current value.
    let selected_w = text_width_px_weight(
        &selected_label,
        FS_TITLE,
        lumen_framework::FontWeight::Medium,
    );
    let max_w = (cols.content_w - 8.0).max(select::TRIGGER_CHROME_W + 12.0);
    // The reference's searchable selects (themes, language) are `min-w-[220px]`; the plain
    // value-sized settings triggers are `min-w-32` (128px).
    let floor = if matches!(select_id, "colour-theme" | "language") {
        220.0
    } else {
        128.0
    };
    let full_access_w =
        if select_id == "agent_permission" && selected_label == tr("picker.mode.full") {
            22.0
        } else {
            0.0
        };
    let control_w = (selected_w + full_access_w + select::TRIGGER_CHROME_W)
        .max(floor)
        .min(max_w)
        .round();
    let open = state.settings_ui().open_select() == Some(select_id);
    let trigger = select::trigger(
        state,
        key_prefix,
        select_id,
        &title,
        &selected_label,
        control_w,
        open,
    );
    if open {
        let entries: Vec<select::Entry> = options
            .iter()
            .map(|&(label, key, selected, value)| select::Entry {
                label: label.to_owned(),
                key: format!("{key_prefix}{key}"),
                selected,
                action: std::sync::Arc::new(move |s: &mut State| action(s, value)),
            })
            .collect();
        select::open_panel(state, key_prefix, select_id, &title, control_w, entries);
    }
    settings_control_row(
        cols,
        &title,
        &description,
        trigger,
        control_w,
        select::TRIGGER_H,
    )
}

/// A row whose control looks like a select but opens something else (a picker dialog) when
/// pressed. `label` is the current value.
pub(in crate::view) fn settings_picker_row(
    state: &State,
    cols: SettingsCols,
    title: &str,
    description: &str,
    label: &str,
    key: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let (title, description) = (tr(title), tr(description));
    let width = (text_width_px_weight(label, FS_TITLE, lumen_framework::FontWeight::Medium)
        + select::TRIGGER_CHROME_W)
        .max(128.0)
        .min((cols.content_w - 8.0).max(120.0))
        .round();
    let control = select::button(state, key, &title, label, width, false).on_press(on_press);
    settings_control_row(
        cols,
        &title,
        &description,
        control,
        width,
        select::TRIGGER_H,
    )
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
    let control = switch_control(state, key, &title, on, action)
        .access(lumen_framework::AccessInfo::default().with_description(description.clone()));
    // The reference's switch sits in a 25px line box, 2.5px above the row's centre.
    let control = col()
        .size(Size::Fixed(36.0), Size::Fixed(25.0))
        .child(control);
    settings_control_row(cols, &title, &description, control, 36.0, 25.0)
}

/// A switch row with an optional 16px leading icon and a disabled (dimmed, inert) control.
#[allow(clippy::too_many_arguments)]
pub(in crate::view) fn settings_switch_row_ex(
    state: &State,
    cols: SettingsCols,
    icon: Option<crate::icons::AppIcon>,
    title: &str,
    description: &str,
    on: bool,
    key: &str,
    disabled: bool,
    action: fn(&mut State, bool),
) -> El {
    let (title, description) = (tr(title), tr(description));
    let title_label = title.clone();
    let control = if disabled {
        switch_control_disabled(state, key, &title_label, on)
    } else {
        switch_control(state, key, &title_label, on, action)
    }
    .access(lumen_framework::AccessInfo::default().with_description(description.clone()));
    let control = col()
        .size(Size::Fixed(36.0), Size::Fixed(25.0))
        .child(control);
    let content_w = cols.content_w;
    let beside_w = content_w - 36.0 - LABEL_CONTROL_GAP_PX;
    let min_h = if description.trim().is_empty() {
        single_line_h()
    } else {
        row_h()
    };
    let label_for = |width: f32, grow: bool| -> (El, f32) {
        let Some(icon) = icon else {
            return label_block(&title, &description, width, grow);
        };
        let title_w = (width - 24.0).max(40.0);
        let title_lines = wrap_to_width(&title, TITLE_FS_PX, title_w, true);
        let lines: Vec<String> = if description.trim().is_empty() {
            Vec::new()
        } else {
            wrap_to_width(&description, DESC_FS_PX, width.max(60.0), false)
        };
        let title_h = TITLE_LINE_H_PX * title_lines.len().max(1) as f32;
        let mut height = title_h;
        if !lines.is_empty() {
            height += 4.0 + DESC_LINE_H_PX * lines.len() as f32;
        }
        let mut title_col = col().size(Size::Fixed(title_w), Size::Fixed(title_h));
        for line in &title_lines {
            let w = (text_width_px(line, TITLE_FS_PX, true) + 1.0).min(title_w);
            title_col = title_col.child(
                El::text(line.clone(), TITLE_FS_PX, fg_text())
                    .medium()
                    .size(Size::Fixed(w), Size::Fixed(TITLE_LINE_H_PX)),
            );
        }
        let icon_el = El::icon(crate::icons::svg(icon), ICON_LG, muted())
            .size(Size::Fixed(16.0), Size::Fixed(16.0));
        let title_row = row()
            .size(Size::Fixed(width), Size::Fixed(title_h.max(20.0)))
            .align(Align::Center)
            .gap(8.0)
            .child(icon_el)
            .child(title_col);
        let mut block = col()
            .size(
                if grow {
                    Size::Grow(1.0)
                } else {
                    Size::Fixed(width)
                },
                Size::Fixed(height.max(20.0)),
            )
            .justify(Justify::Center)
            .gap(4.0)
            .child(title_row);
        if !lines.is_empty() {
            let mut desc_col = col().size(
                Size::Fixed(width),
                Size::Fixed(DESC_LINE_H_PX * lines.len() as f32),
            );
            for line in lines {
                let w = (text_width_px(&line, DESC_FS_PX, false) + 1.0).min(width);
                desc_col = desc_col.child(
                    El::text(line, DESC_FS_PX, muted())
                        .size(Size::Fixed(w), Size::Fixed(DESC_LINE_H_PX)),
                );
            }
            block = block.child(desc_col);
        }
        (block, height.max(20.0))
    };
    let pad = pad_y();
    if cols.stacked || beside_w < MIN_LABEL_W_PX {
        let (label, label_height) = label_for(content_w, true);
        let height = (label_height + 8.0 + 25.0 + 2.0 * pad).max(row_h());
        return col()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Start)
            .justify(Justify::Center)
            .gap(8.0)
            .child(label.size(Size::Fixed(content_w), Size::Fixed(label_height)))
            .child(control);
    }
    let (label, label_height) = label_for(beside_w, true);
    let height = min_h.max(label_height + 2.0 * pad).max(25.0 + 16.0);
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .gap(LABEL_CONTROL_GAP_PX)
        .child(label)
        .child(control)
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
            El::text(tr(&description).to_string(), DESC_FS_PX, muted())
                .fit_content()
                .height(Size::Fixed(DESC_LINE_H_PX)),
        )
}

/// A standard Settings row with a 14px medium label over a wrapping 12.5px muted description
/// (`SettingsRow`, `main.css:4326-4376`) and no control.
pub(in crate::view) fn settings_info_row(title: &str, description: String) -> El {
    let description = tr(&description);
    let (block, label_height) = label_block(&tr(title), &description, content_w(), true);
    let min_h = if description.trim().is_empty() {
        single_line_h()
    } else {
        row_h()
    };
    row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(min_h.max(label_height + 2.0 * pad_y())),
        )
        .align(Align::Center)
        .child(block)
}

/// Placeholder `settings_group_cards` replaces with a group heading and card.
pub(in crate::view) const SETTINGS_GROUP_MARKER: &str = "__settings_group:";

pub(in crate::view) fn settings_group_marker(title: &str) -> El {
    let source = lumen_state::i18n::lookup(title).map_or(title, |message| message.source);
    row()
        .key(format!("{SETTINGS_GROUP_MARKER}{source}")) // i18n-ignore
        .size(Size::Grow(1.0), Size::Fixed(0.0))
}

/// [`settings_group_marker`] with a one-line description under the heading (`text-settings-detail`
/// `text-muted-foreground`, `space-y-1` below the heading).
pub(in crate::view) fn settings_group_marker_desc(title: &str, description: &str) -> El {
    let source = lumen_state::i18n::lookup(title).map_or(title, |message| message.source);
    let key = format!("{SETTINGS_GROUP_MARKER}{source}\u{1f}{description}"); // i18n-ignore
    row().key(key).size(Size::Grow(1.0), Size::Fixed(0.0))
}

/// Marker prefix of a group whose rows are laid out bare under the heading, with no card around
/// them (rows that are already bordered cards, such as the how-to starter buttons).
pub(in crate::view) const SETTINGS_BARE_GROUP_MARKER: &str = "__settings_bare_group:";

/// Like [`settings_group_marker_desc`], but the rows that follow sit directly under the heading
/// and its description, 12px below (`space-y-3`), without a group card.
pub(in crate::view) fn settings_bare_group_marker_desc(title: &str, description: &str) -> El {
    let source = lumen_state::i18n::lookup(title).map_or(title, |message| message.source);
    let key = format!("{SETTINGS_BARE_GROUP_MARKER}{source}\u{1f}{description}"); // i18n-ignore
    row().key(key).size(Size::Grow(1.0), Size::Fixed(0.0))
}

/// Wrap each run of settings rows under a marker in a group card: a `text-settings-heading font-semibold` title (15px on a 21px line), `space-y-3`
/// (12px), then a `rounded-xl border border-border bg-card px-5` card whose rows are split by
/// `border-t border-border`. `shadow-xs` is drawn behind the card by `card_shadow::with_shadow`. Groups sit
/// 40px apart (`SettingsSection.tsx:163` `gap-10`).
pub(in crate::view) fn settings_group_cards(mut page: El, outer_w: f32, key_prefix: &str) -> El {
    let children = std::mem::take(&mut page.children);
    let mut out: Vec<El> = Vec::new();
    let mut group: Option<(String, Vec<El>)> = None;
    let bare = Cell::new(false);
    let untitled = Cell::new(0_usize);
    let flush = |group: &mut Option<(String, Vec<El>)>, out: &mut Vec<El>| {
        let Some((title, rows)) = group.take() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        if bare.replace(false) {
            push_bare_group(out, key_prefix, &title, rows, outer_w);
            return;
        }
        let (title, description) = match title.split_once('\u{1f}') {
            Some((title, description)) => (
                title.to_owned(),
                (!description.is_empty()).then(|| description.to_owned()),
            ),
            None => (title, None),
        };
        let mut slug = slug(&title);
        // Untitled groups of one page share the empty slug: keep their keys unique.
        if title.is_empty() {
            let taken = untitled.get();
            untitled.set(taken + 1);
            if taken > 0 {
                slug = format!("untitled-{taken}");
            }
        }
        let mut card = crate::view::widgets::group_card(
            format!("{key_prefix}settings.card.{slug}"),
            &tr(&title),
            outer_w,
            0.0,
        )
        .padding(Edges::xy(CARD_PAD_X_PX, 1.0));
        let mut card_h = 2.0;
        for (index, row_el) in rows.into_iter().enumerate() {
            if index > 0 {
                card = card.child(hairline(divider(), 1.0));
                card_h += 1.0;
            }
            let mut row_el = row_el;
            if let Size::Fixed(h) = row_el.style.height {
                if index == 0 && h > 50.0 {
                    // The reference's group body is `-mt-px` with a `border-t` on every row, so
                    // the first row's rule is hidden under the card border and the row is 1px
                    // shorter above its content.
                    card_h += h - 1.0;
                    row_el = col()
                        .size(Size::Grow(1.0), Size::Fixed(h - 1.0))
                        .justify(Justify::End)
                        .child(row_el);
                } else {
                    card_h += h;
                }
            }
            card = card.child(row_el);
        }
        card = card.size(Size::Fixed(outer_w), Size::Fixed(card_h));
        // An untitled group (a sub-page body) is a bare card.
        if !title.is_empty() {
            out.push(
                row()
                    .key(format!("{key_prefix}settings.group.{slug}"))
                    .heading(2)
                    .label(tr(&title))
                    .size(Size::Grow(1.0), Size::Fixed(GROUP_HEADING_H_PX))
                    .align(Align::Center)
                    .child(fixed_label_semibold(
                        &tr(&title),
                        GROUP_HEADING_FS_PX,
                        fg_text(),
                        GROUP_HEADING_H_PX,
                    )),
            );
            if let Some(description) = description {
                out.push(blank(4.0));
                // Wrap to the card width: a long description never runs past its column.
                let lines = wrap_to_width(&tr(&description), DESC_FS_PX, outer_w, false);
                let mut desc_col = col().size(
                    Size::Grow(1.0),
                    Size::Fixed(DESC_LINE_H_PX * lines.len().max(1) as f32),
                );
                for line in &lines {
                    desc_col = desc_col.child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX))
                            .align(Align::Center)
                            .child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX)),
                    );
                }
                out.push(desc_col);
            }
            out.push(blank(GROUP_GAP_PX));
        }
        out.push(crate::view::widgets::shadow_card(
            card,
            outer_w,
            card_h,
            CARD_RADIUS_PX,
        ));
        out.push(blank(GROUP_SPACING_PX));
    };
    for child in children {
        let bare_title = child
            .key
            .as_deref()
            .and_then(|key| key.strip_prefix(SETTINGS_BARE_GROUP_MARKER));
        if let Some(title) = bare_title {
            flush(&mut group, &mut out);
            bare.set(true);
            group = Some((title.to_owned(), Vec::new()));
            continue;
        }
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

/// Heading, optional description and the rows of a bare group, with the group spacing after.
fn push_bare_group(out: &mut Vec<El>, key_prefix: &str, title: &str, rows: Vec<El>, outer_w: f32) {
    let (title, description) = match title.split_once('\u{1f}') {
        Some((title, description)) => (
            title.to_owned(),
            (!description.is_empty()).then(|| description.to_owned()),
        ),
        None => (title.to_owned(), None),
    };
    // An untitled bare group only ends the card above it.
    if title.is_empty() {
        out.extend(rows);
        out.push(blank(GROUP_SPACING_PX));
        return;
    }
    out.push(
        row()
            .key(format!("{key_prefix}settings.group.{}", slug(&title)))
            .heading(2)
            .label(tr(&title))
            .size(Size::Grow(1.0), Size::Fixed(GROUP_HEADING_H_PX))
            .align(Align::Center)
            .child(fixed_label_semibold(
                &tr(&title),
                GROUP_HEADING_FS_PX,
                fg_text(),
                GROUP_HEADING_H_PX,
            )),
    );
    if let Some(description) = description {
        out.push(blank(4.0));
        let lines = wrap_to_width(&tr(&description), DESC_FS_PX, outer_w, false);
        let mut desc_col = col().size(
            Size::Grow(1.0),
            Size::Fixed(DESC_LINE_H_PX * lines.len().max(1) as f32),
        );
        for line in &lines {
            desc_col = desc_col.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX))
                    .align(Align::Center)
                    .child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX)),
            );
        }
        out.push(desc_col);
    }
    out.push(blank(GROUP_GAP_PX));
    out.extend(rows);
    out.push(blank(GROUP_SPACING_PX));
}

/// Marks `el` as the row a search result or deep link opens: keyed `settings.row.<anchor>` and,
/// while the highlight lasts, tinted as the target highlight.
pub(in crate::view) fn anchored(state: &State, key_prefix: &str, anchor: &str, el: El) -> El {
    let el = el.key(format!("{key_prefix}settings.row.{anchor}"));
    if state.settings_ui().highlighted(anchor) {
        // The target tint holds for 60% and fades over 3 s ease-out; only the row's own fill
        // animates, its text stays solid.
        el.fill(fg_u8(ALPHA_SOFT))
            .flash(lumen_framework::Flash::settings_target().own_paint())
    } else {
        el
    }
}

/// Width of `el` when it has a fixed one, else 0.
pub(in crate::view) fn fixed_w(el: &El) -> f32 {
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
    let controls_h = controls
        .iter()
        .map(|el| match el.style.height {
            Size::Fixed(h) => h,
            _ => 0.0,
        })
        .fold(24.0, f32::max);
    let group = row()
        .gap(6.0)
        .align(Align::Center)
        .size(Size::Fixed(controls_w), Size::Fixed(controls_h))
        .children(controls);
    settings_control_row(cols, &title, &description, group, controls_w, controls_h)
}

/// A full-row "show more" button with a chevron, keyed `{key_prefix}settings.disclose.{id}`:
/// detail that most visits do not need stays one press away.
pub(in crate::view) fn disclosure_row(
    state: &State,
    key_prefix: &str,
    id: &'static str,
    label: &str,
) -> El {
    let open = state.settings_disclosed(id);
    let key = format!("{key_prefix}settings.disclose.{id}");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let label = tr(label);
    crate::view::widgets::press::Pressable::new(key.clone(), label.clone())
        .access(lumen_framework::AccessInfo::default().with_expanded(open))
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .align(Align::Center)
                .gap(8.0)
                .then_if(hovered, |el| {
                    el.fill(fg_u8(crate::view::theme::ALPHA_ROW_HOVER))
                })
                .child(
                    El::text(label, crate::view::theme::FS_BODY, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                )
                .child(crate::view::widgets::disclosure_chevron(
                    format!("{key}.chevron"),
                    open,
                    16.0,
                    muted(),
                )),
            move |s: &mut State| s.settings_toggle_disclosure(id),
        )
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(block: &El) -> Vec<String> {
        fn walk(el: &El, out: &mut Vec<String>) {
            for child in &el.children {
                match &child.kind {
                    lumen_framework::NodeKind::Text(spec) => out.push(spec.content.clone()),
                    _ => walk(child, out),
                }
            }
        }
        let mut out = Vec::new();
        walk(block, &mut out);
        out
    }

    #[test]
    fn long_descriptions_wrap_instead_of_truncating() {
        let description = "Stop caret blink, pet animation and animated transitions. System follows the OS setting.";
        let (block, height) = label_block("Reduce motion", description, 220.0, true);
        let lines = lines_of(&block);
        assert!(lines.len() >= 4, "{lines:?}");
        assert!(lines.iter().all(|line| !line.contains('…')), "{lines:?}");
        assert_eq!(lines[1..].join(" "), description);
        let expected = TITLE_LINE_H_PX + 4.0 + DESC_LINE_H_PX * (lines.len() - 1) as f32;
        assert_eq!(height, expected);
    }

    #[test]
    fn narrow_rows_put_the_control_under_the_label() {
        let cols = SettingsCols {
            small: false,
            stacked: false,
            content_w: 280.0,
            label_w: 0.0,
        };
        let control = row().size(Size::Fixed(200.0), Size::Fixed(32.0));
        let el = settings_control_row(
            cols,
            "Colour theme",
            "Built-in palette.",
            control,
            200.0,
            32.0,
        );
        assert_eq!(el.children.len(), 2);
        assert!(matches!(el.children[1].style.width, Size::Fixed(w) if w == 200.0));
        // Stacked: label above control, so the row is taller than the beside layout.
        let beside = settings_control_row(
            SettingsCols {
                content_w: 640.0,
                ..cols
            },
            "Colour theme",
            "Built-in palette.",
            row().size(Size::Fixed(200.0), Size::Fixed(32.0)),
            200.0,
            32.0,
        );
        let height = |el: &El| match el.style.height {
            Size::Fixed(h) => h,
            _ => 0.0,
        };
        assert!(height(&el) > height(&beside));
    }
}
