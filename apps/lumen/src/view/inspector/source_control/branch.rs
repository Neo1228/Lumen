//! The branch line with sync counts.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, SPACE_2XS,
    SPACE_LG, SPACE_XS, dim, divider, edges, fg_text,
};

/// The HEAD row (branch or detached badge, ahead/behind, refresh) and a quiet status line with the
/// comparison base.
pub(super) fn branch_block(state: &State, width: f32) -> El {
    let snapshot = state.scm_snapshot();
    let inner = (width - 24.0).max(80.0);
    // Row A (28px): branch button on the left, "Create PR" on the right. Row B (20px): compare
    // stats against the base on the left, the line totals of the working tree on the right.
    let compare_ahead = state.scm().compare().map_or(0, |c| c.ahead);
    let has_branch = snapshot.is_some_and(|s| !s.detached && s.branch.is_some());
    let dirty = snapshot.is_some_and(|s| {
        s.count(ScmArea::Changes)
            + s.count(ScmArea::Staged)
            + s.count(ScmArea::Untracked)
            + s.count(ScmArea::Conflicts)
            > 0
    });
    let can_create_pr =
        has_branch && snapshot.is_some_and(|s| s.has_commits) && compare_ahead > 0 && !dirty;
    let pr_label = tr("scm.create_pr");
    let pr_w = if has_branch {
        (text_width(&pr_label, FS_CAPTION, true) + 17.0).ceil()
    } else {
        0.0
    };
    let branch_budget = (inner - if has_branch { pr_w + 8.0 } else { 0.0 } - 4.0).max(40.0);
    let mut head = row()
        .size(Size::Fixed(inner), Size::Fixed(CONTROL))
        .align(Align::Center)
        .gap(SPACE_2XS);
    match snapshot {
        Some(s) if s.detached => {
            let color = git_color(ScmKind::Modified);
            let label = if s.head.is_empty() {
                tr("scm.detached")
            } else {
                tr_args("scm.detached_with_head", &[("head", Arg::Str(&s.head))])
            };
            let shown = fit_text(&label, FS_CAPTION, branch_budget - 16.0, false);
            let shown_w = text_width(&shown, FS_CAPTION, true).ceil() + 1.0;
            head = head
                .child(El::icon(icons::svg(AppIcon::GitCommit), ICON_SM, color))
                .child(
                    El::text(shown, FS_CAPTION, color)
                        .medium()
                        .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                );
        }
        Some(s) => {
            let name = s.branch.clone().unwrap_or_else(|| tr("scm.no_branch"));
            let shown = fit_mono_head(&name, FS_SMALL, branch_budget - 30.0);
            let shown_w = mono_width(&shown, FS_SMALL).ceil() + 1.0;
            let hovered = is_hovered(state, "scm.branch");
            head = head.child(
                crate::view::widgets::press::Pressable::new("scm.branch", tr("git.view.branches"))
                    .rest(if hovered {
                        t().selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(shown_w + 30.0), Size::Fixed(CONTROL_COMPACT))
                            .radius(RADIUS_MD)
                            .padding(edges(0.0, 0.0, 0.0, 0.0))
                            .align(Align::Center)
                            .gap(SPACE_2XS)
                            .child(El::icon(icons::svg(AppIcon::GitBranch), ICON_SM, muted()))
                            .child(
                                El::mono(shown, FS_SMALL, fg_text())
                                    .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                            )
                            .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
                        |s: &mut State| s.scm_set_view(ScmView::Branches),
                    ),
            );
        }
        None => {}
    }
    head = head.child(spacer());
    if has_branch {
        let hovered = is_hovered(state, "scm.create-pr");
        // Unavailable reads as an empty outline with dim words, not as a grey button.
        let fill = if !can_create_pr {
            Color::TRANSPARENT
        } else if hovered {
            mix_alpha(t().accent, 90.0, 255)
        } else {
            t().accent
        };
        let mut button =
            crate::view::widgets::press::Pressable::new("scm.create-pr", pr_label.clone())
                .frame(row())
                .size(Size::Fixed(pr_w), Size::Fixed(CONTROL_COMPACT))
                .fill(fill)
                .radius(RADIUS_MD)
                .center();
        if !can_create_pr {
            button = button.border(divider(), 1.0);
        }
        button = crate::view::widgets::press::gate(button, can_create_pr, |s: &mut State| {
            s.scm_pr_open()
        });
        head = head.child(
            button.child(
                El::text(
                    &pr_label,
                    FS_CAPTION,
                    if can_create_pr { t().on_accent } else { dim() },
                )
                .medium()
                .size(
                    Size::Fixed(text_width(&pr_label, FS_CAPTION, true) + 1.0),
                    Size::Fixed(LINE_H_SMALL),
                ),
            ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(BRANCH_H))
        .padding(edges(SPACE_LG, SPACE_XS, SPACE_LG, 0.0))
        .child(head)
        .child(status_line(state, inner))
}
