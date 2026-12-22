//! The Tasks page (`TaskPage`): header with the source switch, PRs / Issues tabs, the Filters
//! popover and the query box, a notice for unavailable sources, and the table of pull requests
//! (reviewers, checks, merge, updated) or issues (assignees, status, updated) with a Start button
//! that opens a workspace from the item.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{ForgeTask, QueryState, TaskKind, TaskSourceFilter};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::i18n::{tr, tr_args};
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::ALPHA_FAINT;
use crate::view::theme::{
    ALPHA_ROW_HOVER, ALPHA_SOFT, FS_3XS, ICON_LG, ICON_MD, ICON_SM, RADIUS_LG, RADIUS_SM,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, composer_border, dim, divider, edges, fg_body, fg_text,
    muted, over, red, yellow,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    fixed_label_semibold, ghost_hover_fill, hairline, is_hovered, keycap, loading_pane,
    popover_surface, spacer,
};

const GUTTER: f32 = 24.0;
const HEADER_H: f32 = 51.0;
const TABS_H: f32 = 41.0;
const NOTICE_H: f32 = 32.0;
const THEAD_H: f32 = 32.0;
const ROW_H: f32 = 60.0;
const CONTROL_H: f32 = 28.0;
const GAP: f32 = 12.0;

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

const GITHUB: &str = lucide!(
    r#"<path d="M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4"/><path d="M9 18c-4.51 2-5-2-7-2"/>"#
);
const GITLAB: &str = lucide!(
    r#"<path d="m22 13.29-3.33-10a.42.42 0 0 0-.14-.18.38.38 0 0 0-.22-.11.39.39 0 0 0-.23.07.42.42 0 0 0-.14.18l-2.26 6.67H8.32L6.1 3.26a.42.42 0 0 0-.1-.18.38.38 0 0 0-.26-.08.39.39 0 0 0-.23.07.42.42 0 0 0-.14.18L2 13.29a.74.74 0 0 0 .27.83L12 21l9.69-6.88a.71.71 0 0 0 .31-.83Z"/>"#
);
const LINEAR: &str = lucide!(
    r#"<circle cx="12" cy="12" r="9"/><path d="M4.5 14.5 9.5 19.5"/><path d="M3.5 10.5 13.5 20.5"/><path d="M6 6.5 17.5 18"/>"#
);
const JIRA: &str =
    lucide!(r#"<path d="M12 3 4 11l4 4 4-4 4-4z"/><path d="m12 11-4 4 4 4 8-8-4-4z"/>"#);
const PULL_REQUEST: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><line x1="6" x2="6" y1="9" y2="21"/>"#
);
const PULL_REQUEST_DRAFT: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M18 6h.01"/><path d="M6 9v12"/><path d="M18 9v3"/>"#
);
const FILTER: &str =
    lucide!(r#"<path d="M21 4H3"/><path d="M18 8H6"/><path d="M15 12H9"/><path d="M12 16h0"/>"#);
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

/// The brand glyph of a source.
fn provider_icon(source: TaskSourceFilter) -> &'static str {
    match source {
        TaskSourceFilter::GitLab => GITLAB,
        TaskSourceFilter::Linear => LINEAR,
        TaskSourceFilter::Jira => JIRA,
        _ => GITHUB,
    }
}

fn provider_key(source: TaskSourceFilter) -> &'static str {
    match source {
        TaskSourceFilter::GitLab => "gitlab",
        TaskSourceFilter::Linear => "linear",
        TaskSourceFilter::Jira => "jira",
        _ => "github",
    }
}

fn line(text: impl Into<String>, size: f32, color: Color, height: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(height))
}

/// A semantic tone: foreground colour, tinted fill and border over the page.
#[derive(Clone, Copy)]
struct Tone {
    fg: Color,
    fill: Color,
    border: Color,
}

fn tone(color: Color) -> Tone {
    let bg = t().background;
    Tone {
        fg: color,
        fill: mix(color, bg, 10.0),
        border: mix(color, bg, 30.0),
    }
}

fn tone_neutral() -> Tone {
    let bg = t().background;
    Tone {
        fg: muted(),
        fill: mix(muted(), bg, 10.0),
        border: mix(muted(), bg, 30.0),
    }
}

fn tone_merged() -> Tone {
    tone(t().callout_important)
}

/// Small bordered pill for task labels, optionally with a leading glyph.
fn pill(label: &str, glyph: Option<&'static str>, tone: Tone, max_w: f32) -> El {
    let g = glyph.map(|key| (key, tone.fg));
    crate::view::widgets::badge_pill_glyph(
        label,
        FS_TINY - 1.0,
        g,
        tone.fg,
        tone.fill,
        Some((tone.border, 1.0)),
        8.0,
        20.0,
        10.0,
        max_w,
    )
}

/// A 20 px initials avatar: the login's first letters over a tint hashed from the name.
fn avatar(login: &str) -> El {
    use crate::view::brand as rt;
    let palette = [
        rt::FORGE_BLUE,
        rt::FORGE_GREEN,
        rt::FORGE_YELLOW,
        rt::FORGE_PINK,
        rt::FORGE_PURPLE,
        rt::FORGE_ORANGE,
    ];
    let hash = login
        .bytes()
        .fold(7usize, |h, b| h.wrapping_mul(31) ^ usize::from(b));
    let color = palette[hash % palette.len()];
    let initials: String = login
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let w = text_width_px(&initials, 10.0, true).ceil() + 1.0;
    row()
        .size(Size::Fixed(20.0), Size::Fixed(20.0))
        .fill(mix(color, t().background, 22.0))
        .border(t().background, 2.0)
        .radius(RADIUS_LG)
        .center()
        .child(
            El::text(initials, FS_3XS, color)
                .semibold()
                .size(Size::Fixed(w), Size::Fixed(14.0)),
        )
}

/// Overlapping avatars (up to three) and a `+n` for the rest.
fn avatar_stack(people: &[String], empty: &str, width: f32) -> El {
    if people.is_empty() {
        return line(empty, FS_SMALL, dim(), 16.0);
    }
    let shown = people.iter().take(3);
    let count = people.len().min(3) as f32;
    let mut stack = row()
        .size(
            Size::Fixed(20.0 * count + 2.0 * (count - 1.0)),
            Size::Fixed(20.0),
        )
        .align(Align::Center)
        .gap(2.0);
    for login in shown {
        stack = stack.child(avatar(login));
    }
    let mut out = row()
        .size(Size::Fixed(width), Size::Fixed(20.0))
        .gap(8.0)
        .align(Align::Center)
        .child(stack);
    if people.len() > 3 {
        out = out.child(line(
            format!("+{}", people.len() - 3),
            FS_TINY,
            muted(),
            14.0,
        ));
    }
    out
}

