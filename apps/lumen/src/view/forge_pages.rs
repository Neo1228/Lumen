//! Forge pages: the Tasks list (GitHub/GitLab/Linear/Jira issues and pull requests) and the
//! pull/merge request page (description, comments, checks, merge with confirmation).

use crate::state::{ForgeTask, TaskKind};
use crate::theme_tokens::fg_u8;
use crate::view::page::{page_column, scrollable_page};
use crate::view::prelude::*;
use crate::view::text::{fit_text, fit_text_owned, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, accent, dim, divider, fg_text, muted, red,
};
use crate::view::widgets::{
    blank, fixed_label_semibold, hairline, is_hovered, small_button, spacer,
};

const TASK_ROW_H: f32 = 52.0;
const TASK_GAP: f32 = 4.0;
const LINE_H: f32 = 18.0;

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
        vec!["(no description)".to_owned()]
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
    let h = lines.len().max(1) as f32 * LINE_H + 8.0;
    let mut box_col = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .padding(Edges::xy(8.0, 4.0));
    for text in lines {
        box_col = box_col.child(line(
            fit_text(text, FS_SMALL, (width - 16.0).max(40.0), false),
            FS_SMALL,
            red(),
            LINE_H,
        ));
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
        .label("Tasks")
        .size(Size::Fixed(content_w), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(8.0)
        .padding(Edges::xy(4.0, 0.0))
        .child(fixed_label_semibold("Tasks", 24.0, fg_text(), 30.0))
        .child(spacer());
    if loading {
        header = header.child(line("Loading…", FS_SMALL, muted(), 17.0));
    }
    header = header.child(
        small_button(
            state,
            "Refresh",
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
            small_button(
                state,
                &format!("Source: {}", tasks.source.label()),
                &format!("{key_prefix}tasks.source"),
                108.0,
            )
            .on_press(|s: &mut State| s.cycle_tasks_source()),
        )
        .child(
            small_button(
                state,
                &format!("Type: {}", tasks.kind.label()),
                &format!("{key_prefix}tasks.kind"),
                96.0,
            )
            .on_press(|s: &mut State| s.cycle_tasks_kind()),
        )
        .child(
            small_button(
                state,
                &format!("State: {}", tasks.state.label()),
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
                        "Loading tasks…"
                    } else {
                        "No tasks match these filters"
                    },
                    FS_BODY,
                    muted(),
                    20.0,
                ))
                .child(line(
                    "Use /forge or /linear /jira, then Refresh to reload.",
                    FS_SMALL,
                    dim(),
                    18.0,
                )),
        );
    } else {
        let mut list = col()
            .key(format!("{key_prefix}tasks.list"))
            .role("list")
            .label("Tasks")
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

fn task_row(state: &State, index: usize, task: &ForgeTask, width: f32, key_prefix: &str) -> El {
    let key = format!("{key_prefix}tasks.item.{index}");
    let hovered = is_hovered(state, &key);
    let kind = match task.kind {
        TaskKind::PullRequest => "PR",
        TaskKind::Issue => "Issue",
    };
    let title = fit_text(&task.title, FS_BODY, (width - 96.0).max(60.0), true);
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
    let meta = fit_text_owned(meta_raw, FS_TINY, (width - 96.0).max(60.0), false);
    row()
        .button(key, format!("{kind}: {title}"))
        .role("listitem")
        .size(Size::Fixed(width), Size::Fixed(TASK_ROW_H))
        .padding(Edges::xy(8.0, 6.0))
        .gap(8.0)
        .align(Align::Center)
        .radius(RADIUS_MD)
        .fill(if hovered {
            fg_u8(14)
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State| s.activate_forge_task(index))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .gap(2.0)
                .justify(Justify::Center)
                .child(
                    El::text(title, FS_BODY, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                )
                .child(line(meta, FS_TINY, muted(), 15.0)),
        )
        .child(line(kind, FS_TINY, accent(), 15.0))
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
        .child(fixed_label_semibold(&title, 22.0, fg_text(), 28.0))
        .child(spacer());
    if pr.is_busy() {
        header = header.child(line("Working…", FS_SMALL, muted(), 17.0));
    }
    header = header.child(
        small_button(state, "Refresh", &format!("{key_prefix}pr.refresh"), 68.0)
            .on_press(|s: &mut State| s.reload_forge_pr()),
    );
    page = page.child(header).child(hairline(divider(), 1.0));

    if pr.loading {
        page = page.child(line("Loading pull request…", FS_BODY, muted(), 28.0));
    }
    if let Some(error) = &pr.error {
        let (box_el, _) = error_box(std::slice::from_ref(error), content_w);
        page = page.child(box_el);
    }
    if let Some(detail) = &pr.detail {
        page = pr_detail_sections(state, page, detail, content_w, key_prefix);
    } else if pr.error.is_none() && !pr.loading && pr.selector.is_empty() {
        page = page.child(line(
            "Open a pull request with /forge pr-view <number>",
            FS_BODY,
            muted(),
            28.0,
        ));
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
    let meta = format!(
        "{} → {} · {} · {} · mergeable:{} · checks:{}",
        status.head_ref,
        status.base_ref,
        status.state,
        if detail.author.is_empty() {
            "unknown author"
        } else {
            &detail.author
        },
        status.mergeable,
        status.checks
    );
    page = page.child(line(
        fit_text(&meta, FS_SMALL, width, false),
        FS_SMALL,
        muted(),
        22.0,
    ));
    if !status.url.is_empty() {
        page = page.child(line(
            fit_text(&status.url, FS_TINY, width, false),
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
        format!("Confirm merge #{}", status.number)
    } else {
        "Merge".to_owned()
    };
    actions = actions
        .child(
            small_button(
                state,
                &merge_label,
                &format!("{key_prefix}pr.merge"),
                if confirm { 150.0 } else { 72.0 },
            )
            .on_press(|s: &mut State| s.confirm_forge_merge()),
        )
        .child(
            small_button(
                state,
                &format!("Method: {}", pr.merge_method.flag()),
                &format!("{key_prefix}pr.method"),
                112.0,
            )
            .on_press(|s: &mut State| s.cycle_forge_merge_method()),
        )
        .child(
            small_button(
                state,
                "Checks panel",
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
            small_button(state, "Cancel", &format!("{key_prefix}pr.cancel"), 64.0)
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
        "Description",
        width,
    ));
    let (body_el, _) = paragraph(&detail.body, width, fg_text());
    page = page.child(body_el);
    page = page.child(blank(8.0));

    page = page.child(heading_row(
        &format!("{key_prefix}pr.checks_heading"),
        &format!("Checks ({})", pr.checks.len()),
        width,
    ));
    if let Some(error) = &pr.checks_error {
        let (box_el, _) = error_box(std::slice::from_ref(error), width);
        page = page.child(box_el);
    } else if pr.checks.is_empty() {
        page = page.child(line("No checks reported.", FS_SMALL, muted(), 22.0));
    } else {
        let rows = pr.checks.len() as f32 * 36.0;
        let mut list = col()
            .key(format!("{key_prefix}pr.checks"))
            .role("list")
            .label("Checks")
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
        &format!("Comments ({})", detail.comments.len()),
        width,
    ));
    if detail.comments.is_empty() {
        page = page.child(line(
            "No comments yet. Use /forge comment <text> to post one.",
            FS_SMALL,
            muted(),
            22.0,
        ));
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
    let detail = format!("{} · {} · {}", check.name, check.status, check.conclusion);
    row()
        .key(format!("{key_prefix}pr.check.{index}"))
        .role("listitem")
        .label(detail.clone())
        .size(Size::Fixed(width), Size::Fixed(36.0))
        .padding(Edges::xy(6.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            El::text(
                fit_text(&check.name, FS_SMALL, (width - 180.0).max(60.0), true),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .fit_content()
            .height(Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(line(
            format!("{} · {}", check.status, check.conclusion),
            FS_TINY,
            muted(),
            15.0,
        ))
}

fn comment_block(
    comment: &lumen_integrations::forge::CommentItem,
    index: usize,
    width: f32,
    key_prefix: &str,
) -> El {
    let author = if comment.author.is_empty() {
        "unknown".to_owned()
    } else {
        comment.author.clone()
    };
    let meta = if comment.created_at.is_empty() {
        author
    } else {
        format!("{author} · {}", comment.created_at)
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
