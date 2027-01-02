//! The pull request side column: reviewers, assignees, labels and other sections.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, ICON_LG, ICON_MD,
    ICON_SM, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, RADIUS_MD, SPACE_2XL, SPACE_LG, SPACE_MD,
    SPACE_SM, SPACE_XS, TEXT_PAIR_H, accent, canvas, divider, green, muted, over, red, yellow,
};
use crate::view::widgets::surfaces::Banner;

pub(super) fn pr_detail_sections(
    state: &State,
    mut page: El,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
    view_h: f32,
) -> El {
    let pr = state.forge_pr();
    if let Some(action) = &pr.action {
        page = page.child(line(action.as_str(), FS_SMALL, accent(), 20.0));
    }
    if let Some(error) = &pr.action_error {
        let (box_el, _) = error_box(std::slice::from_ref(error), width);
        page = page.child(box_el).child(blank(8.0));
    }
    if pr.tab == PrTab::Files {
        let used: f32 = page
            .children
            .iter()
            .filter_map(|child| match child.style.height {
                Size::Fixed(h) => Some(h),
                _ => None,
            })
            .sum();
        // Page padding (16) plus what is already above the tab, and the 44px merge row etc.
        // are outside the scrolling page: the offset is relative to the page content.
        return super::super::forge_pr_files::files_tab(
            state,
            page,
            width,
            key_prefix,
            16.0 + used,
            view_h,
        );
    }
    if pr.tab == PrTab::Checks {
        page = page.child(heading_row(
            &format!("{key_prefix}pr.checks_heading"),
            &tr_args(
                "forge.pr.checks_heading",
                &[("n", Arg::Usize(pr.checks.len()))],
            ),
            width,
        ));
        if let Some(error) = &pr.checks_error {
            let (banner, _) = Banner::unkeyed(error, width)
                .action(
                    "forge.pr.checks_retry",
                    &tr("forge.projects.retry"),
                    State::refresh_forge_checks,
                )
                .wrapped(state);
            page = page.child(banner);
        } else if pr.checks.is_empty() {
            page = page.child(line(tr("forge.checks.none"), FS_SMALL, muted(), 20.0));
        } else {
            let rows = pr.checks.len() as f32 * 36.0;
            let mut list = col()
                .key(format!("{key_prefix}pr.checks"))
                .role("list")
                .label(tr("forge.checks.checks"))
                .size(Size::Fixed(width), Size::Fixed(rows))
                .gap(0.0);
            for (index, check) in pr.checks.iter().enumerate() {
                list = list.child(check_row(state, index, check, width, key_prefix));
            }
            page = page.child(list);
        }
        return page;
    }
    let narrow = width < 760.0;
    let col_gap = 20.0;
    let right_w = if narrow {
        width
    } else {
        300.0_f32.min((width * 0.42).max(180.0))
    };
    let left_w = if narrow {
        width
    } else {
        (width - right_w - col_gap).max(200.0)
    };
    let (left, left_h) = conversation_left(state, detail, left_w, key_prefix);
    let (right, right_h) = conversation_right(state, detail, right_w, key_prefix);
    if narrow {
        page = page.child(left).child(blank(16.0)).child(right);
        let _ = (left_h, right_h);
    } else {
        page = page.child(
            row()
                .key(format!("{key_prefix}pr.conversation"))
                .size(Size::Fixed(width), Size::Fixed(left_h.max(right_h)))
                .gap(col_gap)
                .align(Align::Start)
                .child(left)
                .child(right),
        );
    }
    if pr.kind == lumen_integrations::forge::TaskKind::PullRequest {
        page = page.child(blank(8.0));
        page = super::super::forge_pr_files::threads_section(state, page, width, key_prefix);
    }
    page
}

