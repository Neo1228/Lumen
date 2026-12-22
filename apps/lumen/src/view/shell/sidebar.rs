//! The sidebar column: agents, recent activity and the session list, sized by the sidebar plan.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{SettingsField, SidebarPlan, SidebarSection};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::shell::rail::{clear_search_button, session_row, sidebar_search_row};
use crate::view::shell::workspaces::{workspaces_scanning, workspaces_section};
use crate::view::text::{fit_text, fit_text_weight, short_time_ago, text_width_px};
use crate::view::theme::RADIUS_CHIP;
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, edges,
    fg_text, muted, sidebar_surface, wash,
};
use crate::view::theme::{FS_3XS, ICON_LG, ICON_MD, ICON_SM, RADIUS_LG};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    disclosure_chevron, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered,
    section_header, spacer,
};

/// Gap between the sidebar's edge and its rows: every block pads itself by this, so the one
/// full-bleed rule (under the agents block) can run edge to edge.
pub(in crate::view) const SIDEBAR_INSET: f32 = 8.0;
/// Height of the search field and of the checklist row under it.
const NAV_ROW_H: f32 = 32.0;
/// Gap between the search field and the checklist row.
const NAV_ROW_GAP: f32 = 1.0;
/// Height of a section header row.
pub(in crate::view) const SECTION_HEAD_H: f32 = 32.0;

pub(in crate::view) fn sidebar(state: &State, width: f32, height: f32) -> El {
    let mut side = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .padding(edges(0.0, 8.0, 0.0, 8.0))
        .gap(4.0)
        .clip()
        .child(top_block(state, width));
    let filtered = state.filtered_sessions();
    let plan = state.sidebar_plan(height - state.sidebar_footer_height());
    side = side.children(agents_section(state, width, &plan));
    if let Some(section) = state.workspace_section(height) {
        side = side.children(workspaces_section(state, &section, width));
    } else {
        side = side.children(workspaces_scanning(state, width));
    }
    side = side.children(remote_section(state, width));
    side = side.children(bots_section(state, width));
    side = side.children(sessions_section(state, width, &filtered, &plan));
    side = side.child(spacer());
    if let Some(pill) = crate::view::overlay_dialogs::update_pill_row(state, width) {
        side = side.child(pill);
    }
    if state.sidebar_drop_hover() && width > 16.0 && height > 16.0 {
        side = side.child(sidebar_drop_overlay(width - 16.0, height - 16.0));
    }
    side
}

