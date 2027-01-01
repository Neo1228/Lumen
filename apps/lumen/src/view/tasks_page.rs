//! The Tasks page: header with the source switch, PRs / Issues tabs, the Filters popover and the
//! query box, a notice for unavailable sources, and the table of pull requests (reviewers, checks,
//! merge, updated) or issues (assignees, status, updated) with a Start button that opens a
//! workspace from the item.

use crate::icons::{self, AppIcon};
use crate::state::{ForgeTask, QueryState, TaskKind, TaskSourceFilter};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::i18n::{tr, tr_args};
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::ALPHA_FAINT;
use crate::view::theme::{ALPHA_ROW_HOVER, ALPHA_SOFT, FS_CAPTION, ICON_LG, ICON_MD, ICON_SM, RADIUS_MD, RADIUS_SM, SPACE_2XS, SPACE_MD, SPACE_SM};
use crate::view::theme::{FS_BODY, FS_SMALL, composer_border, dim, divider, edges, fg_body, fg_text, muted, over, red, yellow};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    empty_state, ghost_hover_fill, hairline, is_hovered, keycap, loading_pane, popover_surface,
    spacer,
};
use lumen_i18n::Arg;

mod filters;
mod pagination;
mod row_menu;
mod table;
use crate::view::widgets::text_line;
use filters::{filters_popover, query_box, scope_label, scope_menu};
use pagination::{failure_row, pagination_bar};
use row_menu::{row_menu, start_buttons};
pub(in crate::view) use table::state_label;
use table::{columns, provider_icon, provider_key, tab_kind_key, task_row};
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL, SPACE_3XL, SPACE_LG};
use crate::view::theme::{CONTROL, CONTROL_LARGE, ROW_DETAIL_H};

const GUTTER: f32 = SPACE_3XL;
const HEADER_H: f32 = 48.0;
const TABS_H: f32 = ROW_DETAIL_H;
const NOTICE_H: f32 = CONTROL_LARGE;
const THEAD_H: f32 = CONTROL_LARGE;
const ROW_H: f32 = 60.0;
const CONTROL_H: f32 = CONTROL;
const GAP: f32 = SPACE_LG;

const ID_W: f32 = 72.0;
const REVIEWERS_W: f32 = 132.0;
const CHECKS_W: f32 = 164.0;
const MERGE_W: f32 = 132.0;
const UPDATED_W: f32 = 92.0;
const ACTIONS_W: f32 = 158.0;
const ASSIGNEES_W: f32 = 112.0;
const STATUS_W: f32 = 100.0;
const TITLE_MIN_W: f32 = 240.0;

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

