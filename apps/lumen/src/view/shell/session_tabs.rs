//! Tab strip of the primary group: session, settings, inbox and terminal tabs with overflow and the new-tab button.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{INBOX_TAB, SETTINGS_TAB};
use crate::tabs::TabKind;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::tabs::{
    tab_close_button, tab_close_placeholder, tab_drop_bar, tab_label_row,
};
use crate::view::text::{distribute_tab_widths, fit_text_exact, tab_desired_width, text_width};
use crate::view::theme::{
    FS_SMALL, FS_TINY, LINE_H_MICRO, RADIUS_MD, RADIUS_SM, TAB_ACTION_W_PX, TAB_GAP_PX,
    TAB_MIN_W_PX, edges, fg_text, muted, tab_active_for,
};
use crate::view::widgets::is_hovered;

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
        TabKind::Session(id) => state
            .sessions()
            .iter()
            .find(|session| &session.id == id)
            .map(|session| {
                (
                    session.title.clone(),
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

pub(in crate::view) fn session_tabs(state: &State, width: f32, base: Color) -> El {
    // Tab width rules: content-sized pills clamped 88..220, shrinking toward the 88px
    // floor when visible pills exceed strip width; overflow hides the rest.
    let max_tabs = primary_max_tabs(state.tabs().tabs.len().max(1), width);
    let (visible, hidden) = state.tabs().visible_window(&state.tabs().active, max_tabs);
    let metas: Vec<(TabKind, (String, String, String, AppIcon))> = visible
        .iter()
        .filter_map(|kind| primary_tab_meta(state, kind).map(|meta| (kind.clone(), meta)))
        .collect();
    let hidden_flag = if hidden > 0 { 1.0 } else { 0.0 };
    let children = metas.len() as f32 + hidden_flag + 1.0;
    let gaps = (children - 1.0).max(0.0) * TAB_GAP_PX;
    let overhead = TAB_ACTION_W_PX + hidden_flag * TAB_ACTION_W_PX + gaps;
    let available = (width - overhead).max(40.0);
    let desired: Vec<f32> = metas
        .iter()
        .map(|(kind, (raw_title, _, _, _))| {
            tab_desired_width(raw_title, &state.tabs().active == kind)
        })
        .collect();
    let widths: Vec<f32> = distribute_tab_widths(&desired, available)
        .into_iter()
        .map(f32::floor)
        .collect();
    // Tab headers: 35px of content (pill centre y=17.5) plus a 1px bottom border.
    let mut strip = row()
        .key("tabs.primary")
        .role("tablist")
        .label(tr("shell.tabs.session_tabs"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(crate::theme_tokens::APP_HEADER_H - 1.0),
        )
        .padding(edges(0.0, 4.0, 0.0, 5.0))
        .gap(TAB_GAP_PX)
        .align(Align::Center);
    if hidden > 0 {
        strip = strip.child(primary_tab_overflow(state, hidden));
    }
    for (index, (kind, meta)) in metas.into_iter().enumerate() {
        let tab_w = widths.get(index).copied().unwrap_or(TAB_MIN_W_PX);
        strip = strip.child(primary_tab_pill(state, base, kind, meta, tab_w));
    }
    strip.child(new_tab_button(state))
}

fn primary_tab_overflow(state: &State, hidden: usize) -> El {
    let hovered = is_hovered(state, "tab.overflow");
    row()
        .button(
            "tab.overflow",
            tr_args("shell.tabs.show_more", &[("n", Arg::Usize(hidden))]),
        )
        .size(Size::Fixed(TAB_ACTION_W_PX), Size::Fixed(20.0))
        .radius(RADIUS_SM)
        .then_if(hovered, |el| el.fill(t().tab_hover))
        .center()
        .on_press(|s: &mut State| s.cycle_tab(1))
        .child(El::text(format!("+{hidden}"), FS_TINY, muted()).size(
            Size::Fixed(text_width(&format!("+{hidden}"), FS_TINY, false) + 1.0),
            Size::Fixed(LINE_H_MICRO + 1.0),
        ))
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
    let title = fit_text_exact(&raw_title, FS_SMALL, (tab_w - 60.0).max(0.0), active);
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
        .label(raw_title.clone())
        .checked(active)
        .focusable(true)
        .size(Size::Fixed(tab_w), Size::Fixed(crate::theme_tokens::PILL_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .gap(4.0)
        .on_press(move |s: &mut State| s.select_tab_kind(kind.clone()));
    if active {
        tab = tab.fill(tab_active_for(base));
    } else if hovered || dragging || close_hovered {
        tab = tab.fill(t().tab_hover);
    }
    if let Some(bar_x) = drop_bar_x {
        tab = tab.child(tab_drop_bar(bar_x));
    }
    let close = (active || hovered || dragging || close_hovered).then(|| {
        tab_close_button(
            close_key,
            &raw_title,
            close_hovered,
            active,
            move |s: &mut State| s.close_tab(&close_id),
        )
    });
    tab.child(tab_label_row(leading, &title, active))
        .child(close.unwrap_or_else(tab_close_placeholder))
}

fn new_tab_button(state: &State) -> El {
    row()
        .key("tab.new")
        .size(Size::Fixed(TAB_ACTION_W_PX), Size::Fixed(TAB_ACTION_W_PX))
        .radius(RADIUS_MD)
        .then_if(is_hovered(state, "tab.new"), |el| el.fill(t().tab_hover))
        .center()
        .role("button")
        .label(tr("shell.tabs.new_session"))
        .focusable(true)
        .on_press(|s: &mut State| s.new_session())
        .child(El::icon(
            icons::svg(AppIcon::Plus),
            14.0,
            if is_hovered(state, "tab.new") {
                fg_text()
            } else {
                muted()
            },
        ))
}