/// The folder-drop affordance shown over the sidebar while an OS folder drag hovers it.
fn sidebar_drop_overlay(inner_w: f32, inner_h: f32) -> El {
    let title = tr("shell.sidebar.drop_project_title");
    let hint = tr("shell.sidebar.drop_project_hint");
    col()
        .key("sidebar.drop_overlay")
        .size(Size::Fixed(inner_w), Size::Fixed(inner_h))
        .fill(t().worktree_sidebar_accent)
        .radius(RADIUS_MD)
        .center()
        .gap(6.0)
        .absolute(8.0, 8.0)
        .child(El::icon(
            include_str!("../../../../../assets/icons/folder-plus.svg"),
            ICON_MD,
            muted(),
        ))
        .child(fixed_label_medium(
            &title,
            FS_BODY,
            t().worktree_sidebar_accent_foreground,
            18.0,
        ))
        .child(fixed_label(
            &fit_text(&hint, FS_SMALL, (inner_w - 16.0).max(0.0), false),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(crate::view::widgets::dashed_outline(
            inner_w,
            inner_h,
            RADIUS_MD,
            2.0,
            t().worktree_sidebar_ring,
        ))
}

/// Pad a fixed-height block by the sidebar inset (the column itself has no side padding).
pub(in crate::view) fn inset(block: El) -> El {
    let height = block.style.height;
    row()
        .size(Size::Grow(1.0), height)
        .padding(Edges::xy(SIDEBAR_INSET, 0.0))
        .child(block)
}

/// The search field and, under it, the onboarding checklist row: one block, 2px apart.
fn top_block(state: &State, width: f32) -> El {
    let compact = crate::theme_tokens::compact_density();
    let search_h = crate::theme_tokens::dense(NAV_ROW_H, 28.0);
    let mut height = search_h;
    let mut block = col()
        .gap(NAV_ROW_GAP)
        .padding(Edges::xy(SIDEBAR_INSET, 0.0))
        .child(sidebar_search_row(
            state,
            (width - 2.0 * SIDEBAR_INSET).max(40.0),
        ));
    if !state.checklist_hidden() {
        height += NAV_ROW_GAP + NAV_ROW_H;
        block = block.child(checklist_row(state, compact, width));
    }
    block.size(Size::Grow(1.0), Size::Fixed(height))
}

/// The Onboarding checklist entry: a 16px progress ring, the label and Hide. The row opens
/// the tour; Hide folds it away until the preference is reset.
fn checklist_row(state: &State, compact: bool, width: f32) -> El {
    let (done, total) = state.checklist_progress();
    let step = ((done * 4) / total.max(1)).min(4);
    let hide_hovered = is_hovered(state, "sidebar.checklist.hide");
    let hide = tr("shell.sidebar.checklist_hide");
    let label = tr("shell.sidebar.checklist");
    let fg = t().worktree_sidebar_foreground;
    let tone = wash(fg, 153);
    // A narrow sidebar folds the Hide label to its icon and ellipsises the checklist label so no
    // run escapes the column.
    let available = (width - 2.0 * SIDEBAR_INSET - 4.0).max(0.0);
    let compact_hide = available < 150.0;
    let hide_w = if compact_hide {
        24.0
    } else {
        (text_width_px(&hide, FS_SMALL, false) + 16.0).min(available)
    };
    let open_w = (available - hide_w).max(0.0);
    let label_budget = (open_w - 8.0 - 16.0 - 8.0 - 8.0 - 2.0).max(0.0);
    let shown = if label_budget > 4.0 {
        fit_text_weight(
            &label,
            FS_BODY,
            label_budget - 1.0,
            lumen_framework::FontWeight::Medium,
        )
    } else {
        String::new()
    };
    let mut open =
        crate::view::widgets::press::Pressable::new("sidebar.checklist.open", label.clone()).build(
            row()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(if compact { 28.0 } else { NAV_ROW_H }),
                )
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(El::icon(nav_icons::PROGRESS_RINGS[step], ICON_LG, muted())),
            |s: &mut State| s.open_checklist(),
        );
    if !shown.is_empty() {
        open = open.child(fixed_label_medium(&shown, FS_BODY, tone, 18.0));
    }
    let hide_button = if compact_hide {
        crate::view::widgets::press::Pressable::new("sidebar.checklist.hide", hide).build(
            row()
                .size(Size::Fixed(hide_w), Size::Fixed(24.0))
                .radius(RADIUS_MD)
                .then_if(hide_hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::Close),
                    ICON_SM,
                    if hide_hovered { fg_text() } else { muted() },
                )),
            |s: &mut State| s.hide_checklist(),
        )
    } else {
        crate::view::widgets::press::Pressable::new("sidebar.checklist.hide", hide.clone()).build(
            row()
                .size(Size::Fixed(hide_w), Size::Fixed(24.0))
                .radius(RADIUS_MD)
                .then_if(hide_hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                .center()
                .child(fixed_label_medium(
                    &hide,
                    FS_SMALL,
                    if hide_hovered { fg_text() } else { tone },
                    18.0,
                )),
            |s: &mut State| s.hide_checklist(),
        )
    };
    row()
        .key("sidebar.checklist")
        .size(Size::Grow(1.0), Size::Fixed(NAV_ROW_H))
        .padding(edges(0.0, 0.0, 4.0, 0.0))
        .align(Align::Center)
        .child(open)
        .child(hide_button)
}

