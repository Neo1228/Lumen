//! Tab strip of the primary group: session, settings, inbox and terminal tabs with overflow and the new-tab button.

use crate::icons::{self, AppIcon};
use crate::state::{INBOX_TAB, SETTINGS_TAB};
use crate::tabs::TabKind;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::files::file_icon;
use crate::view::prelude::*;
use crate::view::shell::tabs::{
    tab_close_button, tab_close_placeholder, tab_dirty_dot, tab_drop_bar, tab_label_row_styled,
    tab_pin_glyph,
};
use crate::view::text::{distribute_tab_widths, fit_text_weight, tab_desired_width, text_width};
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_MD, RADIUS_SM,
    TAB_ACTION_W_PX, TAB_GAP_PX, TAB_MIN_W_PX, edges, fg_text, muted, tab_active_for,
};
use crate::view::widgets::is_hovered;
use lumen_i18n::Arg;

pub(in crate::view) fn primary_tab_meta(
    state: &State,
    kind: &TabKind,
) -> Option<(String, String, String, AppIcon)> {
    match kind {
        TabKind::Settings => Some((
            tr("tab.settings"),
            SETTINGS_TAB.to_owned(),
            "tab.settings".to_owned(),
            AppIcon::Settings,
        )),
        TabKind::Inbox => Some((
            tr("tab.inbox"),
            INBOX_TAB.to_owned(),
            "tab.inbox".to_owned(),
            AppIcon::Inbox,
        )),
        TabKind::Tasks => Some((
            tr("tab.tasks"),
            crate::state::TASKS_TAB.to_owned(),
            "tab.tasks".to_owned(),
            AppIcon::ListChecks,
        )),
        TabKind::PullRequest => Some((
            tr("tab.pull_request"),
            crate::state::PULL_REQUEST_TAB.to_owned(),
            "tab.pull_request".to_owned(),
            AppIcon::GitBranch,
        )),
        TabKind::Terminal => Some((
            state.terminal_tab_label(),
            "__terminal__".to_owned(),
            "tab.terminal".to_owned(),
            AppIcon::Terminal,
        )),
        TabKind::Diff => Some((
            state.diff_tab_title(),
            crate::state::DIFF_TAB.to_owned(),
            "tab.diff".to_owned(),
            AppIcon::GitCompareArrows,
        )),
        TabKind::Browser => Some((
            tr("tab.browser"),
            crate::state::BROWSER_TAB.to_owned(),
            "tab.browser".to_owned(),
            AppIcon::Globe,
        )),
        TabKind::Editor(path) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let icon = if state.editor_tab_previewing(path) {
                AppIcon::Eye
            } else {
                file_icon(name)
            };
            Some((
                name.to_owned(),
                format!("{}{path}", crate::state::EDITOR_TAB_PREFIX),
                format!("tab.editor.{path}"),
                icon,
            ))
        }
        TabKind::Session(id) => state
            .sessions()
            .iter()
            .find(|session| &session.id == id)
            .map(|session| {
                (
                    State::display_session_title(&session.title),
                    id.clone(),
                    format!("tab.session.{id}"),
                    AppIcon::MessageSquare,
                )
            }),
    }
}

/// How many 88px pills fit beside the `+` button (and the overflow chip).
fn primary_max_tabs(total_tabs: usize, width: f32) -> usize {
    let mut max_tabs = 1usize;
    for k in 1..=total_tabs {
        let hidden_k = total_tabs.saturating_sub(k);
        let hidden_flag = if hidden_k > 0 { 1.0 } else { 0.0 };
        let children = k as f32 + hidden_flag + 1.0;
        let gaps = (children - 1.0).max(0.0) * TAB_GAP_PX;
        let overhead = TAB_ACTION_W_PX + hidden_flag * TAB_ACTION_W_PX + gaps;
        if k as f32 * TAB_MIN_W_PX + overhead <= width {
            max_tabs = k;
        } else {
            break;
        }
    }
    max_tabs
}

