//! The pull/merge request page: header actions, tabs and merge controls.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL,
    FS_TITLE, ICON_LG, ICON_MD, LINE_H_BODY, LINE_H_SMALL, LINE_H_TITLE, RADIUS_MD, ROW_DETAIL_H,
    SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, canvas, divider, edges, green, muted, over,
    readable_ink, red,
};
use lumen_integrations::forge::PrDetail;
use lumen_integrations::forge::merge_state::MergeDecision;

mod merge;
use merge::{pr_merge_bar, pr_move_bar};

/// Width of a labelled header button.
fn header_button_w(label: &str, icon: bool) -> f32 {
    let icon_w = if icon { 14.0 + 6.0 } else { 0.0 };
    text_width(label, FS_SMALL, true).ceil() + 1.0 + icon_w + 16.0 + 2.0
}

/// Bordered 28px action button of the PR header (`Refresh`, merge options). A disabled one is
/// faded, takes no focus and takes no press.
pub(in crate::view) fn header_button(
    state: &State,
    label: &str,
    key: &str,
    icon: Option<AppIcon>,
    enabled: bool,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let mut spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .height(CONTROL)
        .width(header_button_w(label, icon.is_some()))
        .font(FS_SMALL)
        .enabled(enabled);
    if let Some(icon) = icon {
        spec = spec.icon(icon).icon_size(ICON_MD);
    }
    Button::new(spec).build(state)
}

/// 28px icon-only action button of the PR/issue header (copy link, open in browser).
pub(super) fn header_icon_button(state: &State, label: &str, key: &str, icon: AppIcon) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, IconButtonTone, icon_button};
    let spec = IconButtonSpec::new(key, label, icons::svg(icon))
        .size(28.0)
        .icon_size(ICON_MD)
        .tone(IconButtonTone::Accent);
    icon_button(state, spec, |_: &mut State| {})
}

/// A code-style chip for a branch name (`main`, `feature/x`): dark fill, hairline border.
pub(super) fn branch_chip(text: &str) -> El {
    let w = crate::view::text::mono_width(text, FS_SMALL).ceil() + 12.0 + 2.0;
    row()
        .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
        .fill(if t().dark {
            crate::view::brand::black(102)
        } else {
            crate::view::brand::black(10)
        })
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::mono(text, FS_SMALL, fg_text())
                .size(Size::Fixed(w - 12.0), Size::Fixed(LINE_H_SMALL)),
        )
}

pub(super) fn tab_button(
    state: &State,
    tab: PrTab,
    label: &str,
    count: Option<usize>,
    icon: AppIcon,
) -> El {
    let key = match tab {
        PrTab::Conversation => "pr.tab.conversation",
        PrTab::Files => "pr.tab.files",
        PrTab::Checks => "pr.tab.checks",
    };
    let active = state.forge_pr().tab == tab;
    let hovered = is_hovered(state, key);
    let color = if active || hovered {
        fg_text()
    } else {
        muted()
    };
    let label_w = text_width(label, FS_BODY, true).ceil() + 1.0;
    let badge = count.map(|n| n.to_string());
    let badge_w = badge
        .as_ref()
        .map_or(0.0, |b| text_width(b, FS_CAPTION, true).ceil() + 12.0);
    let inner_w =
        6.0 + 14.0 + 4.0 + label_w + if badge.is_some() { 4.0 + badge_w } else { 0.0 } + 6.0;
    let mut content = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE - SPACE_2XS))
        .align(Align::Center)
        .gap(SPACE_XS)
        .padding(Edges::xy(SPACE_SM, 0.0))
        .child(El::icon(icons::svg(icon), ICON_MD, color))
        .child(
            El::text(label, FS_BODY, color)
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
        );
    if let Some(badge) = badge {
        content = content.child(
            row()
                .size(Size::Fixed(badge_w), Size::Fixed(LINE_H_SMALL))
                .fill(over(t().wash, canvas()))
                .radius(RADIUS_MD)
                .center()
                .child(El::text(badge.clone(), FS_CAPTION, muted()).medium().size(
                    Size::Fixed(text_width(&badge, FS_CAPTION, true).ceil() + 1.0),
                    Size::Fixed(LINE_H_SMALL),
                )),
        );
    }
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned()).build(
        col()
            .role("tab")
            .selected(active)
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
            .child(content)
            .child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(2.0))
                    .fill(if active {
                        fg_text()
                    } else {
                        Color::TRANSPARENT
                    }),
            ),
        move |s: &mut State| s.set_forge_pr_tab(tab),
    )
}