/// One section header row: a toggle (title and fold chevron) that takes the free width, then the
/// section's actions flush right. The title is `text-xs font-semibold` in the muted tone at 80%.
pub(in crate::view) fn section_head(
    state: &State,
    title: &str,
    section: SidebarSection,
    slug: &str,
    right: Option<&str>,
    action_keys: &[&str],
    actions: Vec<El>,
) -> El {
    let collapsed = state.sidebar_section_collapsed(section);
    let key = format!("section.{slug}.toggle");
    let hovered = is_hovered(state, &key);
    // The fold chevron fades in while the header is hovered (or while the section is folded).
    let reveal = hovered || action_keys.iter().any(|action| is_hovered(state, action));
    let action = if collapsed {
        tr_args(
            "shell.sidebar.expand_section",
            &[("title", Arg::Str(title))],
        )
    } else {
        tr_args(
            "shell.sidebar.collapse_section",
            &[("title", Arg::Str(title))],
        )
    };
    let tone = crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0);
    let sidebar_w = state.layout_widths().sidebar;
    let inner = (sidebar_w - 2.0 * SIDEBAR_INSET).max(40.0);
    let actions_w = actions.len() as f32 * 28.0;
    let toggle_w = (inner - actions_w).max(24.0);
    let title_budget = (toggle_w - 8.0 - 4.0 - 22.0 - 2.0).max(0.0);
    let shown_title = fit_text_weight(
        title,
        FS_SMALL,
        title_budget.max(1.0) - 1.0,
        lumen_framework::FontWeight::SemiBold,
    );
    // The count only shows while the column has room for it beside the title.
    let right = right.filter(|_| sidebar_w >= 180.0);
    let right_budget = (inner * 0.4 - 2.0).max(0.0);
    let mut toggle = crate::view::widgets::press::Pressable::new(key.clone(), action)
        .access(lumen_framework::AccessInfo::default().with_expanded(!collapsed))
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(SECTION_HEAD_H))
                .radius(RADIUS_MD)
                .padding(edges(8.0, 0.0, 0.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                .child(fixed_label_semibold(
                    &shown_title,
                    FS_SMALL,
                    if hovered { fg_text() } else { tone },
                    17.0,
                ))
                .child(
                    row()
                        .size(Size::Fixed(22.0), Size::Fixed(20.0))
                        .padding(edges(2.0, 0.0, 0.0, 0.0))
                        .center()
                        .then_if(collapsed || reveal, |el| {
                            el.child(disclosure_chevron(
                                format!("{key}.chevron"),
                                !collapsed,
                                12.0,
                                tone,
                            ))
                        }),
                ),
            move |s: &mut State| s.toggle_sidebar_section(section),
        );
    if right.is_some() {
        toggle = toggle.child(spacer());
    }
    let toggle = toggle.children(right.map(|text| {
        let shown = if right_budget > 4.0 {
            fit_text(text, FS_TINY, right_budget, false)
        } else {
            String::new()
        };
        let shown_w = text_width_px(&shown, FS_TINY, false) + 1.0;
        El::text(shown, FS_TINY, crate::view::theme::dim())
            .size(Size::Fixed(shown_w), Size::Fixed(15.0))
    }));
    row()
        .key(format!("section.{slug}"))
        .heading(2)
        .label(title.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(SECTION_HEAD_H))
        .align(Align::Center)
        .gap(4.0)
        .child(toggle)
        .children(actions)
}

/// A 24x24 section action (plus, options) with a rounded-md hover fill.
pub(in crate::view) fn section_action(
    state: &State,
    svg: &'static str,
    key: &str,
    label: String,
    icon_size: f32,
    strong: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, &label, svg)
            .icon_size(icon_size)
            .ink(if hovered || strong {
                fg_text()
            } else {
                muted()
            })
            .radius(RADIUS_MD),
        press,
    )
    .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
}