/// How a state word reads on the status chips: green open, purple merged, red or grey closed.
fn state_tone(state: &str) -> Tone {
    let lower = state.to_ascii_lowercase();
    if lower.contains("merge") {
        tone_merged()
    } else if lower.contains("clos") || lower.contains("cancel") {
        tone_neutral()
    } else if lower.contains("done") || lower.contains("complete") || lower.contains("resolved") {
        tone_merged()
    } else {
        tone(t().success)
    }
}

fn state_label(state: &str) -> String {
    let lower = state.to_ascii_lowercase();
    if lower == "open" || lower == "opened" {
        tr("forge.tasks.status.open")
    } else if lower == "closed" {
        tr("forge.tasks.status.closed")
    } else if lower.contains("merge") {
        tr("forge.tasks.merge.merged")
    } else {
        state.to_owned()
    }
}

/// `PRChecksCell`: a pill with the check outcome.
fn checks_cell(task: &ForgeTask, width: f32) -> El {
    let (mut passed, mut failed, mut pending) = (0usize, 0usize, 0usize);
    for part in task.checks.split(", ") {
        let mut words = part.split_whitespace();
        let (Some(count), Some(kind)) = (words.next(), words.next()) else {
            continue;
        };
        let count = count.parse::<usize>().unwrap_or(0);
        match kind {
            "passed" => passed += count,
            "failed" => failed += count,
            "pending" => pending += count,
            _ => {}
        }
    }
    let total = passed + failed + pending;
    let (label, glyph, tone) = if total == 0 {
        (tr("forge.tasks.checks.none"), "minus", tone_neutral())
    } else if failed > 0 {
        (
            tr_args(
                "forge.tasks.checks.failing",
                &[("count", Arg::Usize(failed))],
            ),
            "alert",
            tone(red()),
        )
    } else if pending > 0 {
        (
            tr_args(
                "forge.tasks.checks.pending",
                &[("count", Arg::Usize(pending))],
            ),
            "clock",
            tone(yellow()),
        )
    } else {
        (
            tr_args(
                "settings_a.tasks.checks_all_passed",
                &[("n", Arg::Usize(total))],
            ),
            "check",
            tone(t().success),
        )
    };
    let icon = match glyph {
        "alert" => Some(CIRCLE_ALERT),
        "clock" => Some(CLOCK),
        "check" => Some(CHECK_CIRCLE),
        _ => None,
    };
    pill(&label, icon, tone, width)
}

/// `PRMergeCell`: where the pull request stands for merging.
fn merge_cell(task: &ForgeTask, width: f32) -> El {
    let state = task.state.to_ascii_lowercase();
    let (label, tone) = if state.contains("merge") {
        (tr("forge.tasks.merge.merged"), tone_merged())
    } else if state.contains("clos") {
        (tr("forge.tasks.merge.closed"), tone_neutral())
    } else if task.draft || task.merge_state == "DRAFT" {
        (tr("forge.tasks.merge.draft"), tone_neutral())
    } else {
        match task.merge_state.as_str() {
            "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => {
                (tr("forge.tasks.merge.ready"), tone(t().success))
            }
            "DIRTY" => (tr("forge.tasks.merge.conflicts"), tone(red())),
            "BLOCKED" | "BEHIND" => (tr("forge.tasks.merge.blocked"), tone(yellow())),
            _ if task.mergeable.eq_ignore_ascii_case("CONFLICTING") => {
                (tr("forge.tasks.merge.conflicts"), tone(red()))
            }
            _ => (tr("forge.tasks.merge.checking"), tone_neutral()),
        }
    };
    let glyph = if state.contains("merge") || label == tr("forge.tasks.merge.ready") {
        Some(GIT_MERGE)
    } else {
        None
    };
    pill(&label, glyph, tone, width)
}

/// One column of the table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Col {
    Reviewers,
    Checks,
    Merge,
    Assignees,
    Status,
    Updated,
}

impl Col {
    fn width(self) -> f32 {
        match self {
            Self::Reviewers => REVIEWERS_W,
            Self::Checks => CHECKS_W,
            Self::Merge => MERGE_W,
            Self::Assignees => ASSIGNEES_W,
            Self::Status => STATUS_W,
            Self::Updated => UPDATED_W,
        }
    }

    fn heading(self) -> String {
        tr(match self {
            Self::Reviewers => "forge.tasks.col.reviewers",
            Self::Checks => "forge.tasks.col.checks",
            Self::Merge => "forge.tasks.col.merge",
            Self::Assignees => "forge.tasks.col.assignees",
            Self::Status => "forge.tasks.col.status",
            Self::Updated => "forge.tasks.col.updated",
        })
    }
}

/// The columns that fit: drop Merge, Reviewers, Updated and Checks (in that order) until the
/// title keeps its minimum.
fn columns(kind: TaskKind, inner: f32) -> Vec<Col> {
    let mut cols = match kind {
        TaskKind::PullRequest => vec![Col::Reviewers, Col::Checks, Col::Merge, Col::Updated],
        TaskKind::Issue => vec![Col::Assignees, Col::Status, Col::Updated],
    };
    let used = |cols: &[Col]| {
        ID_W + ACTIONS_W
            + cols.iter().map(|c| c.width()).sum::<f32>()
            + GAP * (cols.len() as f32 + 2.0)
    };
    for drop in [
        Col::Merge,
        Col::Reviewers,
        Col::Assignees,
        Col::Updated,
        Col::Checks,
    ] {
        if inner - used(&cols) >= TITLE_MIN_W {
            break;
        }
        cols.retain(|c| *c != drop);
    }
    cols
}

fn tab_kind_key(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::PullRequest => "prs",
        TaskKind::Issue => "issues",
    }
}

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

/// Label of the repository scope button.
fn scope_label(state: &State) -> String {
    let tasks = state.forge_tasks();
    match &tasks.repo_filter {
        None => tr("forge.tasks.scope.all"),
        Some(list) => {
            if list.len() == 1 {
                state
                    .task_repos()
                    .into_iter()
                    .find(|repo| list.contains(&repo.path))
                    .map(|repo| repo.label)
                    .unwrap_or_else(|| tr("forge.tasks.scope.one"))
            } else if list.is_empty() {
                tr("forge.tasks.scope.none")
            } else {
                tr_args(
                    "a11y_i18n.plural.forge.tasks.scope.count",
                    &[("count", Arg::Usize(list.len()))],
                )
            }
        }
    }
}