const PULL_REQUEST: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><line x1="6" x2="6" y1="9" y2="21"/>"#
);
const PULL_REQUEST_DRAFT: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M18 6h.01"/><path d="M6 9v12"/><path d="M18 9v3"/>"#
);
const FILTER: &str = lucide!(r#"<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>"#);
const CIRCLE_ALERT: &str = lucide!(
    r#"<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>"#
);
const CHECK_CIRCLE: &str = lucide!(r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#);
const CLOCK: &str =
    lucide!(r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#);
const GIT_MERGE: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M6 21V9a9 9 0 0 0 9 9"/>"#
);
const ARROW_RIGHT: &str = lucide!(r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#);
const EXTERNAL_LINK: &str = lucide!(
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);
const CHEVRON_LEFT: &str = lucide!(r#"<path d="m15 18-6-6 6-6"/>"#);
const CHEVRON_RIGHT: &str = lucide!(r#"<path d="m9 18 6-6-6-6"/>"#);
const FOLDER: &str = lucide!(
    r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);

/// Default query of a tab (`is:pr is:open` / `is:issue is:open`).
fn default_query(kind: TaskKind) -> String {
    match kind {
        TaskKind::PullRequest => "is:pr is:open".to_owned(),
        TaskKind::Issue => "is:issue is:open".to_owned(),
    }
}

/// Providers hidden in Settings leave the source switch, except the one being shown.
fn visible_task_providers(state: &State) -> Vec<TaskSourceFilter> {
    let prefs = state.pane_prefs();
    let source = state.forge_tasks().source;
    TaskSourceFilter::PROVIDERS
        .into_iter()
        .filter(|provider| {
            *provider == source
                || match provider {
                    TaskSourceFilter::GitHub => prefs.task_show_github,
                    TaskSourceFilter::GitLab => prefs.task_show_gitlab,
                    TaskSourceFilter::Linear => prefs.task_show_linear,
                    TaskSourceFilter::Jira => prefs.task_show_jira,
                    TaskSourceFilter::All => true,
                }
        })
        .collect()
}

pub(super) fn tasks_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let kind = tasks.tab_kind();
    let k = |name: &str| format!("{key_prefix}{name}");

    let header = tasks_header(state, main_w, key_prefix);
    let tabs = tasks_tabs(state, main_w, key_prefix);
    let mut out = col()
        .key(k("tasks.filters"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(tabs)
        .child(hairline(divider(), 1.0));
    let mut used = HEADER_H + 1.0 + TABS_H + 1.0;

    if tasks.projects_tab {
        out = out.child(crate::view::forge_projects::projects_pane(
            state,
            main_w,
            (height - used).max(80.0),
            key_prefix,
        ));
        if tasks.scope_open {
            out = out.child(scope_menu(state, main_w, height, key_prefix));
        }
        return out;
    }

    for notice in source_notices(state, main_w) {
        out = out.child(notice);
        used += NOTICE_H;
    }
    let cols = columns(kind, inner);
    let fixed: f32 = ID_W + ACTIONS_W + cols.iter().map(|c| c.width()).sum::<f32>();
    let slots = cols.len() as f32 + 2.0;
    let title_w = (inner - fixed - GAP * slots).max(80.0);
    out = out
        .child(table_head(&cols, main_w, title_w))
        .child(hairline(over(divider(), t().surface), 1.0));
    used += THEAD_H + 1.0;
    if let Some(row_el) = failure_row(state, main_w, key_prefix) {
        out = out.child(row_el);
        used += 36.0;
    }

    let (list_top, start, parts) =
        task_list(state, (main_w, height, used, title_w), &cols, key_prefix);
    out = out.children(parts);
    // Popovers: the Filters panel, a row's start menu and the scope menu.
    if tasks.filters_open {
        out = out.child(filters_popover(state, main_w, height, key_prefix));
    }
    if let Some(index) = tasks.start_menu
        && let Some(menu) = row_menu(state, index, main_w, list_top, start, key_prefix)
    {
        out = out.child(menu);
    }
    if tasks.scope_open {
        out = out.child(scope_menu(state, main_w, height, key_prefix));
    }
    out
}

/// One icon per task source.
fn provider_group(state: &State, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let source = tasks.source;
    let visible_providers = visible_task_providers(state);
    // Header band: title, source switch, project, refresh and New.
    let mut group = row()
        .key(k("tasks.provider"))
        .role("group")
        .label(tr_args(
            "forge.tasks.source_aria",
            &[("value", Arg::Str(source.label()))],
        ))
        .size(
            Size::Fixed(visible_providers.len() as f32 * 24.0 + 6.0),
            Size::Fixed(CONTROL_H),
        )
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_2XS))
        .gap(0.0)
        .align(Align::Center);
    for provider in visible_providers.iter().copied() {
        let key = k(&format!("tasks.provider.{}", provider_key(provider)));
        let active = source == provider;
        let hovered = is_hovered(state, &key);
        group = group.child(
            crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(&key, provider.label(), provider_icon(provider))
                    .icon_size(ICON_MD)
                    .ink(if active || hovered {
                        fg_text()
                    } else {
                        muted()
                    })
                    .fill(if active {
                        fg_u8(ALPHA_SOFT)
                    } else if hovered {
                        fg_u8(ALPHA_ROW_HOVER)
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_SM),
                move |s: &mut State| s.set_tasks_provider(provider),
            )
            .checked(active),
        );
    }
    group
}

/// Which repositories the list covers.
fn scope_button(state: &State, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let scope_text = scope_label(state);
    let scope_shown = fit_text(&scope_text, FS_SMALL, 150.0, true);
    let scope_text_w = text_width_px(&scope_shown, FS_SMALL, true).ceil() + 1.0;
    let scope_w = scope_text_w + 16.0 + 14.0 + 14.0;
    let scope_key = k("tasks.scope");
    let scope_hover = is_hovered(state, &scope_key);

    crate::view::widgets::press::Pressable::new(
        scope_key,
        tr_args(
            "forge.tasks.scope_aria",
            &[("value", Arg::Str(&scope_text))],
        ),
    )
    .rest(if tasks.scope_open || scope_hover {
        fg_u8(ALPHA_ROW_HOVER)
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .checked(tasks.scope_open)
            .size(Size::Fixed(scope_w), Size::Fixed(CONTROL_H))
            .border(composer_border(), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(
                El::text(scope_shown, FS_SMALL, fg_text())
                    .medium()
                    .size(Size::Fixed(scope_text_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        |s: &mut State| s.toggle_tasks_scope(),
    )
}

/// Header band: title, source switch, project, refresh and New.
fn tasks_header(state: &State, main_w: f32, key_prefix: &str) -> El {
    let loading = state.forge_tasks().is_loading();
    let group = provider_group(state, key_prefix);
    let scope_button = scope_button(state, key_prefix);
    let external_button = external_button(state, key_prefix);
    let compact_header = main_w < 620.0;
    row()
        .key(format!("{key_prefix}tasks.title"))
        .size(Size::Fixed(main_w), Size::Fixed(HEADER_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .then_if(!compact_header, |el| {
            el.child(group).child(scope_button).child(external_button)
        })
        .child(spacer())
        .child(if loading {
            text_line(tr("forge.loading"), FS_SMALL, muted(), LINE_H_SMALL)
        } else {
            row().size(Size::Fixed(1.0), Size::Fixed(1.0))
        })
        .child(refresh_button(state, loading, key_prefix))
        .child(new_issue_button(state, main_w, key_prefix))
}

fn refresh_button(state: &State, loading: bool, key_prefix: &str) -> El {
    let k = |name: &str| format!("{key_prefix}{name}");
    let refresh_key = k("tasks.refresh");
    let refresh_hover = is_hovered(state, &refresh_key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &refresh_key,
            &tr("forge.tasks.refresh"),
            icons::svg(AppIcon::Refresh),
        )
        .size(CONTROL_H)
        .icon_size(ICON_LG)
        .ink(if refresh_hover { fg_text() } else { muted() })
        .fill(if refresh_hover {
            fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .busy(loading),
        |s: &mut State| s.refresh_forge_tasks(),
    )
}

fn new_issue_button(state: &State, main_w: f32, key_prefix: &str) -> El {
    let k = |name: &str| format!("{key_prefix}{name}");
    let new_key = k("tasks.new");
    let new_label = tr("forge.tasks.new");
    let new_w = text_width_px(&new_label, FS_BODY, true).ceil() + 1.0;
    let compact_header = main_w < 620.0;

    crate::view::widgets::press::Pressable::new(new_key.clone(), tr("forge.tasks.new"))
        .rest(if is_hovered(state, &new_key) {
            mix(t().accent, t().surface, 90.0)
        } else {
            t().accent
        })
        .build(
            row()
                .size(
                    Size::Fixed(if compact_header {
                        CONTROL_H
                    } else {
                        new_w + 16.0 + 16.0 + 6.0
                    }),
                    Size::Fixed(CONTROL_H),
                )
                .radius(RADIUS_MD)
                .gap(SPACE_SM)
                .center()
                .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, t().on_accent))
                .then_if(!compact_header, |el| {
                    el.child(
                        El::text(new_label, FS_BODY, t().on_accent)
                            .medium()
                            .size(Size::Fixed(new_w), Size::Fixed(LINE_H_BODY)),
                    )
                }),
            |s: &mut State| s.begin_new_issue(),
        )
}

/// The column names of the table.
fn table_head(cols: &[table::Col], main_w: f32, title_w: f32) -> El {
    let head_cell = |text: String, w: f32| {
        El::text(
            fit_text(&text.to_uppercase(), FS_CAPTION, w, true),
            FS_CAPTION,
            muted(),
        )
        .semibold()
        .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
    };
    let mut head = row()
        .size(Size::Fixed(main_w), Size::Fixed(THEAD_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(GAP)
        .align(Align::Center)
        .fill(mix(muted(), t().surface, 5.0))
        .child(head_cell(tr("forge.tasks.col.id"), ID_W))
        .child(head_cell(tr("forge.tasks.col.title"), title_w));
    for col in cols {
        head = head.child(head_cell(col.heading(), col.width()));
    }
    head = head.child(row().size(Size::Fixed(ACTIONS_W), Size::Fixed(1.0)));
    head
}

/// Open the source in the browser.
fn external_button(state: &State, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let external_enabled = if tasks.projects_tab {
        tasks
            .projects
            .table
            .as_ref()
            .is_some_and(|table| !table.url.is_empty())
    } else {
        let repos = state.task_selected_repos();
        repos.len() == 1 && !repos[0].web_url.is_empty()
    };
    let external_key = k("tasks.external");
    let external_hover = is_hovered(state, &external_key);

    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &external_key,
            &tr("forge.tasks.open_external"),
            EXTERNAL_LINK,
        )
        .size(CONTROL_H)
        .icon_size(ICON_MD)
        .ink(if external_enabled {
            if external_hover { fg_text() } else { muted() }
        } else {
            dim()
        })
        .fill(if external_hover && external_enabled {
            fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD),
        |s: &mut State| s.open_tasks_external(),
    )
}

/// Tabs row: pull requests, issues and projects, then the list controls.
fn tasks_tabs(state: &State, main_w: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let source = tasks.source;
    let kind = tasks.tab_kind();
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    // Tabs row: PRs / Issues, Filters and the query box.
    let tabs_gap = if inner < 700.0 { 12.0 } else { 20.0 };
    let mut tabs = row()
        .size(Size::Fixed(main_w), Size::Fixed(TABS_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(tabs_gap)
        .align(Align::Center);
    let tab_kinds: &[TaskKind] =
        if matches!(source, TaskSourceFilter::Linear | TaskSourceFilter::Jira) {
            &[TaskKind::Issue]
        } else {
            &[TaskKind::PullRequest, TaskKind::Issue]
        };
    for &tab in tab_kinds {
        let id = match tab {
            TaskKind::PullRequest => "forge.tasks.tab.prs",
            TaskKind::Issue => "forge.tasks.tab.issues",
        };
        let label = tr(id);
        let active = !tasks.projects_tab && kind == tab;
        let tab_key = k(&format!("tasks.tab.{}", tab_kind_key(tab)));
        tabs = tabs.child(tasks_tab(
            state,
            tab_key,
            label,
            active,
            move |s: &mut State| s.set_tasks_tab(tab),
        ));
    }
    if matches!(source, TaskSourceFilter::GitHub | TaskSourceFilter::All) {
        let label = tr("forge.tasks.tab.projects");
        let active = tasks.projects_tab;
        let tab_key = k("tasks.tab.projects");
        tabs = tabs.child(tasks_tab(state, tab_key, label, active, |s: &mut State| {
            s.open_tasks_projects()
        }));
    }
    tabs = tabs.child(spacer());
    if !tasks.projects_tab {
        // Filters button and query box are list controls; the Projects tab has its own toolbar.
        tabs = tabs.child(filters_button(state, main_w, key_prefix));
        if main_w >= 620.0 {
            let search_w = (inner * 0.26).clamp(150.0, 280.0).floor();
            tabs = tabs.child(query_box(state, &k("tasks.search"), search_w));
        }
    }

    tabs
}

/// One underlined tab of the list.
fn tasks_tab(
    state: &State,
    tab_key: String,
    label: String,
    active: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &tab_key);
    let w = (text_width_px(&label, FS_BODY, true).ceil() + 1.0).max(24.0);

    crate::view::widgets::press::Pressable::new(tab_key, label.clone()).build(
        col()
            .checked(active)
            .size(Size::Fixed(w), Size::Fixed(TABS_H))
            .justify(Justify::End)
            .child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(TABS_H - 2.0))
                    .align(Align::Center)
                    .child(
                        El::text(
                            label,
                            FS_BODY,
                            if active || hovered {
                                fg_text()
                            } else {
                                muted()
                            },
                        )
                        .medium()
                        .size(Size::Fixed(w), Size::Fixed(LINE_H_BODY)),
                    ),
            )
            .child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(2.0))
                    .fill(if active {
                        fg_text()
                    } else {
                        Color::TRANSPARENT
                    }),
            ),
        on_press,
    )
}

fn filters_button(state: &State, main_w: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let filters_key = k("tasks.filters.btn");
    let filters_label = tr("forge.tasks.filters");
    let filters_w = text_width_px(&filters_label, FS_BODY, true).ceil() + 1.0;
    let filters_hover = is_hovered(state, &filters_key);
    let compact_tabs = main_w < 620.0;
    let mut filter_btn =
        crate::view::widgets::press::Pressable::new(filters_key, tr("forge.tasks.filters_aria"))
            .rest(if filters_hover || tasks.filters_open {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(tasks.filters_open)
                    .size(
                        Size::Fixed(if compact_tabs {
                            CONTROL_H
                        } else {
                            filters_w + 12.0 * 2.0 + 16.0 + 6.0
                        }),
                        Size::Fixed(CONTROL_H),
                    )
                    .border(composer_border(), 1.0)
                    .radius(RADIUS_MD)
                    .gap(SPACE_SM)
                    .center()
                    .child(El::icon(FILTER, ICON_LG, fg_text())),
                |s: &mut State| s.toggle_tasks_filters(),
            );
    if !compact_tabs {
        filter_btn = filter_btn.child(
            El::text(filters_label, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(filters_w), Size::Fixed(LINE_H_BODY)),
        );
    }
    filter_btn
}

/// One muted notice per source that cannot be reached.
fn source_notices(state: &State, main_w: f32) -> Vec<El> {
    let tasks = state.forge_tasks();
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let mut notices = Vec::new();
    for (name, error) in tasks.source_errors() {
        let text = tr_args(
            "forge.tasks.unavailable",
            &[("source", Arg::Str(name)), ("detail", Arg::Str(&error))],
        );
        let shown = fit_text(&text, FS_SMALL, inner - 24.0, false);
        notices.push(
            row()
                .size(Size::Fixed(main_w), Size::Fixed(NOTICE_H))
                .padding(Edges::xy(GUTTER, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(El::icon(CIRCLE_ALERT, ICON_MD, muted()))
                .child(text_line(shown, FS_SMALL, muted(), LINE_H_SMALL)),
        );
    }
    notices
}

/// The page of tasks and its pagination, with where the list starts.
fn task_list(
    state: &State,
    (main_w, height, used, title_w): (f32, f32, f32, f32),
    cols: &[table::Col],
    key_prefix: &str,
) -> (f32, usize, Vec<El>) {
    let tasks = state.forge_tasks();
    let k = |name: &str| format!("{key_prefix}{name}");
    let loading = tasks.is_loading();
    let mut parts: Vec<El> = Vec::new();
    let visible = tasks.visible_tasks();
    let total = visible.len();
    let pages = total.div_ceil(crate::state::TasksPage::PAGE_SIZE).max(1);
    let page = tasks.page.min(pages - 1);
    let (start, end) = tasks.page_bounds(total);
    let paged: Vec<&ForgeTask> = visible[start..end].iter().collect();
    let pagination_h = if pages > 1 { 44.0 } else { 0.0 };
    let list_h = (height - used - pagination_h).max(40.0);
    let list_top = used;
    if visible.is_empty() && loading {
        parts.push(loading_pane(&tr("forge.tasks.loading"), main_w, 160.0));
    } else if visible.is_empty() {
        parts.push(empty_state(
            &tr("forge.tasks.none"),
            &tr("forge.tasks.use_hint"),
            None,
            main_w,
            160.0,
        ));
    } else {
        let mut list = col()
            .key(k("tasks.list"))
            .role("list")
            .label(tr("forge.tasks.title"))
            .gap(0.0);
        for (offset, task) in paged.iter().enumerate() {
            let index = start + offset;
            list = list.child(task_row(
                state, index, task, main_w, title_w, cols, key_prefix,
            ));
        }
        let content_h = paged.len() as f32 * ROW_H;
        parts.push(scrollable_page(
            state,
            Some(crate::state::ScrollRegion::Tasks),
            col().child(list.size(Size::Fixed(main_w), Size::Fixed(content_h))),
            tasks.scroll_offset(),
            main_w,
            list_h,
            main_w,
        ));
        if pages > 1 {
            parts.push(pagination_bar(state, pages, page, main_w, key_prefix));
        }
    }

    (list_top, start, parts)
}