/// Right conversation column: Assignees, Reviewers and the Checks card.
pub(super) fn conversation_right(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    let mut column = col()
        .key(format!("{key_prefix}pr.conversation_right"))
        .size(Size::Fixed(width), Size::Auto)
        .gap(SPACE_2XL);
    let mut heights: Vec<f32> = Vec::new();

    let mut push = |(section, h): (El, f32)| {
        column = std::mem::replace(&mut column, col()).child(section);
        heights.push(h);
    };
    push(assignee_section(state, detail, width, key_prefix));
    if state.forge_pr().kind == lumen_integrations::forge::TaskKind::PullRequest {
        push(reviewer_section(state, detail, width, key_prefix));
    }
    push(label_section(state, detail, width, key_prefix));
    push(checks_section(state, width, key_prefix));
    let h = heights.iter().sum::<f32>() + (heights.len().saturating_sub(1)) as f32 * 20.0;
    column = column.size(Size::Fixed(width), Size::Fixed(h));
    (column, h)
}

fn assignee_section(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    // Assignees.
    let assignees_editor =
        super::super::forge_pr_edit::list_editor(state, PrEditScope::Assignees, width, key_prefix);
    let mut assignees = col().size(Size::Fixed(width), Size::Auto).gap(SPACE_XS);
    assignees = assignees.child(section_heading(
        &format!("{key_prefix}pr.assignees_heading"),
        &tr("git.forge.pr.assignees"),
        width,
        super::super::forge_pr_edit::edit_pencil(
            state,
            PrEditScope::Assignees,
            key_prefix,
            CONTROL_INNER,
        ),
    ));
    let assignees_editor_h = assignees_editor.as_ref().map(|(_, h)| *h);
    if let Some((editor, _)) = assignees_editor {
        assignees = assignees.child(editor);
    } else if detail.assignees.is_empty() {
        assignees = assignees.child(
            El::text(tr("git.forge.pr.no_assignees"), FS_BODY, muted())
                .fit_content()
                .height(Size::Fixed(20.0)),
        );
    } else {
        let mut list = col()
            .key(format!("{key_prefix}pr.assignees"))
            .role("list")
            .label(tr("git.forge.pr.assignees"))
            .gap(SPACE_XS);
        for (index, assignee) in detail.assignees.iter().enumerate() {
            list = list.child(avatar_row(
                &format!("{key_prefix}pr.assignee.{index}"),
                assignee,
            ));
        }
        assignees = assignees.child(list);
    }
    let assignees_h = if let Some(editor_h) = assignees_editor_h {
        LINE_H_BODY + SPACE_XS + editor_h
    } else if detail.assignees.is_empty() {
        2.0 * LINE_H_BODY + SPACE_XS
    } else {
        LINE_H_BODY
            + SPACE_XS
            + detail.assignees.len() as f32 * CONTROL_COMPACT
            + detail.assignees.len().saturating_sub(1) as f32 * SPACE_XS
    };
    (
        assignees.size(Size::Fixed(width), Size::Fixed(assignees_h)),
        assignees_h,
    )
}

fn reviewer_section(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    // Reviewers (pull requests only).
    let reviewers_editor =
        super::super::forge_pr_edit::list_editor(state, PrEditScope::Reviewers, width, key_prefix);
    let mut reviewers = col().size(Size::Fixed(width), Size::Auto).gap(SPACE_XS);
    reviewers = reviewers.child(section_heading(
        &format!("{key_prefix}pr.reviewers_heading"),
        &tr("forge.pr.reviewers.heading"),
        width,
        super::super::forge_pr_edit::edit_pencil(
            state,
            PrEditScope::Reviewers,
            key_prefix,
            CONTROL_INNER,
        ),
    ));
    let reviewers_editor_h = reviewers_editor.as_ref().map(|(_, h)| *h);
    if let Some((editor, _)) = reviewers_editor {
        reviewers = reviewers.child(editor);
    } else if detail.reviewers.is_empty() {
        reviewers = reviewers.child(
            El::text(tr("forge.pr.reviewers.none"), FS_BODY, muted())
                .fit_content()
                .height(Size::Fixed(20.0)),
        );
    } else {
        let mut list = col()
            .key(format!("{key_prefix}pr.reviewers"))
            .role("list")
            .label(tr("forge.pr.reviewers.heading"))
            .gap(SPACE_XS);
        for (index, reviewer) in detail.reviewers.iter().enumerate() {
            let word_key = format!("forge.pr.reviewers.{}", reviewer.state);
            let word = {
                let text = tr(&word_key);
                if text == word_key {
                    reviewer.state.to_lowercase()
                } else {
                    text
                }
            };
            let tone = match crate::state::review_kind(&reviewer.state) {
                ReviewKind::Approved => green(),
                ReviewKind::ChangesRequested => red(),
                ReviewKind::Requested => yellow(),
                ReviewKind::Other => muted(),
            };
            let row_el = avatar_row_with_state(
                &format!("{key_prefix}pr.reviewer.{index}"),
                &reviewer.name,
                &word,
                tone,
                width,
            );
            list = list.child(row_el);
        }
        reviewers = reviewers.child(list);
    }
    let reviewers_h = if let Some(editor_h) = reviewers_editor_h {
        LINE_H_BODY + SPACE_XS + editor_h
    } else if detail.reviewers.is_empty() {
        2.0 * LINE_H_BODY + SPACE_XS
    } else {
        LINE_H_BODY
            + SPACE_XS
            + detail.reviewers.len() as f32 * CONTROL_COMPACT
            + detail.reviewers.len().saturating_sub(1) as f32 * SPACE_XS
    };
    (
        reviewers.size(Size::Fixed(width), Size::Fixed(reviewers_h)),
        reviewers_h,
    )
}