/// A `list` that parents the `listitem` rows below a section header. It lays out exactly like the
/// rows would directly in the sidebar column (same 4px gap, full width, content height).
fn list_box(key: &str, label: &str) -> El {
    col()
        .key(key)
        .role("list")
        .label(label)
        .size(Size::Grow(1.0), Size::Auto)
        .gap(4.0)
}

/// `scrollable_page` and the sidebar plan measure direct children, so the list wrapper carries the
/// exact height of its rows plus the 4px gap it applies between them.
fn fixed_list(mut list: El) -> El {
    let mut height = 0.0;
    for (index, child) in list.children.iter().enumerate() {
        if let Size::Fixed(h) = child.style.height {
            height += h;
            if index > 0 {
                height += 4.0;
            }
        }
    }
    list.style.height = Size::Fixed(height);
    list
}

/// Remote hosts with a live or in-progress SSH session: one compact row per host.
fn remote_section(state: &State, width: f32) -> Vec<El> {
    let hosts = state.remote_connected();
    if hosts.is_empty() {
        return Vec::new();
    }
    let title = tr("shell.sidebar.remote_hosts");
    let mut list = list_box("sidebar.remote_hosts", &title);
    for (index, (label, status)) in hosts.iter().enumerate() {
        let text = tr_args(
            "shell.sidebar.remote_row",
            &[
                ("label", Arg::Str(label)),
                ("status", Arg::Str(status.label())),
            ],
        );
        list = list.child(
            row()
                .key(format!("sidebar.remote.{index}"))
                .role("listitem")
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .align(Align::Center)
                .padding(Edges::xy(12.0, 0.0))
                .child(fixed_label_medium(
                    &fit_text(&text, FS_LABEL, (width - 36.0).max(40.0), false),
                    FS_LABEL,
                    muted(),
                    16.0,
                )),
        );
    }
    let mut out = vec![inset(section_header(&title, ""))];
    out.push(inset(fixed_list(list)));
    out
}