/// The repository scope menu: every known repository toggles in or out; "All projects" resets.
fn scope_menu(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let repos = state.task_repos();
    let k = |name: &str| format!("{key_prefix}{name}");
    let width = 250.0_f32.min(main_w - 2.0 * GUTTER);
    let row_h = 28.0;
    let panel_h = (16.0 + row_h * (repos.len() as f32 + 1.0)).min(height - HEADER_H - 16.0);
    let mut panel = popover_surface(k("tasks.scope.panel"))
        .role("menu")
        .label(tr("forge.tasks.scope_aria"))
        .padding(Edges::all(8.0))
        .gap(0.0);
    let all_active = tasks.repo_filter.is_none();
    let all_key = k("tasks.scope.all");
    panel = panel.child(
        crate::view::widgets::press::Pressable::new(all_key.clone(), tr("forge.tasks.scope.all"))
            .rest(if is_hovered(state, &all_key) {
                ghost_hover_fill()
            } else if all_active {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(all_active)
                    .size(Size::Fixed(width - 16.0), Size::Fixed(row_h))
                    .radius(RADIUS_SM)
                    .padding(edges(8.0, 0.0, 8.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(El::text(tr("forge.tasks.scope.all"), FS_SMALL, fg_text()))
                    .child(spacer())
                    .child(if all_active {
                        line("✓", FS_SMALL, fg_text(), 16.0)
                    } else {
                        row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                    }),
                |s: &mut State| s.tasks_scope_all(),
            ),
    );
    for (index, repo) in repos.iter().enumerate() {
        let active = tasks
            .repo_filter
            .as_ref()
            .is_none_or(|list| list.contains(&repo.path));
        let key = k(&format!("tasks.scope.item.{index}"));
        let path = repo.path.clone();
        let shown = fit_text(&repo.label, FS_SMALL, width - 16.0 - 16.0 - 16.0, false);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(key.clone(), repo.label.clone())
                .rest(if is_hovered(state, &key) {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(active)
                        .size(Size::Fixed(width - 16.0), Size::Fixed(row_h))
                        .radius(RADIUS_SM)
                        .padding(edges(8.0, 0.0, 8.0, 0.0))
                        .gap(6.0)
                        .align(Align::Center)
                        .child(El::icon(FOLDER, ICON_MD, muted()))
                        .child(El::text(shown, FS_SMALL, fg_text()).size(
                            Size::Fixed(width - 16.0 - 16.0 - 16.0 - 19.0),
                            Size::Fixed(16.0),
                        ))
                        .child(spacer())
                        .child(if active {
                            line("✓", FS_SMALL, fg_text(), 16.0)
                        } else {
                            row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                        }),
                    move |s: &mut State| s.tasks_scope_toggle(&path),
                ),
        );
    }
    let title_w = text_width_px(&tr("forge.tasks.title"), 16.0, true).ceil() + 2.0;
    let switch_w = visible_task_providers(state).len() as f32 * 24.0;
    let x = (GUTTER + title_w + 6.0 + 4.0 + 6.0 + switch_w + 6.0 + 6.0)
        .min((main_w - GUTTER - width).max(GUTTER));
    let y = HEADER_H - 2.0;
    let scrim = row()
        .key(k("tasks.scope.scrim"))
        .role("button")
        .label(tr("forge.tasks.scope_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_tasks_scope());
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            panel
                .size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(x, y),
        )
}

/// The amber partial-failure row shown under the table header.
fn failure_row(state: &State, main_w: f32, key_prefix: &str) -> Option<El> {
    let (failed, count) = state.forge_tasks().failure_summary()?;
    let text = tr_args(
        "a11y_i18n.plural.forge.tasks.projects_failed",
        &[("failed", Arg::Usize(failed)), ("count", Arg::Usize(count))],
    );
    let amber = yellow();
    Some(
        row()
            .key(format!("{key_prefix}tasks.error.projects"))
            .role("status")
            .label(text.clone())
            .size(Size::Fixed(main_w), Size::Fixed(36.0))
            .fill(mix(amber, t().background, 10.0))
            .border(mix(amber, t().background, 28.0), 1.0)
            .padding(Edges::xy(GUTTER, 0.0))
            .align(Align::Center)
            .child(line(text, FS_BODY - 0.5, amber, 18.0)),
    )
}

/// Pagination footer: Previous, page numbers, Next.
fn pagination_bar(
    state: &State,
    pages: usize,
    current: usize,
    main_w: f32,
    key_prefix: &str,
) -> El {
    let k = |name: &str| format!("{key_prefix}{name}");
    let btn_w = 96.0;
    let num_w = 32.0;
    let mut bar = row()
        .key(k("tasks.pagination"))
        .role("navigation")
        .label(tr("forge.tasks.pagination_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(44.0))
        .border(over(divider(), t().background), 1.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(4.0);
    let prev_key = k("tasks.page.prev");
    let prev_hover = is_hovered(state, &prev_key);
    let prev_enabled = current > 0;
    let prev_color = if prev_enabled { fg_text() } else { dim() };
    bar = bar.child(
        crate::view::widgets::press::Pressable::new(
            prev_key.clone(),
            tr("forge.tasks.pagination_prev"),
        )
        .rest(if prev_hover && prev_enabled {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(btn_w), Size::Fixed(30.0))
                .radius(RADIUS_MD)
                .center()
                .gap(4.0)
                .child(El::icon(CHEVRON_LEFT, ICON_MD, prev_color))
                .child(line(
                    tr("forge.tasks.pagination_prev"),
                    FS_SMALL,
                    prev_color,
                    16.0,
                )),
            |s: &mut State| s.tasks_prev_page(),
        ),
    );
    let entries: Vec<Option<usize>> = if pages <= 7 {
        (0..pages).map(Some).collect()
    } else {
        let mut out: Vec<Option<usize>> = Vec::new();
        out.push(Some(0));
        let start = current.saturating_sub(1).max(1);
        let end = (current + 1).min(pages - 2);
        if start > 1 {
            out.push(None);
        }
        for page in start..=end {
            out.push(Some(page));
        }
        if end + 1 < pages - 1 {
            out.push(None);
        }
        out.push(Some(pages - 1));
        out
    };
    for (index, entry) in entries.into_iter().enumerate() {
        match entry {
            None => {
                bar = bar.child(
                    row()
                        .size(Size::Fixed(num_w), Size::Fixed(30.0))
                        .center()
                        .child(line("...", FS_SMALL, muted(), 16.0)),
                );
            }
            Some(page) => {
                let key = k(&format!("tasks.page.{page}"));
                let hovered = is_hovered(state, &key);
                let active = page == current;
                bar = bar.child(
                    crate::view::widgets::press::Pressable::new(
                        key.clone(),
                        tr_args(
                            "forge.tasks.pagination_page",
                            &[("page", Arg::Usize(page + 1))],
                        ),
                    )
                    .rest(if active {
                        fg_text()
                    } else if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(num_w), Size::Fixed(num_w))
                            .radius(RADIUS_MD)
                            .center()
                            .child(El::text(
                                (page + 1).to_string(),
                                FS_SMALL,
                                if active { t().background } else { muted() },
                            )),
                        move |s: &mut State| s.tasks_goto_page(page),
                    ),
                );
                let _ = index;
            }
        }
    }
    let next_key = k("tasks.page.next");
    let next_hover = is_hovered(state, &next_key);
    let next_enabled = current + 1 < pages;
    let next_color = if next_enabled { fg_text() } else { dim() };
    bar.child(
        crate::view::widgets::press::Pressable::new(
            next_key.clone(),
            tr("forge.tasks.pagination_next"),
        )
        .rest(if next_hover && next_enabled {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(btn_w), Size::Fixed(30.0))
                .radius(RADIUS_MD)
                .center()
                .gap(4.0)
                .child(line(
                    tr("forge.tasks.pagination_next"),
                    FS_SMALL,
                    next_color,
                    16.0,
                ))
                .child(El::icon(CHEVRON_RIGHT, ICON_MD, next_color)),
            |s: &mut State| s.tasks_next_page(),
        ),
    )
}

pub(super) fn tasks_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let loading = tasks.is_loading();
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let kind = tasks.tab_kind();
    let source = tasks.source;
    let k = |name: &str| format!("{key_prefix}{name}");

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
        .padding(Edges::all(2.0))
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
    let scope_text = scope_label(state);
    let scope_shown = fit_text(&scope_text, FS_SMALL, 150.0, true);
    let scope_text_w = text_width_px(&scope_shown, FS_SMALL, true).ceil() + 1.0;
    let scope_w = scope_text_w + 16.0 + 14.0 + 14.0;
    let scope_key = k("tasks.scope");
    let scope_hover = is_hovered(state, &scope_key);
    let scope_button = crate::view::widgets::press::Pressable::new(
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
            .padding(edges(8.0, 0.0, 6.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .child(
                El::text(scope_shown, FS_SMALL, fg_text())
                    .medium()
                    .size(Size::Fixed(scope_text_w), Size::Fixed(16.0)),
            )
            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        |s: &mut State| s.toggle_tasks_scope(),
    );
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
    let external_button = crate::view::widgets::controls::icon_button(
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
    );
    let refresh_key = k("tasks.refresh");
    let refresh_hover = is_hovered(state, &refresh_key);
    let new_key = k("tasks.new");
    let new_label = tr("forge.tasks.new");
    let new_w = text_width_px(&new_label, FS_BODY, true).ceil() + 1.0;
    let compact_header = main_w < 620.0;
    let header = row()
        .key(k("tasks.title"))
        .heading(1)
        .label(tr("forge.tasks.title"))
        .size(Size::Fixed(main_w), Size::Fixed(HEADER_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .align(Align::Center)
        .gap(6.0)
        .child(fixed_label_semibold(
            &tr("forge.tasks.title"),
            16.0,
            fg_text(),
            24.0,
        ))
        .child(row().size(Size::Fixed(4.0), Size::Fixed(1.0)))
        .then_if(!compact_header, |el| {
            el.child(group).child(scope_button).child(external_button)
        })
        .child(spacer())
        .child(if loading {
            line(tr("forge.loading"), FS_SMALL, muted(), 17.0)
        } else {
            row().size(Size::Fixed(1.0), Size::Fixed(1.0))
        })
        .child(crate::view::widgets::controls::icon_button(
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
        ))
        .child(
            crate::view::widgets::press::Pressable::new(new_key.clone(), tr("forge.tasks.new"))
                .rest(if is_hovered(state, &new_key) {
                    mix(t().primary, t().background, 90.0)
                } else {
                    t().primary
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
                        .gap(6.0)
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::Plus),
                            ICON_MD,
                            t().primary_foreground,
                        ))
                        .then_if(!compact_header, |el| {
                            el.child(
                                El::text(new_label, FS_BODY, t().primary_foreground)
                                    .medium()
                                    .size(Size::Fixed(new_w), Size::Fixed(18.0)),
                            )
                        }),
                    |s: &mut State| s.begin_new_issue(),
                ),
        );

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
        let hovered = is_hovered(state, &tab_key);
        let w = text_width_px(&label, FS_BODY, true).ceil() + 1.0;
        tabs = tabs.child(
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
                                .size(Size::Fixed(w), Size::Fixed(18.0)),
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
                move |s: &mut State| s.set_tasks_tab(tab),
            ),
        );
    }
    if matches!(source, TaskSourceFilter::GitHub | TaskSourceFilter::All) {
        let label = tr("forge.tasks.tab.projects");
        let active = tasks.projects_tab;
        let tab_key = k("tasks.tab.projects");
        let hovered = is_hovered(state, &tab_key);
        let w = text_width_px(&label, FS_BODY, true).ceil() + 1.0;
        tabs = tabs.child(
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
                                .size(Size::Fixed(w), Size::Fixed(18.0)),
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
                |s: &mut State| s.open_tasks_projects(),
            ),
        );
    }
    tabs = tabs.child(spacer());
    if !tasks.projects_tab {
        // Filters button and query box are list controls; the Projects tab has its own toolbar.

        let filters_key = k("tasks.filters.btn");
        let filters_label = tr("forge.tasks.filters");
        let filters_w = text_width_px(&filters_label, FS_BODY, true).ceil() + 1.0;
        let filters_hover = is_hovered(state, &filters_key);
        let compact_tabs = main_w < 620.0;
        let mut filter_btn = crate::view::widgets::press::Pressable::new(
            filters_key,
            tr("forge.tasks.filters_aria"),
        )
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
                .gap(6.0)
                .center()
                .child(El::icon(FILTER, ICON_LG, fg_text())),
            |s: &mut State| s.toggle_tasks_filters(),
        );
        if !compact_tabs {
            filter_btn = filter_btn.child(
                El::text(filters_label, FS_BODY, fg_text())
                    .medium()
                    .size(Size::Fixed(filters_w), Size::Fixed(18.0)),
            );
        }
        tabs = tabs.child(filter_btn);
        if !compact_tabs {
            let search_w = (inner * 0.26).clamp(150.0, 280.0).floor();
            tabs = tabs.child(query_box(state, &k("tasks.search"), search_w));
        }
    }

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

    // Unavailable sources: a muted notice per source.
    for (name, error) in tasks.source_errors() {
        let text = tr_args(
            "forge.tasks.unavailable",
            &[("source", Arg::Str(name)), ("detail", Arg::Str(&error))],
        );
        let shown = fit_text(&text, FS_BODY - 0.5, inner - 24.0, false);
        out = out.child(
            row()
                .size(Size::Fixed(main_w), Size::Fixed(NOTICE_H))
                .padding(Edges::xy(GUTTER, 0.0))
                .gap(10.0)
                .align(Align::Center)
                .child(El::icon(CIRCLE_ALERT, ICON_MD, muted()))
                .child(line(shown, FS_BODY - 0.5, muted(), 18.0)),
        );
        used += NOTICE_H;
    }

    // Table header.
    let cols = columns(kind, inner);
    let fixed: f32 = ID_W + ACTIONS_W + cols.iter().map(|c| c.width()).sum::<f32>();
    let slots = cols.len() as f32 + 2.0;
    let title_w = (inner - fixed - GAP * slots).max(80.0);
    let head_cell = |text: String, w: f32| {
        El::text(
            fit_text(&text.to_uppercase(), FS_TINY, w, true),
            FS_TINY,
            muted(),
        )
        .semibold()
        .size(Size::Fixed(w), Size::Fixed(16.0))
    };
    let mut head = row()
        .size(Size::Fixed(main_w), Size::Fixed(THEAD_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(GAP)
        .align(Align::Center)
        .fill(mix(muted(), t().background, 5.0))
        .child(head_cell(tr("forge.tasks.col.id"), ID_W))
        .child(head_cell(tr("forge.tasks.col.title"), title_w));
    for col in &cols {
        head = head.child(head_cell(col.heading(), col.width()));
    }
    head = head.child(row().size(Size::Fixed(ACTIONS_W), Size::Fixed(1.0)));
    out = out
        .child(head)
        .child(hairline(over(divider(), t().background), 1.0));
    used += THEAD_H + 1.0;
    if let Some(row_el) = failure_row(state, main_w, key_prefix) {
        out = out.child(row_el);
        used += 36.0;
    }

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
        out = out.child(loading_pane(&tr("forge.tasks.loading"), main_w, 160.0));
    } else if visible.is_empty() {
        out = out.child(
            col()
                .size(Size::Fixed(main_w), Size::Fixed(160.0))
                .center()
                .gap(6.0)
                .child(line(tr("forge.tasks.none"), FS_BODY, muted(), 20.0))
                .child(line(tr("forge.tasks.use_hint"), FS_SMALL, dim(), 18.0)),
        );
    } else {
        let mut list = col()
            .key(k("tasks.list"))
            .role("list")
            .label(tr("forge.tasks.title"))
            .gap(0.0);
        for (offset, task) in paged.iter().enumerate() {
            let index = start + offset;
            list = list.child(task_row(
                state, index, task, main_w, title_w, &cols, key_prefix,
            ));
        }
        let content_h = paged.len() as f32 * ROW_H;
        out = out.child(scrollable_page(
            state,
            Some(crate::state::ScrollRegion::Tasks),
            col().child(list.size(Size::Fixed(main_w), Size::Fixed(content_h))),
            tasks.scroll_offset(),
            main_w,
            list_h,
            main_w,
        ));
        if pages > 1 {
            out = out.child(pagination_bar(state, pages, page, main_w, key_prefix));
        }
    }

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

/// The query box: search glyph, the query (or the text being typed) and a clear button.
fn query_box(state: &State, key: &str, width: f32) -> El {
    let tasks = state.forge_tasks();
    let editing = tasks.query_draft.is_some();
    let text = tasks
        .query_draft
        .clone()
        .unwrap_or_else(|| tasks.parsed_query().serialize());
    let hovered = is_hovered(state, key);
    let show_hint = !editing && tasks.query == default_query(tasks.tab_kind());
    let hint_w = if show_hint {
        18.0 + 18.0 + 4.0 + 8.0
    } else {
        0.0
    };
    let room = (width - 10.0 - 14.0 - 8.0 - 8.0 - 24.0 - hint_w).max(40.0);
    let shown = if text.is_empty() {
        fit_text(&tr("forge.tasks.search_placeholder"), FS_BODY, room, false)
    } else if editing {
        // Keep the end of what is being typed in view.
        let mut tail = text.clone();
        while text_width_px(&tail, FS_BODY, false) > room - 2.0 && tail.chars().count() > 1 {
            tail.remove(0);
        }
        tail
    } else {
        fit_text(&text, FS_BODY, room, false)
    };
    let text_w = text_width_px(&shown, FS_BODY, false).ceil() + 1.0;
    let mut field = row()
        .key(key.to_owned())
        .role("text")
        .label(tr("forge.tasks.search_aria"))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(CONTROL_H))
        .border(
            if editing {
                t().chat_focus_ring
            } else if hovered {
                over(t().input, t().background)
            } else {
                over(divider(), t().background)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().background, 2.0))
        .radius(RADIUS_MD)
        .padding(edges(10.0, 0.0, 6.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.tasks_query_focus())
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(
            El::text(
                shown,
                FS_BODY,
                if text.is_empty() { dim() } else { fg_text() },
            )
            .size(Size::Fixed(text_w), Size::Fixed(18.0)),
        );
    if editing {
        field = field.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(16.0))
                .fill(fg_text())
                .blink(),
        );
    }
    field = field.child(spacer());
    if !text.is_empty() {
        let clear_key = format!("{key}.clear");
        let clear_hover = is_hovered(state, &clear_key);
        field = field.child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &clear_key,
                &tr("forge.tasks.search_clear"),
                icons::svg(AppIcon::Close),
            )
            .icon_size(ICON_SM)
            .ink(if clear_hover { fg_text() } else { muted() })
            .fill(if clear_hover {
                fg_u8(ALPHA_SOFT)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM),
            |s: &mut State| s.tasks_query_clear(),
        ));
    }
    if show_hint {
        field = field.child(keycap("⌘")).child(keycap("F"));
    }
    field
}

/// One chip of the Filters popover: `rounded-md border px-2.5 py-1 text-xs font-medium`.
fn filter_chip(
    state: &State,
    key: String,
    label: &str,
    active: bool,
    max_w: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let shown = fit_text(label, FS_SMALL, max_w - 20.0, true);
    let w = text_width_px(&shown, FS_SMALL, true).ceil() + 1.0 + 20.0;
    let hovered = is_hovered(state, &key);
    let el = crate::view::widgets::press::Pressable::new(key, label)
        .rest(if active {
            fg_text()
        } else if hovered {
            fg_u8(ALPHA_FAINT)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(active)
                .size(Size::Fixed(w), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .border(
                    if active {
                        over(divider(), t().popover)
                    } else {
                        composer_border()
                    },
                    1.0,
                )
                .center()
                .child(
                    El::text(
                        shown,
                        FS_SMALL,
                        if active { t().background } else { fg_text() },
                    )
                    .medium()
                    .size(Size::Fixed(w - 20.0), Size::Fixed(16.0)),
                ),
            press,
        );
    (el, w)
}

/// Chips laid out in wrapping rows of `width`.
fn chip_block(chips: Vec<(El, f32)>, width: f32) -> (El, f32) {
    let mut rows: Vec<Vec<El>> = vec![Vec::new()];
    let mut used = 0.0;
    for (chip, w) in chips {
        if used > 0.0 && used + 6.0 + w > width {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 6.0 + w } else { w };
        if let Some(last) = rows.last_mut() {
            last.push(chip);
        }
    }
    let h = rows.len() as f32 * 24.0 + (rows.len() as f32 - 1.0) * 6.0;
    let mut block = col().size(Size::Fixed(width), Size::Fixed(h)).gap(6.0);
    for items in rows {
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(24.0))
            .gap(6.0)
            .align(Align::Center);
        for item in items {
            line = line.child(item);
        }
        block = block.child(line);
    }
    (block, h)
}

/// The Filters popover under the button: state, draft and the people and labels in the loaded rows.
fn filters_popover(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let query = tasks.parsed_query();
    let kind = tasks.tab_kind();
    let width = 320.0_f32.min(main_w - 2.0 * GUTTER);
    let inner = width - 2.0 * 12.0;
    let k = |name: &str| format!("{key_prefix}{name}");
    let heading = |text: String| {
        El::text(text, FS_TINY, muted())
            .medium()
            .size(Size::Fixed(inner), Size::Fixed(14.0))
    };
    let mut body = popover_surface(k("tasks.filters.panel"))
        .role("dialog")
        .label(tr("forge.tasks.filters_aria"))
        .padding(Edges::all(12.0))
        .gap(8.0);
    let mut h = 24.0;

    // State.
    let mut state_chips = Vec::new();
    let mut states = vec![
        (QueryState::Open, "forge.tasks.filter.open", "open"),
        (QueryState::Closed, "forge.tasks.filter.closed", "closed"),
    ];
    if kind == TaskKind::PullRequest {
        states.push((QueryState::Merged, "forge.tasks.filter.merged", "merged"));
    }
    states.push((QueryState::Any, "forge.tasks.filter.any", "any"));
    let current = query.state_or(tasks.state == crate::state::TaskStateFilter::Open);
    for (value, id, slug) in states {
        state_chips.push(filter_chip(
            state,
            k(&format!("tasks.filter.state.{slug}")),
            &tr(id),
            current == value,
            inner,
            move |s: &mut State| s.tasks_filter_state(Some(value)),
        ));
    }
    let (block, bh) = chip_block(state_chips, inner);
    body = body
        .child(heading(tr("forge.tasks.filter.state")))
        .child(block);
    h += 14.0 + 8.0 + bh + 8.0;

    // Draft (pull requests).
    if kind == TaskKind::PullRequest {
        let mut chips = Vec::new();
        for (value, id, slug) in [
            (None, "forge.tasks.filter.any", "any"),
            (Some(true), "forge.tasks.filter.drafts", "drafts"),
            (Some(false), "forge.tasks.filter.ready", "ready"),
        ] {
            chips.push(filter_chip(
                state,
                k(&format!("tasks.filter.draft.{slug}")),
                &tr(id),
                query.draft == value,
                inner,
                move |s: &mut State| s.tasks_filter_draft(value),
            ));
        }
        let (block, bh) = chip_block(chips, inner);
        body = body
            .child(heading(tr("forge.tasks.filter.draft")))
            .child(block);
        h += 14.0 + 8.0 + bh + 8.0;
    }

    // People and labels from the rows already loaded.
    let pool = tasks.pool();
    let distinct = |values: Vec<String>| {
        let mut out: Vec<String> = Vec::new();
        for value in values {
            if !value.is_empty() && !out.iter().any(|seen| seen.eq_ignore_ascii_case(&value)) {
                out.push(value);
            }
        }
        out.truncate(8);
        out
    };
    let mut sections: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "author",
            "forge.tasks.filter.author",
            distinct(pool.iter().map(|t| t.author.clone()).collect()),
        ),
        (
            "assignee",
            "forge.tasks.filter.assignee",
            distinct(pool.iter().flat_map(|t| t.assignees.clone()).collect()),
        ),
    ];
    if kind == TaskKind::PullRequest {
        sections.push((
            "review-requested",
            "forge.tasks.filter.reviewer",
            distinct(pool.iter().flat_map(|t| t.reviewers.clone()).collect()),
        ));
    }
    sections.push((
        "label",
        "forge.tasks.filter.label",
        distinct(pool.iter().flat_map(|t| t.labels.clone()).collect()),
    ));
    for (qualifier, id, values) in sections {
        body = body.child(heading(tr(id)));
        h += 14.0 + 8.0;
        if values.is_empty() {
            body = body.child(line(tr("forge.tasks.filter.none"), FS_SMALL, dim(), 16.0));
            h += 16.0 + 8.0;
            continue;
        }
        let chips = values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                let active = query.has(qualifier, &value);
                let label = value.clone();
                filter_chip(
                    state,
                    k(&format!("tasks.filter.{qualifier}.{index}")),
                    &label,
                    active,
                    inner,
                    move |s: &mut State| s.tasks_filter_toggle(qualifier, &value),
                )
            })
            .collect();
        let (block, bh) = chip_block(chips, inner);
        body = body.child(block);
        h += bh + 8.0;
    }
    let panel_h = h.min(height - HEADER_H - TABS_H - 24.0).max(80.0);
    let x = (main_w - GUTTER - width).max(GUTTER);
    let y = HEADER_H + 1.0 + TABS_H - 6.0;
    let scrim = row()
        .key(k("tasks.filters.scrim"))
        .role("button")
        .label(tr("forge.tasks.filters_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_tasks_filters());
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            body.size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(x, y),
        )
}