fn label_section(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    // Labels.
    let labels_editor =
        super::super::forge_pr_edit::list_editor(state, PrEditScope::Labels, width, key_prefix);
    let mut labels = col().size(Size::Fixed(width), Size::Auto).gap(SPACE_XS);
    labels = labels.child(section_heading(
        &format!("{key_prefix}pr.labels_heading"),
        &tr("git.forge.pr.labels"),
        width,
        super::super::forge_pr_edit::edit_pencil(
            state,
            PrEditScope::Labels,
            key_prefix,
            CONTROL_INNER,
        ),
    ));
    let label_rows = labels_wrap(&detail.labels, width);
    let labels_h = if let Some((editor, editor_h)) = labels_editor {
        labels = labels.child(editor);
        LINE_H_BODY + SPACE_XS + editor_h
    } else if detail.labels.is_empty() {
        labels = labels.child(
            El::text(tr("git.forge.pr.no_labels"), FS_BODY, muted())
                .fit_content()
                .height(Size::Fixed(20.0)),
        );
        2.0 * LINE_H_BODY + SPACE_XS
    } else {
        let rows = label_rows.len() as f32;
        let mut list = col()
            .key(format!("{key_prefix}pr.labels"))
            .role("list")
            .label(tr("git.forge.pr.labels"))
            .gap(SPACE_XS);
        for (index, names) in label_rows.iter().enumerate() {
            let mut line_el = row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
                .gap(SPACE_SM);
            for (offset, name) in names.iter().enumerate() {
                let shown = fit_text(name, FS_CAPTION, width - 14.0, false);
                let w = text_width(&shown, FS_CAPTION, false).ceil() + 15.0;
                line_el = line_el.child(
                    row()
                        .key(format!("{key_prefix}pr.label.{}", index * 1000 + offset))
                        .role("listitem")
                        .label(name.clone())
                        .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                        .fill(over(t().wash, canvas()))
                        .border(divider(), 1.0)
                        .radius(RADIUS_LG)
                        .center()
                        .child(
                            El::text(shown, FS_CAPTION, fg_text())
                                .size(Size::Fixed(w - 14.0), Size::Fixed(LINE_H_SMALL)),
                        ),
                );
            }
            list = list.child(line_el);
        }
        labels = labels.child(list);
        LINE_H_BODY + SPACE_XS + rows * CONTROL_COMPACT + (rows - 1.0).max(0.0) * SPACE_XS
    };
    (
        labels.size(Size::Fixed(width), Size::Fixed(labels_h)),
        labels_h,
    )
}