/// Bots: header with fold + search, search field, rows with age and nested home chat,
/// empty-state card, collapsed faces preview and the New bot action.
fn bots_section(state: &State, width: f32) -> Vec<El> {
    let all_rows = state.bots_sidebar_rows();
    let title = tr("shell.sidebar.bots");
    if all_rows.is_empty() {
        // The promo waits for a first project, so the fresh home keeps one primary action.
        if state.bots_empty_dismissed()
            || !state.bots_enabled()
            || crate::view::sidebar_home_parts::landing::no_project(state)
        {
            return Vec::new();
        }
        let card_w = (width - 16.0).max(120.0);
        let inner_w = card_w - 24.0;
        let faces = row()
            .size(Size::Fixed(52.0), Size::Fixed(20.0))
            .align(Align::Center)
            .gap(-4.0)
            .child(crate::view::bot_avatar::avatar(
                "empty-a",
                &tr("settings_a.bot_sidebar.face_a"),
                20.0,
            ))
            .child(crate::view::bot_avatar::avatar(
                "empty-b",
                &tr("settings_a.bot_sidebar.face_b"),
                20.0,
            ))
            .child(crate::view::bot_avatar::avatar(
                "empty-c",
                &tr("settings_a.bot_sidebar.face_c"),
                20.0,
            ));
        let title_text = fit_text(
            &tr("settings_a.bot_sidebar.empty_title"),
            FS_BODY,
            (inner_w - 60.0).max(40.0),
            true,
        );
        let new_label = fit_text(
            &tr("shell.sidebar.new_bot"),
            FS_SMALL,
            (inner_w - 45.0).max(8.0),
            true,
        );
        let skip_label = fit_text(
            &tr("automations.editor.catchup.skip"),
            FS_SMALL,
            (inner_w - 25.0).max(8.0),
            false,
        );
        let new_w = crate::view::widgets::xs_button_width(&new_label, FS_SMALL, true);
        let skip_w = crate::view::widgets::xs_button_width(&skip_label, FS_SMALL, false);
        let new_btn = crate::view::widgets::xs_button(
            state,
            "sidebar.bots.empty.new",
            &new_label,
            crate::view::widgets::TextButtonTone::Primary,
            Some(AppIcon::Plus),
            |s: &mut State| s.bots_open_new(),
        );
        let skip_btn = crate::view::widgets::xs_button(
            state,
            "sidebar.bots.empty.skip",
            &skip_label,
            crate::view::widgets::TextButtonTone::Ghost,
            None,
            |s: &mut State| s.bots_dismiss_empty(),
        );
        let (buttons, buttons_h) = crate::view::widgets::responsive_actions(
            inner_w,
            6.0,
            24.0,
            vec![(new_w, new_btn), (skip_w, skip_btn)],
        );
        let card = col()
            .key("sidebar.bots.empty")
            .role("group")
            .label(tr("settings_a.bot_sidebar.empty_title"))
            .size(Size::Fixed(card_w), Size::Fixed(54.0 + buttons_h))
            .padding(Edges::all(12.0))
            .gap(10.0)
            .radius(RADIUS_LG)
            .fill(t().card)
            .border(t().border, 1.0)
            .child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(20.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(faces)
                    .child(
                        El::text(title_text, FS_BODY, fg_text())
                            .semibold()
                            .size(Size::Grow(1.0), Size::Fixed(20.0)),
                    ),
            )
            .child(buttons);
        let mut out = vec![inset(section_header(&title, ""))];
        out.push(inset(card));
        return out;
    }
    let collapsed = state.bots_collapsed();
    let search_open = state.bots_sidebar_search_open() && !collapsed;
    let query = if search_open {
        state
            .settings_ui()
            .text(SettingsField::BotSidebarSearch)
            .trim()
            .to_lowercase()
    } else {
        String::new()
    };
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|b| {
            query.is_empty()
                || b.name.to_lowercase().contains(&query)
                || b.home_title.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    let header = {
        let hovered = is_hovered(state, "sidebar.bots.toggle");
        let faces = row()
            .size(Size::Fixed(54.0), Size::Fixed(24.0))
            .align(Align::Center)
            .gap(-6.0);
        let faces = all_rows.iter().take(3).fold(faces, |acc, bot| {
            acc.child(crate::view::bot_avatar::avatar_for_bot(
                state, &bot.id, &bot.name, 20.0,
            ))
        });
        let mut toggle =
            crate::view::widgets::press::Pressable::new("sidebar.bots.toggle", title.clone())
                .build(
                    row()
                        .heading(2)
                        .label(title.clone())
                        .size(
                            Size::Grow(1.0),
                            Size::Fixed(if collapsed { 48.0 } else { 36.0 }),
                        )
                        .padding(edges(8.0, 4.0, 8.0, 0.0))
                        .align(Align::Center)
                        .gap(6.0)
                        .radius(RADIUS_MD)
                        .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                        .child(disclosure_chevron(
                            "sidebar.bots.toggle.chevron",
                            !collapsed,
                            12.0,
                            muted(),
                        )),
                    |s: &mut State| s.bots_toggle_collapsed(),
                );
        if collapsed {
            toggle = toggle.child(faces).child(
                El::text(title.clone(), FS_SMALL, fg_text())
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(16.0)),
            );
            let running = all_rows.iter().filter(|b| b.running && !b.paused).count();
            if running > 0 {
                toggle = toggle.child(
                    El::text(format!("{running}"), FS_TINY, crate::view::theme::green())
                        .size(Size::Fixed(16.0), Size::Fixed(15.0)),
                );
            }
        } else {
            toggle = toggle.child(
                El::text(title.clone(), FS_SMALL, muted())
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(16.0)),
            );
        }
        let search_hovered = is_hovered(state, "sidebar.bots.search");
        let search_btn = crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                "sidebar.bots.search",
                &tr("settings_a.bot_sidebar.search_placeholder"),
                icons::svg(AppIcon::Search),
            )
            .icon_size(13.0)
            .ink(muted())
            .radius(RADIUS_SM),
            |s: &mut State| s.bots_toggle_sidebar_search(),
        )
        .then_if(search_hovered, |el| el.fill(fg_u8(ALPHA_HOVER)));
        row()
            .size(
                Size::Grow(1.0),
                Size::Fixed(if collapsed { 48.0 } else { 36.0 }),
            )
            .align(Align::Center)
            .child(toggle)
            .child(search_btn)
    };
    let mut out = vec![inset(header)];
    if search_open {
        out.push(inset(crate::view::settings::fields::text_field(
            state,
            "",
            SettingsField::BotSidebarSearch,
            "settings_a.bot_sidebar.search_placeholder",
            (width - 16.0).max(100.0),
        )));
    }
    if collapsed {
        return out;
    }
    let mut list = list_box("sidebar.bots", &title);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    for bot in &rows {
        let key = format!("sidebar.bot.{}", bot.id);
        let hovered = is_hovered(state, &key);
        let id = bot.id.clone();
        let id_fold = bot.id.clone();
        let (status_text, status_color) = if bot.paused {
            (tr("automations.group.paused"), crate::view::theme::dim())
        } else if bot.running {
            (tr("bots.listening"), crate::view::theme::green())
        } else {
            (tr("cleanup.filter.idle"), muted())
        };
        let show_age = width >= 200.0;
        let age = if show_age && bot.created_at > 0 {
            short_time_ago(bot.created_at, now)
        } else {
            String::new()
        };
        let text_w = (width - 36.0 - 32.0 - 12.0 - 12.0 - if show_age { 44.0 } else { 0.0 } - 24.0)
            .max(24.0);
        let has_chat = true;
        let chats_open = has_chat && state.bots_chats_open(&bot.id);
        let mut item = row()
            .size(Size::Grow(1.0), Size::Fixed(46.0))
            .align(Align::Center)
            .gap(2.0);
        if has_chat {
            item = item.child(
                crate::view::widgets::press::Pressable::new(
                    format!("sidebar.bot.fold.{}", bot.id),
                    tr("settings_a.bot_sidebar.hover_open"),
                )
                .build(
                    row()
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(disclosure_chevron(
                            format!("sidebar.bot.fold.{}.chevron", bot.id),
                            chats_open,
                            11.0,
                            muted(),
                        )),
                    move |s: &mut State| s.bots_toggle_chats(&id_fold),
                ),
            );
        }
        item = item.child(
            crate::view::widgets::press::Pressable::new(key, bot.name.clone()).build(
                row()
                    .role("listitem")
                    .size(Size::Grow(1.0), Size::Fixed(46.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .padding(Edges::xy(8.0, 0.0))
                    .radius(RADIUS_MD)
                    .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                    .child(crate::view::bot_avatar::avatar_for_bot(
                        state, &bot.id, &bot.name, 32.0,
                    ))
                    .child(
                        col()
                            .size(Size::Fixed(text_w), Size::Fixed(34.0))
                            .justify(Justify::Center)
                            .gap(1.0)
                            .child(fixed_label_medium(
                                &fit_text(&bot.name, FS_LABEL, text_w, false),
                                FS_LABEL,
                                if bot.paused { muted() } else { fg_text() },
                                18.0,
                            ))
                            .child(
                                row()
                                    .size(Size::Fixed(text_w), Size::Fixed(15.0))
                                    .align(Align::Center)
                                    .gap(5.0)
                                    .child(
                                        row()
                                            .size(Size::Fixed(6.0), Size::Fixed(6.0))
                                            .radius(RADIUS_CHIP)
                                            .fill(status_color),
                                    )
                                    .child(fixed_label(
                                        &fit_text(
                                            &status_text,
                                            FS_TINY,
                                            (text_w - 12.0).max(8.0),
                                            false,
                                        ),
                                        FS_TINY,
                                        muted(),
                                        15.0,
                                    )),
                            ),
                    )
                    .then_if(show_age, |el| {
                        el.child(
                            El::text(age, FS_3XS, muted())
                                .size(Size::Fixed(44.0), Size::Fixed(14.0)),
                        )
                    }),
                move |s: &mut State| s.bots_open(Some(&id)),
            ),
        );
        list = list.child(item);
        if chats_open {
            let chat_id = bot.home_session.clone();
            let bot_id = bot.id.clone();
            let chat_title = if bot.home_title.is_empty() {
                tr("settings_a.bot_new.home_chat")
            } else {
                bot.home_title.clone()
            };
            list = list.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .padding(edges(42.0, 0.0, 8.0, 0.0))
                    .align(Align::Center)
                    .gap(6.0)
                    .child(
                        row()
                            .size(Size::Fixed(6.0), Size::Fixed(6.0))
                            .radius(RADIUS_CHIP)
                            .fill(muted()),
                    )
                    .child(
                        crate::view::widgets::press::Pressable::new(
                            format!("sidebar.bot.chat.{}", bot.id),
                            chat_title.clone(),
                        )
                        .build(
                            row()
                                .size(Size::Grow(1.0), Size::Fixed(28.0))
                                .padding(Edges::xy(6.0, 0.0))
                                .radius(RADIUS_SM)
                                .align(Align::Center)
                                .child(fixed_label(
                                    &fit_text(&chat_title, FS_SMALL, width - 90.0, false),
                                    FS_SMALL,
                                    fg_text(),
                                    18.0,
                                )),
                            move |s: &mut State| {
                                if chat_id.is_empty() {
                                    s.bots_open_home_chat(&bot_id);
                                } else {
                                    s.bots_select_chat(&chat_id);
                                }
                            },
                        ),
                    ),
            );
        }
    }
    if rows.is_empty() {
        list = list.child(
            row()
                .key("sidebar.bots.nomatch")
                .size(Size::Grow(1.0), Size::Fixed(48.0))
                .padding(Edges::xy(10.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("settings_a.bot_sidebar.no_match"),
                    FS_SMALL,
                    muted(),
                    18.0,
                )),
        );
    }
    let new_key = "sidebar.bots.new";
    let hovered = is_hovered(state, new_key);
    list = list.child(
        crate::view::widgets::press::Pressable::new(new_key, tr("shell.sidebar.new_bot")).build(
            row()
                .role("listitem")
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(8.0)
                .padding(Edges::xy(10.0, 0.0))
                .radius(RADIUS_MD)
                .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, muted()))
                .child(fixed_label(
                    &tr("shell.sidebar.new_bot"),
                    FS_LABEL,
                    muted(),
                    18.0,
                )),
            |s: &mut State| s.bots_open_new(),
        ),
    );
    out.push(inset(fixed_list(list)));
    out
}