/// The row's More menu: open in browser, copy the link.
fn row_menu(
    state: &State,
    index: usize,
    main_w: f32,
    list_top: f32,
    page_start: usize,
    key_prefix: &str,
) -> Option<El> {
    let tasks = state.forge_tasks();
    tasks.visible_tasks().get(index)?;
    let k = |name: &str| format!("{key_prefix}{name}");
    let scroll = tasks.scroll_offset();
    let local = index.saturating_sub(page_start);
    let row_top = list_top + local as f32 * ROW_H - scroll;
    let width = 188.0;
    type MenuItem = (String, String, fn(&mut State, usize));
    let items: [MenuItem; 2] = [
        (
            k("tasks.menu.browser"),
            tr("forge.tasks.open_browser"),
            |s, i| {
                s.open_task_in_browser(i);
                s.forge_tasks_close_menu();
            },
        ),
        (k("tasks.menu.copy"), tr("forge.tasks.copy_link"), |s, i| {
            s.copy_task_link(i);
            s.forge_tasks_close_menu();
        }),
    ];
    let panel_h = 16.0 + 28.0 * items.len() as f32;
    let mut panel = popover_surface(k("tasks.menu"))
        .role("menu")
        .label(tr("forge.tasks.more_actions"))
        .size(Size::Fixed(width), Size::Fixed(panel_h));
    for (key, label, press) in items {
        let hovered = is_hovered(state, &key);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(key, label.clone())
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
                        .radius(RADIUS_MD)
                        .padding(edges(8.0, 0.0, 8.0, 0.0))
                        .align(Align::Center)
                        .child(line(label, FS_SMALL, fg_text(), 16.0)),
                    move |s: &mut State| press(s, index),
                ),
        );
    }
    let x = (main_w - GUTTER - width).max(8.0);
    let y = (row_top + ROW_H - 12.0).max(list_top);
    let scrim = row()
        .key(k("tasks.menu.scrim"))
        .role("button")
        .label(tr("forge.tasks.more_actions"))
        .size(Size::Fixed(main_w), Size::Fixed(4000.0))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.forge_tasks_close_menu());
    Some(
        row()
            .size(Size::Fixed(main_w), Size::Fixed(4000.0))
            .absolute(0.0, 0.0)
            .layer(1)
            .child(scrim)
            .child(panel.absolute(x, y)),
    )
}