pub(in crate::view) fn pr_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    let gutter = if main_w < 520.0 { 16.0 } else { 24.0 };
    let inner = (main_w - gutter * 2.0).max(120.0);
    let title = pr.title();
    let repo = state
        .cwd()
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .map_or_else(|| tr("forge.pr.repo_fallback"), str::to_owned);
    let number = pr.detail.as_ref().map_or_else(
        || pr.selector.clone(),
        |d| {
            if d.pr.number == 0 {
                pr.selector.clone()
            } else {
                format!("#{}", d.pr.number)
            }
        },
    );

    let top = pr_top_row(state, main_w, gutter, &title, &repo, &number, key_prefix);
    let mut header = col().size(Size::Fixed(main_w), Size::Auto).child(top);
    let mut fixed_h = 44.0;
    if let Some(detail) = &pr.detail {
        header = header.child(pr_title_row(detail, title, main_w, gutter));
        header = header.child(pr_meta_row(detail, main_w, gutter));
        fixed_h += 2.0 * CONTROL_LARGE;
        if let Some(chips) = pr_chip_row(detail, main_w, gutter) {
            header = header.child(chips);
            fixed_h += 28.0;
        }
    }
    header = header.child(hairline(divider(), 1.0));
    fixed_h += 1.0;

    if let Some(detail) = &pr.detail {
        let is_pr = pr.kind == lumen_integrations::forge::TaskKind::PullRequest;
        header = header
            .child(pr_tabs(state, is_pr, main_w, gutter, key_prefix))
            .child(hairline(divider(), 1.0));
        fixed_h += CONTROL_LARGE + 1.0;
        // Tracker issues (Linear, Jira): the statuses the issue can move to.
        if !pr.source.is_empty() && !pr.moves.is_empty() {
            let bar = pr_move_bar(state, main_w, gutter, key_prefix);
            header = header.child(bar).child(hairline(divider(), 1.0));
            fixed_h += 45.0;
        }
        if is_pr {
            let bar = pr_merge_bar(state, detail, main_w, gutter, key_prefix);
            header = header.child(bar).child(hairline(divider(), 1.0));
            fixed_h += 45.0;
        }
    }

    // Scrolling body: the active tab.
    let body_h = (height - fixed_h).max(80.0);
    let mut page = col()
        .size(Size::Fixed(inner), Size::Fixed(body_h))
        .padding(edges(0.0, SPACE_XL, 0.0, SPACE_XL))
        .gap(0.0)
        .clip();
    if pr.loading {
        page = page.child(loading_row(&tr("forge.pr.loading"), inner, 28.0));
    }
    if let Some(error) = &pr.error {
        let (box_el, _) = error_box(std::slice::from_ref(error), inner);
        page = page.child(box_el);
    }
    if let Some(detail) = &pr.detail {
        page = pr_detail_sections(state, page, detail, inner, key_prefix, body_h);
    } else if pr.error.is_none() && !pr.loading && pr.selector.is_empty() {
        page = page.child(line(tr("forge.pr.open_hint"), FS_BODY, muted(), 28.0));
    }
    let viewport = scrollable_page(
        state,
        Some(crate::state::ScrollRegion::PullRequest),
        page,
        state.forge_pr().scroll_offset(),
        inner,
        body_h,
        main_w,
    );
    col()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .child(header.size(Size::Fixed(main_w), Size::Fixed(fixed_h)))
        .child(viewport)
}

