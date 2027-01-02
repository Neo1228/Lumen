//! Tab strip of a split group: tab pills with drag-and-drop, the overflow menu and the strip controls.

use crate::icons::{self, AppIcon};
use crate::tabs::TabKind;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{
    distribute_tab_widths, fit_text_exact, fit_text_weight, tab_desired_width, tab_title_width,
    text_width,
};
use crate::view::theme::{
    ALPHA_HOVER_STRONG, ALPHA_SECONDARY, ALPHA_SUBDUED, ALPHA_TRACK, CONTROL_COMPACT, FS_CAPTION,
    FS_SMALL, ICON_MD, ICON_SM, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, dim, edges, fg_text,
    muted, tab_active_for,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{fixed_label, is_hovered, spacer};
use lumen_i18n::Arg;

pub(in crate::view) fn group_tab_meta(
    state: &State,
    kind: &TabKind,
) -> Option<(String, String, AppIcon)> {
    match kind {
        TabKind::Settings => Some((tr("tab.settings"), "settings".to_owned(), AppIcon::Settings)),
        TabKind::Inbox => Some((tr("tab.inbox"), "inbox".to_owned(), AppIcon::Inbox)),
        TabKind::Tasks => Some((tr("tab.tasks"), "tasks".to_owned(), AppIcon::ListChecks)),
        TabKind::PullRequest => Some((
            tr("tab.pull_request"),
            "pull_request".to_owned(),
            AppIcon::GitBranch,
        )),
        TabKind::Terminal => Some((
            state.terminal_tab_label(),
            "terminal".to_owned(),
            AppIcon::Terminal,
        )),
        TabKind::Session(id) => state
            .sessions()
            .iter()
            .find(|session| &session.id == id)
            .map(|session| {
                (
                    State::display_session_title(&session.title),
                    format!("session.{id}"),
                    AppIcon::MessageSquare,
                )
            }),
        TabKind::Diff => Some((
            state.diff_tab_title(),
            "diff".to_owned(),
            AppIcon::GitCompareArrows,
        )),
        TabKind::Browser => Some((tr("tab.browser"), "browser".to_owned(), AppIcon::Globe)),
        TabKind::Editor(path) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            Some((
                name.to_owned(),
                format!("editor.{path}"),
                crate::view::inspector::files::file_icon(name),
            ))
        }
    }
}

/// How many 88px pills (plus the `+N` chip and the two controls) fit in `width`.
fn group_max_tabs(total_tabs: usize, width: f32) -> usize {
    let mut max_tabs = 1usize;
    for k in 1..=total_tabs {
        let hidden_k = total_tabs.saturating_sub(k);
        let overflow_k = if hidden_k > 0 {
            (text_width(&format!("+{hidden_k}"), FS_CAPTION, false) + 14.0).max(26.0)
        } else {
            0.0
        };
        let hidden_flag = if hidden_k > 0 { 1.0 } else { 0.0 };
        let children = k as f32 + hidden_flag + 3.0;
        let gaps = (children - 1.0).max(0.0) * 6.0;
        let overhead = 12.0 + 48.0 + overflow_k + gaps;
        if k as f32 * 88.0 + overhead <= width {
            max_tabs = k;
        } else {
            break;
        }
    }
    max_tabs
}