fn task_row(
    state: &State,
    index: usize,
    task: &ForgeTask,
    width: f32,
    title_w: f32,
    cols: &[Col],
    key_prefix: &str,
) -> El {
    let key = format!("{key_prefix}tasks.item.{index}");
    let hovered = is_hovered(state, &key);
    let kind_word = match task.kind {
        TaskKind::PullRequest => tr("forge.tasks.kind.pr"),
        TaskKind::Issue => tr("forge.tasks.kind.issue"),
    };
    // ID pill: glyph and `#n`, mono 11 px, a faint border.
    let raw_id = if task.id.is_empty() {
        String::new()
    } else if task.id.chars().all(|c| c.is_ascii_digit()) {
        format!("#{}", task.id)
    } else {
        task.id.clone()
    };
    let id = if !raw_id.is_empty() && task.source.eq_ignore_ascii_case("github") {
        format!("gh {raw_id}")
    } else {
        raw_id
    };
    let id_shown = {
        let mut text = id.clone();
        while mono_width(&text, FS_TINY) > ID_W - 12.0 - 20.0 && text.chars().count() > 3 {
            text.pop();
        }
        text
    };
    let glyph_tone = state_tone(&task.state);
    let (glyph, glyph_color) = match task.kind {
        TaskKind::PullRequest if task.draft => (PULL_REQUEST_DRAFT, muted()),
        TaskKind::PullRequest => (PULL_REQUEST, glyph_tone.fg),
        TaskKind::Issue => (icons::svg(AppIcon::CircleDot), glyph_tone.fg),
    };
    let id_shown_w = (mono_width(&id_shown, FS_TINY) + 1.0).ceil();
    let id_pill = row()
        .size(
            Size::Fixed((id_shown_w + 12.0 + 20.0 + 1.0).ceil().min(ID_W)),
            Size::Fixed(22.0),
        )
        .border(over(divider(), t().background), 1.0)
        .radius(RADIUS_SM)
        .padding(edges(6.0, 0.0, 6.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(El::icon(glyph, ICON_LG, glyph_color))
        .child(
            El::mono(id_shown.clone(), FS_TINY, muted())
                .size(Size::Fixed(id_shown_w), Size::Fixed(15.0)),
        );
    // Title and the meta line: author, draft marker, up to three labels.
    let title = fit_text(&task.title, FS_BODY, title_w, true);
    let mut meta = row().gap(10.0).align(Align::Center);
    let author = if task.author.is_empty() {
        tr("forge.tasks.unknown_author")
    } else {
        task.author.clone()
    };
    let mut meta_used = 0.0;
    let author_shown = fit_text(&author, FS_SMALL, (title_w * 0.4).max(60.0), false);
    let author_w = text_width_px(&author_shown, FS_SMALL, false).ceil() + 1.0;
    meta = meta.child(
        El::text(author_shown, FS_SMALL, muted()).size(Size::Fixed(author_w), Size::Fixed(18.0)),
    );
    meta_used += author_w;
    if !task.repo.is_empty() {
        let shown = fit_text(&task.repo, FS_TINY - 1.0, 110.0, false);
        let w = text_width_px(&shown, FS_TINY - 1.0, false).ceil() + 1.0 + 12.0;
        if meta_used + 10.0 + w <= title_w {
            meta_used += 10.0 + w;
            meta = meta.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(16.0))
                    .fill(mix(t().accent, t().background, 18.0))
                    .border(mix(t().accent, t().background, 30.0), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(shown, FS_TINY - 1.0, fg_body())
                            .size(Size::Fixed(w - 12.0), Size::Fixed(13.0)),
                    ),
            );
        }
    }
    if task.draft {
        let word = tr("forge.tasks.draft");
        let w = text_width_px(&word, FS_SMALL, false).ceil() + 1.0;
        if meta_used + 10.0 + w <= title_w {
            meta = meta
                .child(El::text(word, FS_SMALL, muted()).size(Size::Fixed(w), Size::Fixed(18.0)));
            meta_used += 10.0 + w;
        }
    }
    for label in task.labels.iter().take(3) {
        let shown = fit_text(label, FS_TINY - 1.0, 120.0, false);
        let w = text_width_px(&shown, FS_TINY - 1.0, false).ceil() + 1.0 + 12.0;
        if meta_used + 10.0 + w > title_w {
            break;
        }
        meta_used += 10.0 + w;
        meta = meta.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(16.0))
                .fill(mix(muted(), t().background, 12.0))
                .border(over(divider(), t().background), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(shown, FS_TINY - 1.0, muted())
                        .size(Size::Fixed(w - 12.0), Size::Fixed(13.0)),
                ),
        );
    }
    let mut row_el = crate::view::widgets::press::Pressable::new(
        key.clone(),
        tr_args(
            "forge.tasks.row_aria",
            &[
                ("kind", Arg::Str(&kind_word)),
                ("title", Arg::Str(&task.title)),
            ],
        ),
    )
    .rest(if hovered {
        ghost_hover_fill()
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .role("listitem")
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .padding(Edges::xy(GUTTER, 0.0))
            .gap(GAP)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(ID_W), Size::Fixed(22.0))
                    .align(Align::Center)
                    .child(id_pill),
            )
            .child(
                col()
                    .size(Size::Fixed(title_w), Size::Fixed(40.0))
                    .gap(2.0)
                    .justify(Justify::Center)
                    .child(
                        El::text(title.clone(), FS_BODY, fg_text())
                            .medium()
                            .size(Size::Fixed(title_w), Size::Fixed(20.0)),
                    )
                    .child(meta.size(Size::Fixed(title_w), Size::Fixed(18.0))),
            ),
        move |s: &mut State| s.open_forge_task(index),
    );
    for col_kind in cols {
        let w = col_kind.width();
        let cell = match col_kind {
            Col::Reviewers => avatar_stack(&task.reviewers, &tr("forge.tasks.no_reviewers"), w),
            Col::Assignees => {
                let people = if task.assignees.is_empty() && !task.assignee.is_empty() {
                    task.assignee.split(", ").map(str::to_owned).collect()
                } else {
                    task.assignees.clone()
                };
                avatar_stack(&people, &tr("forge.tasks.unassigned"), w)
            }
            Col::Checks if task.kind == TaskKind::PullRequest => checks_cell(task, w),
            Col::Merge if task.kind == TaskKind::PullRequest => merge_cell(task, w),
            Col::Status => pill(&state_label(&task.state), None, state_tone(&task.state), w),
            Col::Updated => {
                let label = state.task_updated_label(task);
                El::text(fit_text(&label, FS_TINY, w, false), FS_TINY, muted())
                    .size(Size::Fixed(w), Size::Fixed(16.0))
            }
            _ => row().size(Size::Fixed(w), Size::Fixed(1.0)),
        };
        row_el = row_el.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(24.0))
                .align(Align::Center)
                .child(cell),
        );
    }
    row_el
        .child(start_buttons(state, index, task, key_prefix))
        .child(hairline(over(divider(), t().background), 1.0).absolute(0.0, ROW_H - 1.0))
}