/// Row 1 (44px): back, repository and number; the page actions on the right.
fn pr_top_row(
    state: &State,
    main_w: f32,
    gutter: f32,
    title: &str,
    repo: &str,
    number: &str,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let inner = (main_w - gutter * 2.0).max(120.0);
    // Row 1 (44px): back, repository, number; Refresh on the right.
    let back = pr_back_button(state, key_prefix);
    let number_tail = ["\u{b7}  ", number].concat();
    let repo_shown = fit_text(repo, FS_BODY, (inner * 0.4).max(60.0), false);
    // Labelled actions give way to icons (still named for assistive technology) when their
    // translations would not fit beside the repository and number.
    let is_issue = pr.kind == lumen_integrations::forge::TaskKind::Issue;
    let mut actions = vec![
        tr("forge.tasks.refresh"),
        tr("git.forge.pr.start_workspace"),
    ];
    actions.push(if is_issue {
        tr("review_loop.issue.send")
    } else {
        tr("git.forge.pr.review")
    });
    if is_issue {
        actions.push(tr("git.forge.pr.reopen"));
    }
    let actions_w: f32 = actions
        .iter()
        .map(|label| header_button_w(label, true) + SPACE_MD)
        .sum();
    let links_w = 2.0 * (28.0 + SPACE_MD);
    let lead_w = 28.0
        + text_width(&repo_shown, FS_BODY, false)
        + text_width(&number_tail, FS_BODY, false)
        + 3.0 * SPACE_MD;
    let compact = main_w < 640.0 || lead_w + actions_w + links_w + 2.0 * gutter > main_w;
    let mut top = row()
        .key(format!("{key_prefix}pr.title"))
        .heading(1)
        .label(title)
        .size(Size::Fixed(main_w), Size::Fixed(ROW_DETAIL_H))
        .padding(edges(gutter - 6.0, 0.0, gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(back)
        .child(El::text(repo_shown.clone(), FS_BODY, fg_text()).size(
            Size::Fixed(text_width(&repo_shown, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(LINE_H_BODY),
        ))
        .child(El::text(number_tail.clone(), FS_BODY, muted()).size(
            Size::Fixed(text_width(&number_tail, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(LINE_H_BODY),
        ))
        .child(spacer());
    top = pr_work_actions(state, top, compact, key_prefix);
    if pr.is_busy() {
        top = top.child(line(
            tr("forge.pr.working"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ));
    }
    let refresh = tr("forge.tasks.refresh");
    let refresh_key = format!("{key_prefix}pr.refresh");
    top = top.child(
        if compact {
            header_icon_button(state, &refresh, &refresh_key, AppIcon::Refresh)
        } else {
            header_button(state, &refresh, &refresh_key, Some(AppIcon::Refresh), true)
        }
        .on_press(|s: &mut State| s.reload_forge_pr()),
    );
    top = pr_lifecycle_and_links(state, top, key_prefix);
    top
}

/// The chevron back to the task list.
fn pr_back_button(state: &State, key_prefix: &str) -> El {
    {
        let key = format!("{key_prefix}pr.back");
        let hovered = is_hovered(state, &key);
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &tr("forge.pr.back"), icons::svg(AppIcon::ChevronLeft))
                .size(28.0)
                .icon_size(ICON_LG)
                .ink(muted())
                .fill(if hovered {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD),
            |s: &mut State| s.open_tasks(),
        )
    }
}

/// Hand the issue or the pull request to an agent or a new workspace.
fn pr_work_actions(state: &State, mut top: El, compact: bool, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    if pr.detail.is_some() && pr.kind == lumen_integrations::forge::TaskKind::Issue {
        let send = tr("review_loop.issue.send");
        let start = tr("git.forge.pr.start_workspace");
        let send_key = format!("{key_prefix}pr.send_issue");
        let start_key = format!("{key_prefix}pr.workspace");
        top = top
            .child(if compact {
                header_icon_button(state, &send, &send_key, AppIcon::Bot)
                    .on_press(|s: &mut State| s.ask_agent_about_issue())
            } else {
                header_button(state, &send, &send_key, Some(AppIcon::Bot), true)
                    .on_press(|s: &mut State| s.ask_agent_about_issue())
            })
            .child(if compact {
                header_icon_button(state, &start, &start_key, AppIcon::ArrowRight)
                    .on_press(|s: &mut State| s.start_workspace_from_pr())
            } else {
                header_button(state, &start, &start_key, Some(AppIcon::ArrowRight), true)
                    .on_press(|s: &mut State| s.start_workspace_from_pr())
            });
    }
    if pr.detail.is_some() && pr.kind == lumen_integrations::forge::TaskKind::PullRequest {
        let can_review = pr.detail.as_ref().is_some_and(|detail| {
            let state = detail.pr.state.to_ascii_lowercase();
            (state == "open" || state == "draft") && !detail.pr.url.is_empty()
        });
        if can_review {
            top = top.child(if compact {
                header_icon_button(
                    state,
                    &tr("git.forge.pr.review"),
                    &format!("{key_prefix}pr.review"),
                    AppIcon::MessageSquare,
                )
                .on_press(|s: &mut State| s.open_forge_pr_review())
            } else {
                header_button(
                    state,
                    &tr("git.forge.pr.review"),
                    &format!("{key_prefix}pr.review"),
                    Some(AppIcon::MessageSquare),
                    true,
                )
                .on_press(|s: &mut State| s.open_forge_pr_review())
            });
        }
        top = top.child(if compact {
            header_icon_button(
                state,
                &tr("git.forge.pr.start_workspace"),
                &format!("{key_prefix}pr.workspace"),
                AppIcon::ArrowRight,
            )
            .on_press(|s: &mut State| s.start_workspace_from_pr())
        } else {
            header_button(
                state,
                &tr("git.forge.pr.start_workspace"),
                &format!("{key_prefix}pr.workspace"),
                Some(AppIcon::ArrowRight),
                true,
            )
            .on_press(|s: &mut State| s.start_workspace_from_pr())
        });
    }
    top
}

/// Close or reopen an issue, then copy or open the link.
fn pr_lifecycle_and_links(state: &State, mut top: El, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    if pr.kind == lumen_integrations::forge::TaskKind::Issue
        && state.forge_pr_lifecycle_supported(PrLifecycle::Close)
        && !pr.is_busy()
        && let Some(detail) = pr.detail.as_ref()
    {
        let closed = detail.pr.state.to_ascii_lowercase().contains("clos");
        let (op, label) = if closed {
            (PrLifecycle::Reopen, tr("git.forge.pr.reopen"))
        } else {
            (PrLifecycle::Close, tr("git.forge.pr.close"))
        };
        top = top.child(
            header_button(
                state,
                &label,
                &format!("{key_prefix}pr.life.{op:?}"),
                None,
                true,
            )
            .on_press(move |s: &mut State| s.forge_pr_lifecycle(op)),
        );
    }
    if pr
        .detail
        .as_ref()
        .is_some_and(|detail| !detail.pr.url.is_empty())
    {
        top = top
            .child(
                header_icon_button(
                    state,
                    &tr("git.forge.pr.copy_link"),
                    &format!("{key_prefix}pr.copy_link"),
                    AppIcon::Copy,
                )
                .on_press(|s: &mut State| s.copy_forge_link()),
            )
            .child(
                header_icon_button(
                    state,
                    &tr("git.forge.pr.open_link"),
                    &format!("{key_prefix}pr.open_link"),
                    AppIcon::Link,
                )
                .on_press(|s: &mut State| s.open_forge_link()),
            );
    }
    top
}

/// Row 2: the title, 18px semibold.
fn pr_title_row(detail: &PrDetail, title: String, main_w: f32, gutter: f32) -> El {
    let inner = (main_w - gutter * 2.0).max(120.0);
    let status = &detail.pr;
    let heading = if status.title.is_empty() {
        title
    } else {
        status.title.clone()
    };
    let shown = fit_text(&heading, FS_TITLE, inner, true);

    row()
        .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
        .padding(edges(gutter, SPACE_XS, gutter, 0.0))
        .align(Align::Center)
        .child(fixed_label_semibold(
            &shown,
            FS_TITLE,
            fg_text(),
            LINE_H_TITLE,
        ))
}

/// Row 3: state pill, author, base <- head.
fn pr_meta_row(detail: &PrDetail, main_w: f32, gutter: f32) -> El {
    let inner = (main_w - gutter * 2.0).max(120.0);
    let status = &detail.pr;
    let lowered = status.state.to_ascii_lowercase();
    // The state ("Open"), not the verb of the same English word.
    let state_text = if lowered == "draft" {
        tr("shell.workspaces.state_draft")
    } else {
        crate::view::tasks_page::state_label(&lowered)
    };
    let tone = if lowered.contains("merge") {
        t().important
    } else if lowered.contains("clos") || lowered.contains("cancel") {
        red()
    } else {
        green()
    };
    // The pill ink follows the theme fill so it stays AA in light, dark and high contrast.
    let pill_ink = readable_ink(
        tone,
        &[crate::view::brand::WHITE, crate::view::brand::BLACK],
    );
    let pill_w = text_width(&state_text, FS_SMALL, true).ceil() + 17.0;
    let author = if detail.author.is_empty() {
        tr("forge.pr.unknown_author")
    } else {
        detail.author.clone()
    };
    let author_w = text_width(&author, FS_SMALL, true).ceil() + 1.0;
    let head_shown = fit_middle(&status.head_ref, FS_SMALL, (inner * 0.3).max(60.0), false);

    row()
        .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
        .padding(edges(gutter, 0.0, gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(pill_w), Size::Fixed(CONTROL_INNER))
                .fill(tone)
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(state_text, FS_SMALL, pill_ink)
                        .medium()
                        .size(Size::Fixed(pill_w - 16.0), Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .child(
            row()
                .size(
                    Size::Fixed(16.0 + 6.0 + author_w),
                    Size::Fixed(LINE_H_SMALL),
                )
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(crate::view::widgets::blob::blob_avatar(
                    &author, &author, 16.0,
                ))
                .child(
                    El::text(author.clone(), FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(author_w), Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .then_if(
            !status.base_ref.is_empty() || !status.head_ref.is_empty(),
            |el| {
                el.child(branch_chip(&fit_middle(
                    &status.base_ref,
                    FS_SMALL,
                    (inner * 0.2).max(40.0),
                    false,
                )))
                .child(El::icon(icons::svg(AppIcon::ArrowLeft), ICON_MD, muted()))
                .child(branch_chip(&head_shown))
            },
        )
}

/// Labels and assignees, as many as fit.
fn pr_chip_row(detail: &PrDetail, main_w: f32, gutter: f32) -> Option<El> {
    let inner = (main_w - gutter * 2.0).max(120.0);
    let mut chips: Vec<String> = Vec::new();
    for label in detail.labels.iter().take(4) {
        chips.push(label.clone());
    }
    if detail.labels.len() > 4 {
        chips.push(format!("+{}", detail.labels.len() - 4));
    }
    for assignee in detail.assignees.iter().take(3) {
        chips.push(tr_args(
            "git.forge.pr.assignee",
            &[("name", Arg::Str(assignee))],
        ));
    }
    if !chips.is_empty() {
        let mut chip_row = row()
            .size(Size::Fixed(main_w), Size::Fixed(CONTROL))
            .padding(edges(gutter, 0.0, gutter, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center);
        let mut used = 0.0_f32;
        for chip in chips {
            let avail = (inner - used - 6.0).max(0.0);
            if avail < 24.0 {
                break;
            }
            let shown = fit_text(&chip, FS_CAPTION, avail - 14.0, false);
            let w = text_width(&shown, FS_CAPTION, false).ceil() + 15.0;
            used += w + 6.0;
            chip_row = chip_row.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(CONTROL_INNER))
                    .fill(over(t().wash, canvas()))
                    .border(divider(), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(shown, FS_CAPTION, muted())
                            .size(Size::Fixed(w - 14.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            );
        }
        return Some(chip_row);
    }
    None
}

/// Conversation, and for a pull request its checks and files.
fn pr_tabs(state: &State, is_pr: bool, main_w: f32, gutter: f32, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    let mut tabs = row()
        .key(format!("{key_prefix}pr.tabs"))
        .role("tablist")
        .label(tr("tab.pull_request"))
        .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
        .padding(edges(gutter - 8.0, 0.0, gutter, 0.0))
        .gap(SPACE_XS)
        .child(tab_button(
            state,
            PrTab::Conversation,
            &tr("forge.pr.tab_conversation"),
            None,
            AppIcon::MessageSquare,
        ));
    if is_pr {
        tabs = tabs
            .child(tab_button(
                state,
                PrTab::Checks,
                &tr("forge.pr.tab_checks"),
                Some(pr.checks.len()),
                AppIcon::ListChecks,
            ))
            .child(tab_button(
                state,
                PrTab::Files,
                &tr("forge.pr.tab_files"),
                (!pr.files.files.is_empty()).then_some(pr.files.files.len()),
                AppIcon::FileCode,
            ));
    }
    tabs
}