pub(in crate::view) fn group_tab_strip(
    state: &State,
    group_id: u32,
    width: f32,
    model: &crate::tabs::TabModel,
    base: Color,
) -> El {
    let max_tabs = group_max_tabs(model.tabs.len().max(1), width);
    let (visible, hidden) = model.visible_window(&model.active, max_tabs);
    let metas: Vec<(TabKind, String, String, AppIcon)> = visible
        .iter()
        .filter_map(|kind| {
            group_tab_meta(state, kind).map(|(title, key_id, icon)| {
                let title = state.tab_title_override(kind).map_or(title, str::to_owned);
                (kind.clone(), title, key_id, icon)
            })
        })
        .collect();
    let overflow_label = (hidden > 0).then(|| format!("+{hidden}"));
    let overflow_w = overflow_label
        .as_deref()
        .map(|label| (text_width(label, FS_CAPTION, false) + 14.0).max(26.0))
        .unwrap_or(0.0);
    let hidden_flag = if hidden > 0 { 1.0 } else { 0.0 };
    let gaps = (metas.len() as f32 + hidden_flag + 2.0) * 6.0;
    let available = (width - 12.0 - 48.0 - overflow_w - gaps).max(0.0);
    let desired: Vec<f32> = metas
        .iter()
        .map(|(kind, title, _, _)| {
            // Whole pixels up: the pill widths are floored below, and a fraction short of the
            // title elides it.
            let want = tab_desired_width(title, &model.active == kind).ceil();
            if model.is_pinned(kind) {
                want.min(96.0)
            } else {
                want
            }
        })
        .collect();
    let widths: Vec<f32> = distribute_tab_widths(&desired, available)
        .into_iter()
        .map(f32::floor)
        .collect();
    let mut strip = row()
        .key(format!("tabs.group.{group_id}"))
        .role("tablist")
        .label(tr("shell.tabs.tabs"))
        .size(
            Size::Fixed(width),
            Size::Fixed(crate::theme_tokens::TAB_STRIP_H - 1.0),
        )
        .fill(base)
        .padding(edges(SPACE_SM, SPACE_XS, SPACE_SM, SPACE_XS))
        .gap(SPACE_SM)
        .align(Align::Center)
        .clip();
    for (index, (kind, raw_title, key_id, leading)) in metas.into_iter().enumerate() {
        let tab_w = widths.get(index).copied().unwrap_or(88.0);
        let pill = GroupTab {
            group_id,
            kind,
            raw_title,
            key_id,
            leading,
            tab_w,
        };
        strip = strip.child(group_tab_pill(state, model, base, pill));
    }
    if let Some(label) = overflow_label {
        strip = strip.child(group_tab_overflow(
            state, group_id, hidden, &label, overflow_w,
        ));
    }
    let (axis_button, close_button) = group_strip_controls(state, group_id, model);
    strip.child(spacer()).child(axis_button).child(close_button)
}

/// One visible tab of a split group's strip.
struct GroupTab {
    group_id: u32,
    kind: TabKind,
    raw_title: String,
    key_id: String,
    leading: AppIcon,
    tab_w: f32,
}