/// The checks card with refresh and rerun.
fn checks_section(state: &State, width: f32, key_prefix: &str) -> (El, f32) {
    // Checks card.
    let card_w = width;
    let header_h = TEXT_PAIR_H + 2.0 * SPACE_MD;
    let row_h = CONTROL_LARGE;
    let checks = &state.forge_pr().checks;
    let rows_h = checks.len().max(1) as f32 * row_h;
    let checks_h = 2.0 + header_h + 1.0 + rows_h;
    let (summary_label, summary_color) = checks_card_summary(checks);
    let rerun_label = tr("git.forge.pr.rerun");
    let rerun_icon_only = card_w < 220.0;
    let can_rerun = state.forge_pr_lifecycle_supported(PrLifecycle::RerunChecks)
        && checks.iter().any(|c| c.is_rerunnable());
    let rerun_w = if !can_rerun {
        0.0
    } else if rerun_icon_only {
        24.0
    } else {
        (12.0 + 12.0 + 4.0 + text_width(&rerun_label, FS_CAPTION, true).ceil() + 12.0).ceil()
    };
    let rerun_gap = if can_rerun { 10.0 } else { 0.0 };
    let header_col_w =
        (card_w - 2.0 - 24.0 - 16.0 - 10.0 - 24.0 - 10.0 - rerun_w - rerun_gap).max(40.0);
    let summary_shown = fit_text(&summary_label, FS_CAPTION, header_col_w, false);
    let mut card = col()
        .key(format!("{key_prefix}pr.checks_card"))
        .role("list")
        .label(tr("forge.checks.checks"))
        .size(Size::Fixed(card_w), Size::Fixed(checks_h))
        .fill(t().surface_raised)
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .child(
            row()
                .size(Size::Fixed(card_w - 2.0), Size::Fixed(header_h))
                .padding(Edges::xy(SPACE_LG, SPACE_MD))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::CircleCheck),
                    ICON_LG,
                    summary_color,
                ))
                .child(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(TEXT_PAIR_H))
                        .gap(0.0)
                        .child({
                            let title = tr("forge.checks.checks");
                            let w = text_width(&title, FS_BODY, true).ceil() + 2.0;
                            El::text(title, FS_BODY, fg_text())
                                .semibold()
                                .size(Size::Fixed(w), Size::Fixed(LINE_H_BODY))
                        })
                        .child(
                            El::text(summary_shown, FS_CAPTION, muted())
                                .size(Size::Fixed(header_col_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                )
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        &format!("{key_prefix}pr.side.refresh"),
                        &tr("forge.checks.refresh"),
                        icons::svg(AppIcon::Refresh),
                    )
                    .icon_size(ICON_MD)
                    .ink(muted())
                    .radius(RADIUS_MD)
                    .busy(state.forge_pr().loading),
                    |s: &mut State| s.reload_forge_pr(),
                ))
                .then_if(can_rerun, |el| {
                    let mut rerun = crate::view::widgets::press::Pressable::new(
                        format!("{key_prefix}pr.side.rerun"),
                        rerun_label.clone(),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(rerun_w), Size::Fixed(CONTROL_COMPACT))
                            .border(t().border_raised, 1.0)
                            .radius(RADIUS_MD)
                            .gap(SPACE_XS)
                            .align(Align::Center)
                            .padding(Edges::xy(SPACE_SM, 0.0))
                            .child(El::icon(icons::svg(AppIcon::Refresh), ICON_SM, fg_text())),
                        |s: &mut State| s.forge_pr_lifecycle(PrLifecycle::RerunChecks),
                    );
                    if !rerun_icon_only {
                        let lw = text_width(&rerun_label, FS_CAPTION, true).ceil() + 2.0;
                        rerun = rerun.child(
                            El::text(rerun_label.clone(), FS_CAPTION, fg_text())
                                .medium()
                                .size(Size::Fixed(lw), Size::Fixed(LINE_H_SMALL)),
                        );
                    }
                    el.child(rerun)
                }),
        )
        .child(
            col()
                .size(Size::Fixed(card_w - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        );
    if checks.is_empty() {
        card = card.child(
            row()
                .size(Size::Fixed(card_w - 2.0), Size::Fixed(row_h))
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("forge.checks.none"), FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
    } else {
        for (index, check) in checks.iter().enumerate() {
            card = card.child(side_check_row(
                state,
                check,
                index,
                (card_w, row_h),
                key_prefix,
            ));
        }
    }
    (card, checks_h)
}

fn side_check_row(
    state: &State,
    check: &lumen_integrations::forge::CheckItem,
    index: usize,
    (card_w, row_h): (f32, f32),
    key_prefix: &str,
) -> El {
    let tone = check_tone(check);
    let label = tone.label();
    let label_w = text_width(&label, FS_CAPTION, false).ceil() + 2.0;
    let name_budget = (card_w - 2.0 - 24.0 - 14.0 - 12.0 - label_w - 24.0).max(24.0);
    let shown_name = fit_middle(&check.name, FS_BODY, name_budget, true);
    let name_w = text_width(&shown_name, FS_BODY, true).ceil() + 2.0;

    row()
        .key(format!("{key_prefix}pr.side_check.{index}"))
        .role("listitem")
        .control()
        .focusable(true)
        .label(tr_args(
            "forge.comment_meta",
            &[
                ("author", Arg::Str(&check.name)),
                ("created_at", Arg::Str(&label)),
            ],
        ))
        .size(Size::Fixed(card_w - 2.0), Size::Fixed(row_h))
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .on_press(|s: &mut State| s.set_forge_pr_tab(PrTab::Checks))
        .hover_wash(state)
        .child(El::icon(icons::svg(tone.icon()), ICON_MD, tone.color()))
        .child(
            El::text(shown_name, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(name_w), Size::Fixed(LINE_H_BODY)),
        )
        .child(spacer())
        .child(
            El::text(label, FS_CAPTION, muted())
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(El::icon(
            icons::svg(AppIcon::ChevronRight),
            ICON_SM,
            muted(),
        ))
}

/// Label names laid out in rows of chips that fit `width`.
pub(super) fn labels_wrap(labels: &[String], width: f32) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut used = 0.0_f32;
    for name in labels {
        let shown = fit_text(name, FS_CAPTION, (width - 14.0).max(20.0), false);
        let w = text_width(&shown, FS_CAPTION, false).ceil() + 15.0;
        if rows.is_empty() || used + w > width {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += w + 6.0;
        if let Some(last) = rows.last_mut() {
            last.push(name.clone());
        }
    }
    rows
}

/// Uppercase 11px section heading with a right-aligned edit pencil (when the page is editable).
pub(super) fn section_heading(key: &str, label: &str, width: f32, edit: Option<El>) -> El {
    let upper = label.to_uppercase();
    let upper_w = text_width(&upper, FS_CAPTION, true).ceil() + 2.0;
    row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(CONTROL_INNER))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(upper, FS_CAPTION, muted())
                .semibold()
                .size(Size::Fixed(upper_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(spacer())
        .then_if(edit.is_some(), |el| match edit {
            Some(pencil) => el.child(pencil),
            None => el,
        })
}

/// 24px avatar + login row for assignees.
pub(super) fn avatar_row(key: &str, name: &str) -> El {
    row()
        .key(key.to_owned())
        .role("listitem")
        .size(Size::Fixed(1.0), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(crate::view::widgets::blob::blob_avatar(name, name, 24.0))
        .child({
            let w = text_width(name, FS_BODY, true).ceil() + 2.0;
            El::text(name, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(w), Size::Fixed(LINE_H_BODY))
        })
}

pub(super) fn avatar_row_with_state(
    key: &str,
    name: &str,
    word: &str,
    tone: Color,
    width: f32,
) -> El {
    let word_w = text_width(word, FS_SMALL, false).ceil() + 2.0;
    let name_w = (width - 24.0 - 24.0 - word_w).max(20.0);
    row()
        .key(key.to_owned())
        .role("listitem")
        .label(tr_args(
            "forge.comment_meta",
            &[("author", Arg::Str(name)), ("created_at", Arg::Str(word))],
        ))
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(crate::view::widgets::blob::blob_avatar(name, name, 24.0))
        .child(
            El::text(fit_text(name, FS_BODY, name_w, true), FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(name_w), Size::Fixed(LINE_H_BODY)),
        )
        .child(spacer())
        .child(
            El::text(word.to_owned(), FS_SMALL, tone)
                .size(Size::Fixed(word_w), Size::Fixed(LINE_H_SMALL)),
        )
}