pub(in crate::view) fn session_tabs(state: &State, width: f32, base: Color, origin_x: f32) -> El {
    // Tab width rules: content-sized pills clamped 88..220, shrinking toward the 88px
    // floor when visible pills exceed strip width; overflow hides the rest.
    let max_tabs = primary_max_tabs(state.tabs().tabs.len().max(1), width);
    let (visible, hidden) = state.tabs().visible_window(&state.tabs().active, max_tabs);
    let metas: Vec<(TabKind, (String, String, String, AppIcon))> = visible
        .iter()
        .filter_map(|kind| {
            primary_tab_meta(state, kind).map(|mut meta| {
                if let Some(title) = state.tab_title_override(kind) {
                    meta.0 = title.to_owned();
                }
                (kind.clone(), meta)
            })
        })
        .collect();
    let hidden_flag = if hidden > 0 { 1.0 } else { 0.0 };
    let children = metas.len() as f32 + hidden_flag + 1.0;
    let gaps = (children - 1.0).max(0.0) * TAB_GAP_PX;
    let overhead = TAB_ACTION_W_PX + hidden_flag * TAB_ACTION_W_PX + gaps;
    let available = (width - overhead).max(40.0);
    let desired: Vec<f32> = metas
        .iter()
        .map(|(kind, (raw_title, _, _, _))| {
            let want = tab_desired_width(raw_title, &state.tabs().active == kind);
            if state.tabs().is_pinned(kind) {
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
    // Tab headers: 35px of content plus a 1px bottom border; the 24px pill is centred.
    let mut strip = row()
        .key("tabs.primary")
        .role("tablist")
        .label(tr("shell.tabs.session_tabs"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(crate::theme_tokens::APP_HEADER_H - 1.0),
        )
        .padding(edges(0.0, SPACE_XS, 0.0, SPACE_XS))
        .gap(TAB_GAP_PX)
        .align(Align::Center);
    if hidden > 0 {
        strip = strip.child(primary_tab_overflow(state, hidden));
    }
    let mut plus_x = origin_x;
    if hidden > 0 {
        plus_x += TAB_ACTION_W_PX + TAB_GAP_PX;
    }
    for tab_w in &widths {
        plus_x += tab_w + TAB_GAP_PX;
    }
    for (index, (kind, meta)) in metas.into_iter().enumerate() {
        let tab_w = widths.get(index).copied().unwrap_or(TAB_MIN_W_PX);
        strip = strip.child(primary_tab_pill(state, base, kind, meta, tab_w));
    }
    strip.child(new_tab_button(state, plus_x))
}

fn primary_tab_overflow(state: &State, hidden: usize) -> El {
    let hovered = is_hovered(state, "tab.overflow");
    crate::view::widgets::press::Pressable::new(
        "tab.overflow",
        tr_args("shell.tabs.show_more", &[("n", Arg::Usize(hidden))]),
    )
    .build(
        row()
            .size(Size::Fixed(TAB_ACTION_W_PX), Size::Fixed(CONTROL_COMPACT))
            .radius(RADIUS_SM)
            .then_if(hovered, |el| el.fill(t().hover))
            .center()
            .child(El::text(format!("+{hidden}"), FS_CAPTION, muted()).size(
                Size::Fixed(text_width(&format!("+{hidden}"), FS_CAPTION, false) + 1.0),
                Size::Fixed(LINE_H_SMALL),
            )),
        |s: &mut State| s.cycle_tab(1),
    )
}

fn primary_tab_pill(
    state: &State,
    base: Color,
    kind: TabKind,
    meta: (String, String, String, AppIcon),
    tab_w: f32,
) -> El {
    let (raw_title, key_id, tab_key, leading) = meta;
    let active = state.tabs().active == kind;
    let pinned = state.tabs().is_pinned(&kind);
    let kind_for_info = kind.clone();
    let title_weight = if active {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    let mark = match &kind {
        TabKind::Session(id) => state
            .sessions()
            .iter()
            .position(|session| &session.id == id)
            .and_then(|index| state.session_state(index))
            .and_then(crate::view::shell::workspaces::mark_dot),
        _ => None,
    };
    let mark_w = if mark.is_some() { 10.0 } else { 0.0 };
    let title = fit_text_weight(
        &raw_title,
        FS_SMALL,
        (tab_w - 60.0 - mark_w).max(0.0),
        title_weight,
    );
    let close_id = key_id;
    let close_key = format!("tab.close.{close_id}");
    let hovered = is_hovered(state, &tab_key);
    let close_hovered = is_hovered(state, &close_key);
    let drag = state.tab_drag();
    // Tab keys repeat across panes (`tab.terminal` and `dock.1.tab.terminal`), so a drag in a
    // split pane must not paint the primary strip's tab of the same kind.
    let drop_target =
        drag.drop_group == crate::dock::PRIMARY_GROUP && drag.drop_target == Some(&kind);
    let dragging = drag.drag_group == crate::dock::PRIMARY_GROUP && drag.dragging == Some(&kind);
    // Where the drop bar sits: the tab's trailing edge when the dragged tab comes from before it.
    let drop_bar_x = drop_target.then(|| {
        let from = state
            .tabs()
            .tabs
            .iter()
            .position(|t| Some(t) == drag.dragging);
        let to = state.tabs().tabs.iter().position(|t| t == &kind);
        match (from, to) {
            (Some(from), Some(to)) if from < to => tab_w - 2.0,
            _ => 0.0,
        }
    });
    let mut tab = row()
        .key(tab_key)
        .role("tab")
        .control()
        .label(raw_title.clone())
        .selected(active)
        .focusable(true)
        .size(
            Size::Fixed(tab_w),
            Size::Fixed(lumen_framework::scale::CONTROL),
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .on_press(move |s: &mut State| s.select_tab_kind(kind.clone()));
    if active {
        tab = tab.fill(tab_active_for(base));
    } else if hovered || dragging || close_hovered {
        tab = tab.fill(t().hover);
    }
    if let Some(bar_x) = drop_bar_x {
        tab = tab.child(tab_drop_bar(bar_x));
    }
    if let Some(color) = state.tabs().color_of(&kind_for_info) {
        tab = tab.child(super::tabs::tab_color_bar(tab_w, color));
    }
    // The trailing slot holds the unsaved dot, the pin or the close button: the dot and the pin
    // give way to the close button while the pill is hovered.
    let revealed = hovered || dragging || close_hovered;
    let editor_info = match &kind_for_info {
        TabKind::Editor(path) => state.editor_tab_info(path),
        _ => None,
    };
    let dirty = editor_info.as_ref().is_some_and(|info| info.dirty);
    let preview = editor_info.as_ref().is_some_and(|info| info.preview);
    let trailing = if dirty && !revealed {
        tab_dirty_dot()
    } else if pinned && !revealed {
        tab_pin_glyph(active)
    } else if active || revealed {
        tab_close_button(
            close_key,
            &raw_title,
            close_hovered,
            active,
            move |s: &mut State| s.close_tab(&close_id),
        )
    } else {
        tab_close_placeholder(close_key, &raw_title, move |s: &mut State| {
            s.close_tab(&close_id)
        })
    };
    if let Some(color) = mark {
        tab = tab.child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(color)
                .radius(crate::view::theme::RADIUS_XS),
        );
    }
    tab.child(tab_label_row_styled(leading, &title, active, preview))
        .child(trailing)
}

fn new_tab_button(state: &State, plus_x: f32) -> El {
    row()
        .key("tab.new")
        .size(Size::Fixed(TAB_ACTION_W_PX), Size::Fixed(TAB_ACTION_W_PX))
        .radius(RADIUS_MD)
        .then_if(is_hovered(state, "tab.new"), |el| el.fill(t().hover))
        .center()
        .role("button")
        .control()
        .label(tr("shell.tabs.new_tab"))
        .focusable(true)
        .access(lumen_framework::AccessInfo::default().with_expanded(state.new_tab_menu_open()))
        .on_press(move |s: &mut State| {
            let x = plus_x.max(6.0);
            let y =
                crate::view::app_menu::menu_bar_height(s) + crate::theme_tokens::APP_HEADER_H + 4.0;
            s.open_new_tab_menu(x, y);
        })
        .child(El::icon(
            icons::svg(AppIcon::Plus),
            ICON_MD,
            if is_hovered(state, "tab.new") {
                fg_text()
            } else {
                muted()
            },
        ))
}