fn group_tab_pill(state: &State, model: &crate::tabs::TabModel, base: Color, pill: GroupTab) -> El {
    let GroupTab {
        group_id,
        kind,
        raw_title,
        key_id,
        leading,
        tab_w,
    } = pill;
    let active = model.active == kind;
    let tab_key = format!("dock.{group_id}.tab.{key_id}");
    let close_key = format!("dock.{group_id}.close.{key_id}");
    let weight = if active {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    let title = fit_text_weight(&raw_title, FS_SMALL, (tab_w - 60.0).max(0.0), weight);
    let hovered = is_hovered(state, &tab_key);
    let close_hovered = is_hovered(state, &close_key);
    let drag = state.tab_drag();
    let dragging = drag.drag_group == group_id && drag.dragging == Some(&kind);
    let drop_target = drag.drop_group == group_id && drag.drop_target == Some(&kind);
    let mut tab = row()
        .size(
            Size::Fixed(tab_w),
            Size::Fixed(lumen_framework::scale::CONTROL),
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .clip();
    if active {
        tab = tab.fill(tab_active_for(base));
    } else if hovered || dragging || close_hovered {
        tab = tab.fill(t().hover);
    }
    if drop_target {
        let bar_x = if drag.drag_group == group_id {
            let from = model.tabs.iter().position(|t| Some(t) == drag.dragging);
            let to = model.tabs.iter().position(|t| t == &kind);
            match (from, to) {
                (Some(from), Some(to)) if from < to => tab_w - 2.0,
                _ => 0.0,
            }
        } else {
            0.0
        };
        tab = tab.child(tab_drop_bar(bar_x));
    }
    let select_kind = kind.clone();
    let close_kind = kind.clone();
    let close = (active || hovered || dragging || close_hovered).then(|| {
        tab_close_button(
            close_key.clone(),
            &raw_title,
            close_hovered,
            active,
            move |s: &mut State| s.close_group_tab(group_id, &close_kind),
        )
    });
    let placeholder_title = raw_title.clone();
    if let Some(color) = model.color_of(&kind) {
        tab = tab.child(tab_color_bar(tab_w, color));
    }
    let unsaved = close.is_none()
        && kind
            .editor_path()
            .and_then(|path| state.editor_tab_info(path))
            .is_some_and(|info| info.dirty);
    tab.key(tab_key)
        .role("tab")
        .control()
        .label(raw_title)
        .selected(active)
        .focusable(true)
        .on_press(move |s: &mut State| s.select_group_tab(group_id, &select_kind))
        .child(tab_label_row(leading, &title, active))
        .child(close.unwrap_or_else(|| {
            if unsaved {
                return tab_dirty_dot();
            }
            tab_close_placeholder(close_key, &placeholder_title, move |s: &mut State| {
                s.close_group_tab(group_id, &kind);
            })
        }))
}

/// Accent colour of palette entry `index` (the order of the tab menu's colour names).
pub(super) fn tab_palette_color(index: u8) -> Color {
    const PALETTE: [(u8, u8, u8); 8] = [
        (239, 68, 68),
        (249, 115, 22),
        (234, 179, 8),
        (34, 197, 94),
        (59, 130, 246),
        (168, 85, 247),
        (236, 72, 153),
        (148, 163, 184),
    ];
    let (r, g, b) = PALETTE
        .get(usize::from(index))
        .copied()
        .unwrap_or(PALETTE[7]);
    Color::rgb(r, g, b)
}

/// The accent line along the foot of a pill the user coloured.
pub(super) fn tab_color_bar(tab_w: f32, index: u8) -> El {
    row()
        .size(Size::Fixed((tab_w - 16.0).max(8.0)), Size::Fixed(2.0))
        .absolute(8.0, lumen_framework::scale::CONTROL - 3.0)
        .fill(tab_palette_color(index))
        .radius(RADIUS_XS)
}

/// The 2px insertion bar shown on the tab a dragged tab would land next to.
pub(super) fn tab_drop_bar(bar_x: f32) -> El {
    row()
        .size(Size::Fixed(2.0), Size::Fixed(LINE_H_SMALL))
        .absolute(bar_x, 4.0)
        .fill(t().accent)
        .radius(RADIUS_XS)
}

/// Icon and title of a tab pill.
pub(super) fn tab_label_row(leading: AppIcon, title: &str, active: bool) -> El {
    tab_label_row_styled(leading, title, active, false)
}

/// The unsaved-changes dot of a pill, in the slot the close button takes on hover.
pub(super) fn tab_dirty_dot() -> El {
    row()
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .center()
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .radius(RADIUS_XS)
                .fill(fg_u8(ALPHA_SECONDARY)),
        )
}

/// The pin shown in a pinned pill's close slot until the pill is hovered.
pub(super) fn tab_pin_glyph(active: bool) -> El {
    row()
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .center()
        .child(El::icon(
            icons::svg(AppIcon::Pin),
            ICON_SM,
            if active { muted() } else { dim() },
        ))
}

/// Like [`tab_label_row`] with an italic title for a preview tab.
pub(super) fn tab_label_row_styled(
    leading: AppIcon,
    title: &str,
    active: bool,
    italic: bool,
) -> El {
    let foreground = if active { t().text } else { t().text_muted };
    row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(lumen_framework::scale::CONTROL),
        )
        .padding(Edges::xy(0.0, 0.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .child(El::icon(icons::svg(leading), ICON_SM, foreground))
        .child(
            El::text(title.to_owned(), FS_SMALL, foreground)
                .then_if(active, El::medium)
                .then_if(italic, El::italic)
                .size(
                    Size::Fixed(tab_title_width(title, active)),
                    Size::Fixed(LINE_H_SMALL),
                ),
        )
}

/// The close glyph of a pill in a 24px hit target, revealed on hover, drag and for the active tab.
pub(super) fn tab_close_button(
    key: String,
    raw_title: &str,
    close_hovered: bool,
    active: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .radius(RADIUS_SM)
        .center()
        .role("button")
        .control()
        .label(tr_args(
            "shell.tabs.close_tab",
            &[("title", Arg::Str(raw_title))],
        ))
        .focusable(true)
        .then_if(close_hovered, |el| {
            el.fill(if t().dark {
                crate::view::brand::white(26)
            } else {
                crate::view::brand::black(20)
            })
        })
        .on_press(on_press)
        .child(El::icon(
            icons::svg(AppIcon::Close),
            ICON_SM,
            if close_hovered {
                fg_text()
            } else if active {
                muted()
            } else {
                dim()
            },
        ))
}

/// Keeps the pill's width stable while its close button is hidden, but stays in the keyboard
/// tab order so focus-visible can reveal and close an inactive tab.
pub(super) fn tab_close_placeholder(
    key: String,
    raw_title: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .radius(RADIUS_SM)
        .center()
        .role("button")
        .control()
        .label(tr_args(
            "shell.tabs.close_tab",
            &[("title", Arg::Str(raw_title))],
        ))
        .focusable(true)
        .on_press(on_press)
        .child(El::icon(
            icons::svg(AppIcon::Close),
            ICON_SM,
            Color::TRANSPARENT,
        ))
}

/// The `+N` chip that cycles to the tabs hidden by the strip width.
fn group_tab_overflow(
    state: &State,
    group_id: u32,
    hidden: usize,
    label: &str,
    overflow_w: f32,
) -> El {
    let overflow_key = format!("dock.{group_id}.overflow");
    let hovered = is_hovered(state, &overflow_key);
    crate::view::widgets::press::Pressable::new(
        overflow_key,
        tr_args("shell.tabs.show_more", &[("n", Arg::Usize(hidden))]),
    )
    .build(
        row()
            .size(
                Size::Fixed(overflow_w),
                Size::Fixed(lumen_framework::scale::CONTROL),
            )
            .radius(RADIUS_MD)
            .center()
            .then_if(hovered, |el| el.fill(t().hover))
            .child(fixed_label(label, FS_CAPTION, muted(), LINE_H_SMALL)),
        move |s: &mut State| s.cycle_group_tab(group_id, 1),
    )
}

/// Toggle-orientation and close-pane buttons at the end of a group strip.
fn group_strip_controls(state: &State, group_id: u32, model: &crate::tabs::TabModel) -> (El, El) {
    let axis_icon = match state
        .dock()
        .parent_axis(group_id)
        .unwrap_or(crate::dock::SplitAxis::Horizontal)
    {
        crate::dock::SplitAxis::Horizontal => AppIcon::Split,
        crate::dock::SplitAxis::Vertical => AppIcon::LayoutPanelLeft,
    };
    let axis_key = format!("dock.{group_id}.axis");
    let close_key = format!("dock.{group_id}.close_group");
    let axis_hovered = is_hovered(state, &axis_key);
    let close_hovered = is_hovered(state, &close_key);
    let group_title = group_tab_meta(state, &model.active)
        .map(|(title, _, _)| title)
        .unwrap_or_else(|| tr("shell.tabs.split_pane"));
    let axis = crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &axis_key,
            &tr("shell.tabs.toggle_split"),
            icons::svg(axis_icon),
        )
        .icon_size(ICON_MD)
        .ink(if axis_hovered { fg_text() } else { muted() })
        .radius(RADIUS_SM),
        move |s: &mut State| s.toggle_group_axis(group_id),
    )
    .then_if(axis_hovered, |el| el.fill(fg_u8(ALPHA_HOVER_STRONG)));
    let close = crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &close_key,
            &tr_args(
                "shell.tabs.close_split",
                &[("title", Arg::Str(&group_title))],
            ),
            icons::svg(AppIcon::Close),
        )
        .icon_size(ICON_MD)
        .ink(if close_hovered { fg_text() } else { muted() })
        .radius(RADIUS_SM),
        move |s: &mut State| s.close_dock_group(group_id),
    )
    .then_if(close_hovered, |el| el.fill(fg_u8(ALPHA_HOVER_STRONG)));
    (axis, close)
}