/// The agents block: a 32px header 8px under the block above it, the (empty) list, and the
/// full-bleed rule that closes the block.
fn agents_section(state: &State, width: f32, plan: &SidebarPlan) -> Vec<El> {
    let _ = (width, plan);
    let title = tr("shell.sidebar.agents");
    let head = section_head(
        state,
        &title,
        SidebarSection::Agents,
        "agents",
        None,
        &["sidebar.agents.launch"],
        vec![section_action(
            state,
            icons::svg(AppIcon::Plus),
            "sidebar.agents.launch",
            tr("shell.rail.launch_agent"),
            12.0,
            true,
            |s: &mut State| s.open_agent_catalog(),
        )],
    );
    vec![
        col()
            .key("sidebar.agents")
            .size(Size::Grow(1.0), Size::Fixed(AGENTS_BLOCK_H))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(8.0 + SECTION_HEAD_H + 8.0))
                    .padding(edges(SIDEBAR_INSET, 8.0, SIDEBAR_INSET, 8.0))
                    .child(head),
            )
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(1.0))
                    .fill(t().worktree_sidebar_section_divider),
            ),
    ]
}

/// Height of the agents block: 8px above the header, the header, 8px below, the 1px rule.
pub(in crate::view) const AGENTS_BLOCK_H: f32 = 8.0 + SECTION_HEAD_H + 8.0 + 1.0;

