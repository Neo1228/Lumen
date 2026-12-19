//! Forge pages: the Tasks list (GitHub/GitLab/Linear/Jira issues and pull requests) and the
//! pull/merge request page (description, comments, checks, merge with confirmation).

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{ForgeTask, TaskKind};
use crate::theme_tokens::fg_u8;
use crate::view::forge_checks::check_tone;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::fit_middle;
use crate::view::inspector::fit_path::text_width;
use crate::view::page::{page_column, scrollable_page};
use crate::view::pages::pill_button;
use crate::view::prelude::*;
use crate::view::text::{fit_text, fit_text_owned, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, accent, dim, divider, fg_text, muted, red,
};
use crate::view::widgets::{blank, fixed_label_semibold, hairline, is_hovered, spacer};

const TASK_ROW_H: f32 = 56.0;
const TASK_GAP: f32 = 8.0;
const LINE_H: f32 = 18.0;

/// Bordered action button that grows with its (possibly longer) translated label.
fn button(state: &State, label: &str, key: &str, width: f32) -> El {
    pill_button(state, label, key, width, false)
}

fn line(text: impl Into<String>, size: f32, color: Color, height: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(height))
}

fn heading_row(key: &str, title: &str, width: f32) -> El {
    row()
        .key(key.to_owned())
        .heading(2)
        .label(title.to_owned())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label_semibold(title, FS_LABEL, fg_text(), 18.0))
}

/// Wrapped paragraph block: returned element and its fixed height.
fn paragraph(text: &str, width: f32, color: Color) -> (El, f32) {
    let body = text.trim();
    let lines = if body.is_empty() {
        vec![tr("forge.tasks.no_description")]
    } else {
        wrap_to_width(body, FS_BODY, width.max(80.0), false)
    };
    let h = lines.len().max(1) as f32 * LINE_H + 4.0;
    let mut col = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .gap(0.0)
        .padding(Edges::xy(0.0, 2.0));
    for text in lines {
        col = col.child(line(text, FS_BODY, color, LINE_H));
    }
    (col, h)
}

fn error_box(lines: &[String], width: f32) -> (El, f32) {
    let inner = (width - 24.0).max(40.0);
    let mut wrapped: Vec<String> = Vec::new();
    for text in lines {
        wrapped.extend(wrap_to_width(text, FS_SMALL, inner, false));
    }
    let h = wrapped.len().max(1) as f32 * LINE_H + 16.0;
    let mut box_col = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .fill(crate::theme_tokens::mix_alpha(t().destructive, 10.0, 255))
        .border(
            crate::theme_tokens::mix_alpha(t().destructive, 40.0, 255),
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 8.0));
    for text in wrapped {
        box_col = box_col.child(line(text, FS_SMALL, red(), LINE_H));
    }
    (box_col, h)
}

// ---- Tasks page ----