/// The Ctrl+Tab switcher overlay: open tabs in cycling order, the highlighted row the tab a
/// release would land on.
pub(in crate::view) fn tab_switcher_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let view = state.tab_switcher()?;
    if view.items.is_empty() {
        return None;
    }
    let panel_w = (width - 48.0).clamp(240.0, 360.0);
    let row_h = 24.0;
    let max_rows = 9usize;
    let visible = view.items.len().min(max_rows);
    let start = if view.selected >= visible {
        view.selected + 1 - visible
    } else {
        0
    };
    let panel_h = CONTROL_COMPACT + visible as f32 * row_h + 2.0 * SPACE_XS;
    let inner_w = panel_w - 8.0;
    let mut panel = col()
        .key("tab.switcher")
        .role("listbox")
        .label(tr("overlays.switch_tabs"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(((width - panel_w) / 2.0).max(4.0), (height * 0.12).max(8.0))
        .layer(3)
        .fill(t().surface_raised)
        .border(fg_u8(ALPHA_SUBDUED), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_XS, SPACE_XS))
        .gap(0.0)
        .clip();
    panel = panel.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .padding(Edges::xy(SPACE_SM, 0.0))
            .align(Align::Center)
            .child(
                El::text(tr("overlays.switch_tab"), FS_CAPTION, muted())
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            ),
    );
    for (offset, item) in view.items.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let selected = index == view.selected;
        let mut tab_row = row()
            .key(format!("tab.switcher.row.{index}"))
            .role("option")
            .control()
            .label(item.label.clone())
            .checked(selected)
            .size(Size::Fixed(inner_w), Size::Fixed(row_h))
            .padding(Edges::xy(SPACE_SM, 0.0))
            .gap(SPACE_SM)
            .radius(RADIUS_XS)
            .align(Align::Center);
        if selected {
            tab_row = tab_row
                .fill(fg_u8(ALPHA_TRACK))
                .border(fg_u8(ALPHA_SUBDUED), 1.0);
        }
        let label_w = (inner_w - 24.0).max(40.0);
        let mut label_el = if selected {
            El::text(
                fit_text_exact(&item.label, FS_SMALL, label_w, true),
                FS_SMALL,
                fg_text(),
            )
            .medium()
        } else {
            El::text(
                fit_text_exact(&item.label, FS_SMALL, label_w, false),
                FS_SMALL,
                muted(),
            )
        };
        if item.preview {
            label_el = label_el.italic();
        }
        tab_row = tab_row.child(label_el.size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)));
        if !item.detail.is_empty() {
            tab_row = tab_row.child(
                El::text(
                    fit_text_exact(&item.detail, FS_CAPTION, (inner_w * 0.32).max(30.0), false),
                    FS_CAPTION,
                    dim(),
                )
                .size(
                    Size::Fixed((inner_w * 0.32).max(30.0)),
                    Size::Fixed(LINE_H_SMALL),
                ),
            );
        }
        if item.dirty {
            tab_row = tab_row.child(
                row()
                    .size(Size::Fixed(6.0), Size::Fixed(6.0))
                    .radius(RADIUS_XS)
                    .fill(t().accent),
            );
        }
        panel = panel.child(tab_row);
    }
    Some(panel)
}