fn sessions_section(state: &State, width: f32, filtered: &[usize], plan: &SidebarPlan) -> Vec<El> {
    let session_slots = plan.session_slots;
    // A filtered list counts what matches: `k of N`.
    let sessions_right = if filtered.len() == state.sessions().len() {
        tr_args(
            "shell.sidebar.sessions_total",
            &[("n", Arg::Usize(state.sessions().len()))],
        )
    } else {
        tr_args(
            "shell.sidebar.sessions_filtered",
            &[
                ("shown", Arg::Usize(filtered.len())),
                ("total", Arg::Usize(state.sessions().len())),
            ],
        )
    };
    let sessions_label = tr("shell.sidebar.sessions");
    let mut out = vec![
        row()
            .size(Size::Grow(1.0), Size::Fixed(4.0 + SECTION_HEAD_H))
            .padding(edges(SIDEBAR_INSET, 4.0, SIDEBAR_INSET, 0.0))
            .child(section_head(
                state,
                &sessions_label,
                SidebarSection::Sessions,
                "sessions",
                Some(&sessions_right),
                &[],
                Vec::new(),
            )),
    ];
    if plan.sessions_collapsed {
        return out;
    }
    if filtered.is_empty() {
        let has_clear = !state.input().search.is_empty();
        let budget =
            (width - 2.0 * SIDEBAR_INSET - 16.0 - if has_clear { 34.0 } else { 0.0 } - 2.0)
                .max(24.0);
        let shown = fit_text(&tr("shell.sidebar.no_sessions"), FS_LABEL, budget, false);
        let shown_w = text_width_px(&shown, FS_LABEL, false) + 1.0;
        let mut empty = row()
            .size(
                Size::Grow(1.0),
                Size::Fixed(crate::theme_tokens::dense(38.0, 32.0)),
            )
            .padding(Edges::xy(8.0, 6.0))
            .gap(6.0)
            .align(Align::Center)
            .child(
                El::text(shown, FS_LABEL, muted()).size(Size::Fixed(shown_w), Size::Fixed(18.0)),
            );
        if has_clear {
            empty = empty
                .child(spacer())
                .child(clear_search_button(state, "sessions.clear_search"));
        }
        out.push(inset(empty));
        return out;
    }
    let max_offset = filtered.len().saturating_sub(session_slots);
    let offset = state.scroll().sidebar_scroll.min(max_offset);
    let mut list = list_box("sidebar.sessions", &sessions_label);
    for index in filtered.iter().copied().skip(offset).take(session_slots) {
        if let Some(session) = state.sessions().get(index) {
            list = list.child(session_row(state, index, session, width));
        }
    }
    out.push(inset(fixed_list(list)));
    if plan.show_overflow || offset > 0 {
        let above = offset;
        let below = filtered.len().saturating_sub(offset + session_slots);
        let label = match (above, below) {
            (0, below) => tr_args("shell.sidebar.scroll_below", &[("n", Arg::Usize(below))]),
            (above, 0) => tr_args("shell.sidebar.scroll_above", &[("n", Arg::Usize(above))]),
            (above, below) => tr_args(
                "shell.sidebar.scroll_both",
                &[("above", Arg::Usize(above)), ("below", Arg::Usize(below))],
            ),
        };
        let label = fit_text(&label, FS_CAPTION, (width - 32.0).max(60.0), false);
        out.push(inset(
            crate::view::widgets::press::Pressable::new("sessions.more", label.clone()).build(
                row()
                    .size(
                        Size::Grow(1.0),
                        Size::Fixed(crate::theme_tokens::dense(28.0, 24.0)),
                    )
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(8.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(&label, FS_CAPTION, muted(), 16.0)),
                move |s: &mut State| {
                    s.page_sessions(session_slots, max_offset);
                },
            ),
        ));
    }
    out
}
