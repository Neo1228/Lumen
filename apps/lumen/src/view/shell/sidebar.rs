//! The sidebar column: agents, recent activity and the session list, sized by the sidebar plan.

use crate::icons::{self, AppIcon};
use crate::state::{
    RemoteEntry, RemoteSidebarRow, RemoteStatus, RemoteTab, SidebarPlan, SidebarSection,
};
use crate::theme_tokens::SPACE_5XL;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::bots::bots_section;
use crate::view::shell::nav_icons;
use crate::view::shell::rail::{clear_search_button, session_row, sidebar_search_row};
use crate::view::shell::workspaces::{workspaces_scanning, workspaces_section};
use crate::view::text::{fit_text, fit_text_weight, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, edges,
    fg_text, muted, sidebar_surface, wash,
};
use crate::view::theme::{ICON_LG, ICON_MD, ICON_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    disclosure_chevron, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered,
    section_header, spacer,
};
use lumen_i18n::Arg;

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
        .key("sidebar.scroll")
        .role("group")
        .label(tr("settings.sidebar"))
        .access(lumen_framework::AccessInfo::default().with_wheel_scroll())
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .padding(edges(0.0, SPACE_MD, 0.0, SPACE_MD))
        .gap(SPACE_XS)
        .clip()
        .child(top_block(state, width));
    let filtered = state.filtered_sessions();
    let plan = state.sidebar_plan(height - state.sidebar_footer_height());
    side = side.children(bots_section(
        state,
        width,
        height - state.sidebar_footer_height(),
    ));
    if let Some(section) = state.workspace_section(height) {
        side = side.children(workspaces_section(state, &section, width));
    } else {
        side = side.children(workspaces_scanning(state, width));
    }
    side = side.children(task_section(state, width));
    side = side.children(remote_section(state, width));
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
        .gap(SPACE_SM)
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
    let label = tr("setup.title");
    let fg = t().worktree_sidebar_foreground;
    let tone = wash(fg, 153);
    // A narrow sidebar folds the Hide label to its icon and ellipsises the checklist label so no
    // run escapes the column.
    // Hide ends on the row edge, so its 8px padding puts the word on the shared trailing inset.
    let available = (width - 2.0 * SIDEBAR_INSET).max(0.0);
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
    let mut open = crate::view::widgets::press::Pressable::new("sidebar.checklist.open", label)
        .build(
            row()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(if compact { 28.0 } else { NAV_ROW_H }),
                )
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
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
    // 12px text: the full muted ink, since a fainter mix fell to 3.4:1 on the light sidebar.
    let tone = muted();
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
                .padding(edges(SPACE_MD, 0.0, 0.0, 0.0))
                .gap(SPACE_XS)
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
                        .padding(edges(SPACE_2XS, 0.0, 0.0, 0.0))
                        .center()
                        .then_if(collapsed || reveal, |el| {
                            el.child(disclosure_chevron(
                                format!("{key}.chevron"),
                                !collapsed,
                                ICON_SM,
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
        .gap(SPACE_XS)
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
        .gap(SPACE_XS)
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

/// Tasks across several projects: one row each, opening the grouped view.
fn task_section(state: &State, width: f32) -> Vec<El> {
    let rows = state.task_sidebar_rows();
    if rows.is_empty() {
        return Vec::new();
    }
    let title = tr("task.section.title");
    let mut list = list_box("sidebar.tasks", &title);
    let height = crate::state::TASK_SIDEBAR_ROW_H;
    for (index, task) in rows.iter().enumerate() {
        let key = format!("sidebar.task.{index}");
        let detail = if task.complete {
            tr_args("task.section.repos", &[("n", Arg::Usize(task.repos))])
        } else {
            tr("task.section.incomplete")
        };
        let detail_w = (text_width_px(&detail, FS_TINY, false) + 1.0).ceil();
        let name_w = (width - 2.0 * SIDEBAR_INSET - 16.0 - 8.0 - detail_w).max(20.0);
        let name = task.name.clone();
        let fill = if task.current {
            t().worktree_sidebar_accent
        } else if is_hovered(state, &key) {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        };
        let label = tr_args("task.view.title", &[("name", Arg::Str(&task.name))]);
        list = list.child(
            crate::view::widgets::press::Pressable::new(key, [label, detail.clone()].join(", "))
                .rest(fill)
                .build(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(height))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(SPACE_MD, 0.0))
                        .gap(SPACE_MD)
                        .align(Align::Center)
                        .child(fixed_label(
                            &fit_text(&task.name, FS_SMALL, name_w, false),
                            FS_SMALL,
                            t().worktree_sidebar_foreground,
                            16.0,
                        ))
                        .child(spacer())
                        .child(fixed_label(
                            &detail,
                            FS_TINY,
                            if task.complete {
                                muted()
                            } else {
                                crate::view::theme::yellow()
                            },
                            15.0,
                        )),
                    move |s: &mut State| s.open_task_group(&name),
                ),
        );
    }
    vec![inset(section_header(&title, "")), inset(fixed_list(list))]
}

/// Saved SSH hosts and, under a connected one, the files of its folder: each row acts on that
/// machine (new chat, changes, terminal, files).
fn remote_section(state: &State, width: f32) -> Vec<El> {
    let rows = state.remote_sidebar_rows();
    if rows.is_empty() {
        return Vec::new();
    }
    let title = tr("shell.sidebar.remote_hosts");
    let mut list = list_box("sidebar.remote_hosts", &title);
    let labels: Vec<&str> = rows
        .iter()
        .filter_map(|row| match row {
            RemoteSidebarRow::Host { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .collect();
    for item in &rows {
        let height = item.height();
        list = list.child(match item {
            RemoteSidebarRow::Host {
                index,
                label,
                address,
                status,
                folder,
                files_open,
            } => {
                // Two saved hosts may share a label; the address tells them apart.
                let name = if labels
                    .iter()
                    .filter(|other| **other == label.as_str())
                    .count()
                    > 1
                {
                    tr_args(
                        "shell.popovers.name_detail",
                        &[("name", Arg::Str(label)), ("detail", Arg::Str(address))],
                    )
                } else {
                    label.clone()
                };
                remote_host_row(state, width, *index, &name, *status, folder, *files_open)
            }
            RemoteSidebarRow::File { index, entry } => remote_file_row(state, width, *index, entry),
            RemoteSidebarRow::More { index, count } => {
                let index = *index;
                let text = tr_args("terminal_browser.remote.more", &[("n", Arg::Usize(*count))]);
                let name = text.clone();
                crate::view::widgets::press::Pressable::new(
                    format!("sidebar.remote.more.{index}"),
                    name,
                )
                .build(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(height))
                        .align(Align::Center)
                        .padding(edges(SPACE_5XL, 0.0, SPACE_MD, 0.0))
                        .child(fixed_label(&text, FS_TINY, muted(), 16.0)),
                    move |s: &mut State| s.remote_show_more_files(index),
                )
            }
        });
    }
    let mut out = vec![inset(section_header(&title, ""))];
    out.push(inset(fixed_list(list)));
    out
}

fn remote_host_row(
    state: &State,
    width: f32,
    index: usize,
    name: &str,
    status: RemoteStatus,
    folder: &Option<String>,
    files_open: bool,
) -> El {
    let connected = status == RemoteStatus::Connected;
    let mut actions: Vec<El> = Vec::new();
    let mut action = |svg: &'static str, id: &str, key: String, press: Box<dyn Fn(&mut State)>| {
        actions.push(section_action(
            state,
            svg,
            &key,
            tr_args(id, &[("name", Arg::Str(name))]),
            ICON_SM,
            false,
            move |s: &mut State| press(s),
        ));
    };
    match status {
        RemoteStatus::Connected => {
            action(
                icons::svg(AppIcon::MessageSquare),
                "sidebar_home.remote.new_chat",
                format!("sidebar.remote.chat.{index}"),
                Box::new(move |s| s.remote_new_chat(index)),
            );
            action(
                icons::svg(AppIcon::Search),
                "terminal_browser.remote.search_action",
                format!("sidebar.remote.search.{index}"),
                Box::new(move |s| s.remote_panel_open(index, RemoteTab::Files)),
            );
            action(
                icons::svg(AppIcon::FolderGit),
                "sidebar_home.remote.changes",
                format!("sidebar.remote.changes.{index}"),
                Box::new(move |s| s.remote_panel_open(index, RemoteTab::Changes)),
            );
            action(
                icons::svg(AppIcon::Terminal),
                "sidebar_home.remote.terminal",
                format!("sidebar.remote.terminal.{index}"),
                Box::new(move |s| s.settings_remote_terminal(index)),
            );
            action(
                icons::svg(if files_open {
                    AppIcon::FolderOpen
                } else {
                    AppIcon::Folder
                }),
                "sidebar_home.remote.files",
                format!("sidebar.remote.files.{index}"),
                Box::new(move |s| s.remote_toggle_files(index)),
            );
        }
        RemoteStatus::Disconnected | RemoteStatus::Failed => {
            if status == RemoteStatus::Failed {
                action(
                    icons::svg(AppIcon::Wrench),
                    "terminal_browser.remote.setup_action",
                    format!("sidebar.remote.setup.{index}"),
                    Box::new(move |s| s.remote_panel_open(index, RemoteTab::Setup)),
                );
            }
            action(
                icons::svg(AppIcon::Plug),
                "sidebar_home.remote.connect",
                format!("sidebar.remote.connect.{index}"),
                Box::new(move |s| s.settings_remote_reconnect(index)),
            );
        }
        RemoteStatus::Connecting | RemoteStatus::Reconnecting => {}
    }
    let actions_w = 24.0 * actions.len() as f32;
    let text_w = (width - 40.0 - actions_w).max(40.0);
    let head = if connected {
        name.to_owned()
    } else {
        tr_args(
            "shell.sidebar.remote_row",
            &[
                ("label", Arg::Str(name)),
                (
                    "status",
                    Arg::Str(&crate::view::settings::i18n::tr(status.label())),
                ),
            ],
        )
    };
    let height = if folder.is_some() { 44.0 } else { 28.0 };
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(height - 8.0))
        .child(fixed_label_medium(
            &fit_text(&head, FS_LABEL, text_w, false),
            FS_LABEL,
            fg_text(),
            17.0,
        ));
    if let Some(folder) = folder {
        text = text.child(fixed_label(
            &fit_text(folder, FS_TINY, text_w, false),
            FS_TINY,
            muted(),
            16.0,
        ));
    }
    row()
        .key(format!("sidebar.remote.{index}"))
        .role("listitem")
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .padding(edges(SPACE_XL, 0.0, SPACE_XS, 0.0))
        .child(text)
        .children(actions)
}

fn remote_file_row(state: &State, width: f32, index: usize, entry: &RemoteEntry) -> El {
    let is_dir = entry.kind == "dir";
    let indent = 16.0 + 12.0 * entry.depth.min(6) as f32;
    let key = format!("sidebar.remote.file.{index}.{}", entry.path);
    let path = entry.path.clone();
    let hovered = is_hovered(state, &key);
    let color = if hovered { fg_text() } else { muted() };
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .padding(edges(indent, 0.0, SPACE_MD, 0.0));
    let name_w = width - indent - 24.0 - ICON_SM - 4.0;
    if is_dir {
        let chevron = if entry.expanded {
            AppIcon::ChevronDown
        } else {
            AppIcon::ChevronRight
        };
        line = line.child(El::icon(icons::svg(chevron), ICON_SM, color));
    } else {
        // Files keep the chevron's place, so their names line up with the folder names.
        line = line.child(row().size(Size::Fixed(ICON_SM), Size::Fixed(ICON_SM)));
    }
    crate::view::widgets::press::Pressable::new(&key, entry.path.clone())
        .frame(line.child(fixed_label(
            &fit_text(&entry.name, FS_SMALL, name_w.max(40.0), false),
            FS_SMALL,
            color,
            16.0,
        )))
        .radius(RADIUS_MD)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State| {
            if is_dir {
                s.settings_remote_toggle_dir(index, &path);
            } else {
                s.remote_open_file(index, &path);
            }
        })
}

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
            .padding(edges(SIDEBAR_INSET, SPACE_XS, SIDEBAR_INSET, 0.0))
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
        // The clear action sits under the sentence, which wraps and is read whole.
        let budget = (width - 2.0 * SIDEBAR_INSET - 16.0 - 2.0).max(24.0);
        let lines = crate::view::text::wrap_to_width(
            &tr("shell.sidebar.no_sessions"),
            FS_LABEL,
            budget,
            false,
        );
        let action_h = if has_clear { 30.0 } else { 0.0 };
        let height = (18.0 * lines.len().max(1) as f32 + action_h + 12.0)
            .max(crate::theme_tokens::dense(38.0, 32.0));
        let mut empty = col()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .padding(Edges::xy(SPACE_MD, SPACE_SM))
            .justify(Justify::Center);
        for line in lines {
            empty = empty.child(
                El::text(line, FS_LABEL, muted()).size(Size::Fixed(budget), Size::Fixed(18.0)),
            );
        }
        if has_clear {
            empty = empty.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(30.0))
                    .align(Align::End)
                    .child(clear_search_button(state, "sessions.clear_search")),
            );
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
                    .padding(Edges::xy(SPACE_MD, 0.0))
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