/// `Start ->` and the chevron that opens the row's More menu, right-aligned in the last column.
fn start_buttons(state: &State, index: usize, task: &ForgeTask, key_prefix: &str) -> El {
    let start_key = format!("{key_prefix}tasks.start.{index}");
    let more_key = format!("{key_prefix}tasks.more.{index}");
    let label = tr("forge.tasks.start");
    let kind_word = match task.kind {
        TaskKind::PullRequest => tr("forge.tasks.kind.pr"),
        TaskKind::Issue => tr("forge.tasks.kind.issue"),
    };
    let label_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let start_hover = is_hovered(state, &start_key);
    let more_hover = is_hovered(state, &more_key);
    let border = over(t().input, t().background);
    let start_w = (label_w + 12.0 + 12.0 + 4.0).max(72.0);
    let group = row()
        .size(Size::Fixed(start_w + 24.0), Size::Fixed(24.0))
        .gap(0.0)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(
                start_key,
                tr_args(
                    "forge.tasks.start_aria",
                    &[
                        ("kind", Arg::Str(&kind_word)),
                        ("title", Arg::Str(&task.title)),
                    ],
                ),
            )
            .rest(if start_hover {
                fg_u8(ALPHA_FAINT)
            } else {
                fg_u8(ALPHA_ROW_HOVER)
            })
            .build(
                row()
                    .size(Size::Fixed(start_w), Size::Fixed(24.0))
                    .border(border, 1.0)
                    .radius_left(RADIUS_MD)
                    .padding(edges(10.0, 0.0, 10.0, 0.0))
                    .gap(4.0)
                    .center()
                    .child(
                        El::text(label, FS_SMALL, fg_text())
                            .semibold()
                            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                    )
                    .child(El::icon(ARROW_RIGHT, ICON_SM, fg_text())),
                move |s: &mut State| s.start_workspace_from_task(index),
            ),
        )
        .child(
            crate::view::widgets::press::Pressable::new(more_key, tr("forge.tasks.more_actions"))
                .rest(if more_hover {
                    fg_u8(ALPHA_FAINT)
                } else {
                    fg_u8(ALPHA_ROW_HOVER)
                })
                .build(
                    row()
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .border(border, 1.0)
                        .radius_right(RADIUS_MD)
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronDown),
                            ICON_SM,
                            fg_text(),
                        )),
                    move |s: &mut State| s.forge_tasks_toggle_menu(index),
                ),
        );
    row()
        .size(Size::Fixed(ACTIONS_W), Size::Fixed(24.0))
        .align(Align::Center)
        .child(spacer())
        .child(group)
}