pub(super) fn tasks_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let (mut page, content_w) = page_column(state, main_w, height);
    let tasks = state.forge_tasks();
    let loading = tasks.is_loading();

    let mut header = row()
        .key(format!("{key_prefix}tasks.title"))
        .heading(1)
        .label(tr("forge.tasks.title"))
        .size(Size::Fixed(content_w), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(8.0)
        .padding(Edges::xy(4.0, 0.0))
        .child(fixed_label_semibold(
            &tr("forge.tasks.title"),
            24.0,
            fg_text(),
            32.0,
        ))
        .child(spacer());
    if loading {
        header = header.child(line(tr("forge.loading"), FS_SMALL, muted(), 17.0));
    }
    header = header.child(
        button(
            state,
            &tr("forge.tasks.refresh"),
            &format!("{key_prefix}tasks.refresh"),
            68.0,
        )
        .on_press(|s: &mut State| s.refresh_forge_tasks()),
    );
    page = page.child(header).child(hairline(divider(), 1.0));

    let filter_row = row()
        .key(format!("{key_prefix}tasks.filters"))
        .size(Size::Fixed(content_w), Size::Fixed(36.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(4.0, 0.0))
        .child(
            button(
                state,
                &tr_args(
                    "forge.tasks.filter_source",
                    &[("value", Arg::Str(tasks.source.label()))],
                ),
                &format!("{key_prefix}tasks.source"),
                108.0,
            )
            .on_press(|s: &mut State| s.cycle_tasks_source()),
        )
        .child(
            button(
                state,
                &tr_args(
                    "forge.tasks.filter_type",
                    &[("value", Arg::Str(tasks.kind.label()))],
                ),
                &format!("{key_prefix}tasks.kind"),
                96.0,
            )
            .on_press(|s: &mut State| s.cycle_tasks_kind()),
        )
        .child(
            button(
                state,
                &tr_args(
                    "forge.tasks.filter_state",
                    &[("value", Arg::Str(tasks.state.label()))],
                ),
                &format!("{key_prefix}tasks.state"),
                104.0,
            )
            .on_press(|s: &mut State| s.cycle_tasks_state()),
        );
    page = page.child(filter_row);

    let errors = tasks.errors();
    if !errors.is_empty() {
        let (box_el, _) = error_box(&errors, content_w);
        page = page.child(box_el).child(blank(6.0));
    }

    let visible = tasks.visible_tasks();
    if visible.is_empty() {
        page = page.child(
            col()
                .size(Size::Fixed(content_w), Size::Fixed(160.0))
                .center()
                .gap(6.0)
                .child(line(
                    if loading {
                        tr("forge.tasks.loading")
                    } else {
                        tr("forge.tasks.none")
                    },
                    FS_BODY,
                    muted(),
                    20.0,
                ))
                .child(line(tr("forge.tasks.use_hint"), FS_SMALL, dim(), 18.0)),
        );
    } else {
        let mut list = col()
            .key(format!("{key_prefix}tasks.list"))
            .role("list")
            .label(tr("forge.tasks.title"))
            .gap(0.0);
        let mut list_h = 0.0_f32;
        for (index, task) in visible.iter().enumerate() {
            list = list
                .child(task_row(state, index, task, content_w, key_prefix))
                .child(blank(TASK_GAP));
            list_h += TASK_ROW_H + TASK_GAP;
        }
        page = page.child(list.size(Size::Fixed(content_w), Size::Fixed(list_h)));
    }

    let viewport = scrollable_page(
        state,
        Some(crate::state::ScrollRegion::Tasks),
        page,
        state.forge_tasks().scroll_offset(),
        content_w,
        height,
        main_w,
    );
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(viewport)
}

/// The colour a task or pull request state word carries: open, merged and closed.
fn state_color(state: &str) -> Color {
    let state = state.to_ascii_lowercase();
    if state.contains("merge") {
        crate::view::theme::blue()
    } else if state.contains("clos") || state.contains("cancel") || state.contains("done") {
        red()
    } else {
        crate::view::theme::green()
    }
}

/// The full title and meta line of a task row, for the hover tooltip of a cut row.
pub(super) fn row_tooltip(state: &State, key: &str) -> Option<String> {
    let index = |marker: &str| -> Option<usize> {
        key.split_once(marker)
            .and_then(|(_, tail)| tail.parse::<usize>().ok())
    };
    if let Some(i) = index("tasks.item.") {
        let task = state.forge_tasks().visible_tasks().into_iter().nth(i)?;
        return Some(format!("{} {}", task.id, task.title).trim().to_owned());
    }
    let i = index("pr.check.").or_else(|| index("checks.item."))?;
    let name = if key.contains("pr.check.") {
        state.forge_pr().checks.get(i)?.name.clone()
    } else {
        state.forge_checks().items.get(i)?.name.clone()
    };
    Some(name)
}

fn task_row(state: &State, index: usize, task: &ForgeTask, width: f32, key_prefix: &str) -> El {
    let key = format!("{key_prefix}tasks.item.{index}");
    let hovered = is_hovered(state, &key);
    let kind = match task.kind {
        TaskKind::PullRequest => tr("forge.tasks.kind.pr"),
        TaskKind::Issue => tr("forge.tasks.kind.issue"),
    };
    let kind_w = text_width(&kind, FS_TINY, false).ceil() + 16.0;
    let text_w = (width - 24.0 - 16.0 - 8.0 - kind_w - 8.0).max(60.0);
    let title = fit_text(&task.title, FS_BODY, text_w, true);
    let mut meta_raw = task.source.clone();
    if !task.id.is_empty() {
        meta_raw.push_str(" · ");
        meta_raw.push_str(&task.id);
    }
    if !task.state.is_empty() {
        meta_raw.push_str(" · ");
        meta_raw.push_str(&task.state);
    }
    if !task.assignee.is_empty() {
        meta_raw.push_str(" · @");
        meta_raw.push_str(&task.assignee);
    }
    if !task.labels.is_empty() {
        meta_raw.push_str(" · ");
        for (label_index, label) in task.labels.iter().enumerate() {
            if label_index > 0 {
                meta_raw.push_str(", ");
            }
            meta_raw.push_str(label);
        }
    }
    let meta = fit_text_owned(meta_raw, FS_TINY, text_w, false);
    let icon = match task.kind {
        TaskKind::PullRequest => AppIcon::GitBranch,
        TaskKind::Issue => AppIcon::CircleDot,
    };
    row()
        .button(
            key,
            tr_args(
                "forge.tasks.row_aria",
                &[("kind", Arg::Str(&kind)), ("title", Arg::Str(&task.title))],
            ),
        )
        .role("listitem")
        .size(Size::Fixed(width), Size::Fixed(TASK_ROW_H))
        .padding(Edges::xy(12.0, 8.0))
        .gap(8.0)
        .align(Align::Center)
        .radius(RADIUS_MD)
        .border(t().panel_border, 1.0)
        .fill(if hovered {
            fg_u8(14)
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State| s.activate_forge_task(index))
        .child(El::icon(icons::svg(icon), 16.0, state_color(&task.state)))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .gap(2.0)
                .justify(Justify::Center)
                .child(
                    El::text(title, FS_BODY, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                )
                .child(line(meta, FS_TINY, muted(), 16.0)),
        )
        .child(
            row()
                .size(Size::Fixed(kind_w), Size::Fixed(20.0))
                .border(divider(), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(line(kind, FS_TINY, muted(), 16.0)),
        )
}

// ---- Pull/merge request page ----

pub(super) fn pr_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let (mut page, content_w) = page_column(state, main_w, height);
    let pr = state.forge_pr();
    let title = pr.title();
    let mut header = row()
        .key(format!("{key_prefix}pr.title"))
        .heading(1)
        .label(title.clone())
        .size(Size::Fixed(content_w), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(8.0)
        .padding(Edges::xy(4.0, 0.0))
        .child(fixed_label_semibold(&title, 22.0, fg_text(), 30.0))
        .child(spacer());
    if pr.is_busy() {
        header = header.child(line(tr("forge.pr.working"), FS_SMALL, muted(), 17.0));
    }
    header = header.child(
        button(
            state,
            &tr("forge.tasks.refresh"),
            &format!("{key_prefix}pr.refresh"),
            68.0,
        )
        .on_press(|s: &mut State| s.reload_forge_pr()),
    );
    page = page.child(header).child(hairline(divider(), 1.0));

    if pr.loading {
        page = page.child(line(tr("forge.pr.loading"), FS_BODY, muted(), 28.0));
    }
    if let Some(error) = &pr.error {
        let (box_el, _) = error_box(std::slice::from_ref(error), content_w);
        page = page.child(box_el);
    }
    if let Some(detail) = &pr.detail {
        page = pr_detail_sections(state, page, detail, content_w, key_prefix);
    } else if pr.error.is_none() && !pr.loading && pr.selector.is_empty() {
        page = page.child(line(tr("forge.pr.open_hint"), FS_BODY, muted(), 28.0));
    }

    let viewport = scrollable_page(
        state,
        Some(crate::state::ScrollRegion::PullRequest),
        page,
        state.forge_pr().scroll_offset(),
        content_w,
        height,
        main_w,
    );
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(viewport)
}

fn pr_detail_sections(
    state: &State,
    mut page: El,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let status = &detail.pr;
    let unknown_author = tr("forge.pr.unknown_author");
    let author = if detail.author.is_empty() {
        unknown_author.as_str()
    } else {
        &detail.author
    };
    let meta = tr_args(
        "forge.pr.meta",
        &[
            ("head", Arg::Str(&status.head_ref)),
            ("base", Arg::Str(&status.base_ref)),
            ("state", Arg::Str(&status.state)),
            ("author", Arg::Str(author)),
            ("mergeable", Arg::Str(&status.mergeable.to_string())),
            ("checks", Arg::Str(&status.checks.to_string())),
        ],
    );
    page = page.child(blank(8.0));
    if !status.title.is_empty() {
        for text in wrap_to_width(&status.title, FS_BODY, width, true) {
            page = page.child(
                El::text(text, FS_BODY, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(LINE_H + 2.0)),
            );
        }
    }
    let state_text = status.state.clone();
    let state_w = text_width(&state_text, FS_TINY, true).ceil() + 16.0;
    page = page.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(24.0))
            .align(Align::Center)
            .gap(8.0)
            .child(
                row()
                    .size(Size::Fixed(state_w), Size::Fixed(20.0))
                    .border(state_color(&state_text), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(state_text.clone(), FS_TINY, state_color(&state_text))
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    ),
            ),
    );
    for text in wrap_to_width(&meta, FS_SMALL, width, false) {
        page = page.child(line(text, FS_SMALL, muted(), LINE_H));
    }
    if !status.url.is_empty() {
        page = page.child(line(
            fit_middle(&status.url, FS_TINY, width, false),
            FS_TINY,
            dim(),
            18.0,
        ));
    }

    // Merge actions with explicit confirmation.
    let confirm = pr.confirm_merge;
    let mut actions = row()
        .key(format!("{key_prefix}pr.actions"))
        .size(Size::Fixed(width), Size::Fixed(36.0))
        .align(Align::Center)
        .gap(6.0);
    let merge_label = if confirm {
        tr_args(
            "forge.pr.confirm_merge",
            &[("n", Arg::Usize(status.number as usize))],
        )
    } else {
        tr("forge.pr.merge")
    };
    actions = actions
        .child(
            button(
                state,
                &merge_label,
                &format!("{key_prefix}pr.merge"),
                if confirm { 150.0 } else { 72.0 },
            )
            .on_press(|s: &mut State| s.confirm_forge_merge()),
        )
        .child(
            button(
                state,
                &tr_args(
                    "forge.pr.method",
                    &[("flag", Arg::Str(pr.merge_method.flag()))],
                ),
                &format!("{key_prefix}pr.method"),
                112.0,
            )
            .on_press(|s: &mut State| s.cycle_forge_merge_method()),
        )
        .child(
            button(
                state,
                &tr("forge.pr.checks_panel"),
                &format!("{key_prefix}pr.checks_panel"),
                104.0,
            )
            .on_press(|s: &mut State| {
                let selector = s.forge_pr().selector.clone();
                s.open_forge_checks(&selector);
            }),
        );
    if confirm {
        actions = actions.child(
            button(
                state,
                &tr("common.cancel"),
                &format!("{key_prefix}pr.cancel"),
                64.0,
            )
            .on_press(|s: &mut State| s.cancel_forge_merge()),
        );
    }
    page = page.child(actions);
    if let Some(action) = &pr.action {
        page = page.child(line(action.as_str(), FS_SMALL, accent(), 20.0));
    }
    if let Some(error) = &pr.action_error {
        let (box_el, _) = error_box(std::slice::from_ref(error), width);
        page = page.child(box_el);
    }

    page = page.child(blank(8.0));
    page = page.child(heading_row(
        &format!("{key_prefix}pr.desc_heading"),
        &tr("forge.pr.description"),
        width,
    ));
    let (body_el, _) = paragraph(&detail.body, width, fg_text());
    page = page.child(body_el);
    page = page.child(blank(8.0));

    page = page.child(heading_row(
        &format!("{key_prefix}pr.checks_heading"),
        &tr_args(
            "forge.pr.checks_heading",
            &[("n", Arg::Usize(pr.checks.len()))],
        ),
        width,
    ));
    if let Some(error) = &pr.checks_error {
        let (box_el, _) = error_box(std::slice::from_ref(error), width);
        page = page.child(box_el);
    } else if pr.checks.is_empty() {
        page = page.child(line(tr("forge.checks.none"), FS_SMALL, muted(), 22.0));
    } else {
        let rows = pr.checks.len() as f32 * 36.0;
        let mut list = col()
            .key(format!("{key_prefix}pr.checks"))
            .role("list")
            .label(tr("forge.checks.checks"))
            .size(Size::Fixed(width), Size::Fixed(rows))
            .gap(0.0);
        for (index, check) in pr.checks.iter().enumerate() {
            list = list.child(check_row(index, check, width, key_prefix));
        }
        page = page.child(list);
    }
    page = page.child(blank(8.0));

    page = page.child(heading_row(
        &format!("{key_prefix}pr.comments_heading"),
        &tr_args(
            "forge.pr.comments_heading",
            &[("n", Arg::Usize(detail.comments.len()))],
        ),
        width,
    ));
    if detail.comments.is_empty() {
        page = page.child(line(tr("forge.pr.no_comments"), FS_SMALL, muted(), 22.0));
    } else {
        for (index, comment) in detail.comments.iter().enumerate() {
            page = page.child(comment_block(comment, index, width, key_prefix));
        }
    }
    page
}

fn check_row(
    index: usize,
    check: &lumen_integrations::forge::CheckItem,
    width: f32,
    key_prefix: &str,
) -> El {
    let tone = check_tone(check);
    let label = tone.label();
    let label_w = text_width(&label, FS_TINY, false).ceil();
    let name_w = (width - 12.0 - 14.0 - 8.0 - 8.0 - label_w).max(60.0);
    row()
        .key(format!("{key_prefix}pr.check.{index}"))
        .role("listitem")
        .label(format!("{} · {}", check.name, label))
        .size(Size::Fixed(width), Size::Fixed(36.0))
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(tone.icon()), 14.0, tone.color()))
        .child(
            El::text(
                fit_middle(&check.name, FS_SMALL, name_w, true),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .fit_content()
            .height(Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(line(label, FS_TINY, tone.color(), 16.0))
}

/// `2026-12-18T09:12:00Z` as `2026-12-18 09:12`; any other text stays as it came.
fn short_stamp(raw: &str) -> String {
    match raw.get(..16) {
        Some(head) if raw.as_bytes().get(10) == Some(&b'T') => head.replace('T', " "),
        _ => raw.to_owned(),
    }
}

fn comment_block(
    comment: &lumen_integrations::forge::CommentItem,
    index: usize,
    width: f32,
    key_prefix: &str,
) -> El {
    let author = if comment.author.is_empty() {
        tr("forge.comment_unknown")
    } else {
        comment.author.clone()
    };
    let meta = if comment.created_at.is_empty() {
        author
    } else {
        tr_args(
            "forge.comment_meta",
            &[
                ("author", Arg::Str(&author)),
                ("created_at", Arg::Str(&short_stamp(&comment.created_at))),
            ],
        )
    };
    let lines = wrap_to_width(&comment.body, FS_BODY, width.max(80.0), false);
    let body_h = lines.len().max(1) as f32 * LINE_H;
    let total_h = 20.0 + body_h + 10.0;
    let mut col = col()
        .key(format!("{key_prefix}pr.comment.{index}"))
        .role("listitem")
        .label(meta.clone())
        .size(Size::Fixed(width), Size::Fixed(total_h))
        .padding(Edges::xy(6.0, 4.0))
        .gap(0.0);
    col = col.child(line(
        fit_text(&meta, FS_SMALL, width - 12.0, true),
        FS_SMALL,
        muted(),
        20.0,
    ));
    for text in lines {
        col = col.child(line(text, FS_BODY, fg_text(), LINE_H));
    }
    col
}
