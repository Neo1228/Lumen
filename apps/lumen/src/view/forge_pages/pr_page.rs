//! The pull/merge request page: header actions, tabs and merge controls.

use super::*;
use crate::theme_tokens::HAIRLINE;
use crate::view::theme::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use lumen_integrations::forge::PrDetail;
use lumen_integrations::forge::merge_state::MergeDecision;

/// Width of a labelled header button.
fn header_button_w(label: &str, icon: bool) -> f32 {
    let icon_w = if icon { 14.0 + 6.0 } else { 0.0 };
    text_width(label, 12.0, true).ceil() + 1.0 + icon_w + 16.0 + 2.0
}

/// Bordered 28px action button of the PR header (`Refresh`, merge options).
pub(in crate::view) fn header_button(
    state: &State,
    label: &str,
    key: &str,
    icon: Option<AppIcon>,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let mut spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .height(28.0)
        .width(header_button_w(label, icon.is_some()))
        .font(FS_SMALL);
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
    let w = crate::view::text::mono_width(text, 12.0).ceil() + 12.0 + 2.0;
    row()
        .size(Size::Fixed(w), Size::Fixed(24.0))
        .fill(if t().dark {
            crate::view::brand::black(102)
        } else {
            crate::view::brand::black(10)
        })
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .center()
        .child(El::mono(text, 12.0, fg_text()).size(Size::Fixed(w - 12.0), Size::Fixed(16.0)))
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
        .map_or(0.0, |b| text_width(b, 11.0, true).ceil() + 12.0);
    let inner_w =
        6.0 + 14.0 + 4.0 + label_w + if badge.is_some() { 4.0 + badge_w } else { 0.0 } + 6.0;
    let mut content = row()
        .size(Size::Fixed(inner_w), Size::Fixed(35.0))
        .align(Align::Center)
        .gap(SPACE_XS)
        .padding(Edges::xy(SPACE_SM, 0.0))
        .child(El::icon(icons::svg(icon), ICON_MD, color))
        .child(
            El::text(label, FS_BODY, color)
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(18.0)),
        );
    if let Some(badge) = badge {
        content = content.child(
            row()
                .size(Size::Fixed(badge_w), Size::Fixed(18.0))
                .fill(over(t().input, canvas()))
                .radius(RADIUS_LG)
                .center()
                .child(El::text(badge.clone(), FS_TINY, muted()).medium().size(
                    Size::Fixed(text_width(&badge, 11.0, true).ceil() + 1.0),
                    Size::Fixed(16.0),
                )),
        );
    }
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned()).build(
        col()
            .role("tab")
            .selected(active)
            .size(Size::Fixed(inner_w), Size::Fixed(38.0))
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
        fixed_h += 35.0 + 34.0;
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
        fixed_h += 39.0;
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
        .padding(edges(0.0, SPACE_2XL, 0.0, SPACE_2XL))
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
    let repo_shown = fit_text(&repo, FS_BODY, (inner * 0.4).max(60.0), false);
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
        .size(Size::Fixed(main_w), Size::Fixed(44.0))
        .padding(edges(gutter - 6.0, 0.0, gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(back)
        .child(El::text(repo_shown.clone(), FS_BODY, fg_text()).size(
            Size::Fixed(text_width(&repo_shown, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(20.0),
        ))
        .child(El::text(number_tail.clone(), FS_BODY, muted()).size(
            Size::Fixed(text_width(&number_tail, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(20.0),
        ))
        .child(spacer());
    top = pr_work_actions(state, top, compact, key_prefix);
    if pr.is_busy() {
        top = top.child(line(tr("forge.pr.working"), FS_SMALL, muted(), 17.0));
    }
    let refresh = tr("forge.tasks.refresh");
    let refresh_key = format!("{key_prefix}pr.refresh");
    top = top.child(
        if compact {
            header_icon_button(state, &refresh, &refresh_key, AppIcon::Refresh)
        } else {
            header_button(state, &refresh, &refresh_key, Some(AppIcon::Refresh))
        }
        .on_press(|s: &mut State| s.reload_forge_pr()),
    );
    top = pr_lifecycle_and_links(state, top, key_prefix);
    top
}

/// The chevron back to the task list.
fn pr_back_button(state: &State, key_prefix: &str) -> El {
    let back = {
        let key = format!("{key_prefix}pr.back");
        let hovered = is_hovered(state, &key);
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &tr("forge.pr.back"), icons::svg(AppIcon::ChevronLeft))
                .size(28.0)
                .icon_size(ICON_LG)
                .ink(muted())
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD),
            |s: &mut State| s.open_tasks(),
        )
    };
    back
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
                header_button(state, &send, &send_key, Some(AppIcon::Bot))
                    .on_press(|s: &mut State| s.ask_agent_about_issue())
            })
            .child(if compact {
                header_icon_button(state, &start, &start_key, AppIcon::ArrowRight)
                    .on_press(|s: &mut State| s.start_workspace_from_pr())
            } else {
                header_button(state, &start, &start_key, Some(AppIcon::ArrowRight))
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
            header_button(state, &label, &format!("{key_prefix}pr.life.{op:?}"), None)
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
    let shown = fit_text(&heading, 20.0, inner, true);

    row()
        .size(Size::Fixed(main_w), Size::Fixed(35.0))
        .padding(edges(gutter, SPACE_XS, gutter, 0.0))
        .align(Align::Center)
        .child(fixed_label_semibold(&shown, 20.0, fg_text(), 28.0))
}

/// Row 3: state pill, author, base <- head.
fn pr_meta_row(detail: &PrDetail, main_w: f32, gutter: f32) -> El {
    let inner = (main_w - gutter * 2.0).max(120.0);
    let status = &detail.pr;
    let lowered = status.state.to_ascii_lowercase();
    let mut chars = lowered.chars();
    let state_text = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
        None => String::new(),
    };
    let state_text = lumen_i18n::tr_source(&state_text);
    let tone = if lowered.contains("merge") {
        t().callout_important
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
    let pill_w = text_width(&state_text, 12.0, true).ceil() + 17.0;
    let author = if detail.author.is_empty() {
        tr("forge.pr.unknown_author")
    } else {
        detail.author.clone()
    };
    let author_w = text_width(&author, 12.0, true).ceil() + 1.0;
    let head_shown = fit_middle(&status.head_ref, 12.0, (inner * 0.3).max(60.0), false);
    let meta = row()
        .size(Size::Fixed(main_w), Size::Fixed(34.0))
        .padding(edges(gutter, 0.0, gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_LG)
        .child(
            row()
                .size(Size::Fixed(pill_w), Size::Fixed(20.0))
                .fill(tone)
                .radius(RADIUS_LG)
                .center()
                .child(
                    El::text(state_text, FS_SMALL, pill_ink)
                        .medium()
                        .size(Size::Fixed(pill_w - 16.0), Size::Fixed(16.0)),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(16.0 + 6.0 + author_w), Size::Fixed(18.0))
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(crate::view::widgets::blob::blob_avatar(
                    &author, &author, 16.0,
                ))
                .child(
                    El::text(author.clone(), FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(author_w), Size::Fixed(16.0)),
                ),
        )
        .then_if(
            !status.base_ref.is_empty() || !status.head_ref.is_empty(),
            |el| {
                el.child(branch_chip(&fit_middle(
                    &status.base_ref,
                    12.0,
                    (inner * 0.2).max(40.0),
                    false,
                )))
                .child(El::icon(icons::svg(AppIcon::ArrowLeft), ICON_MD, muted()))
                .child(branch_chip(&head_shown))
            },
        );
    meta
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
            .size(Size::Fixed(main_w), Size::Fixed(28.0))
            .padding(edges(gutter, 0.0, gutter, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center);
        let mut used = 0.0_f32;
        for chip in chips {
            let avail = (inner - used - 6.0).max(0.0);
            if avail < 24.0 {
                break;
            }
            let shown = fit_text(&chip, FS_TINY, avail - 14.0, false);
            let w = text_width(&shown, FS_TINY, false).ceil() + 15.0;
            used += w + 6.0;
            chip_row = chip_row.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(20.0))
                    .fill(over(t().input, canvas()))
                    .border(divider(), 1.0)
                    .radius(RADIUS_LG)
                    .center()
                    .child(
                        El::text(shown, FS_TINY, muted())
                            .size(Size::Fixed(w - 14.0), Size::Fixed(14.0)),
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
        .size(Size::Fixed(main_w), Size::Fixed(38.0))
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

/// The statuses a tracker issue can move to.
fn pr_move_bar(state: &State, main_w: f32, gutter: f32, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    let inner = (main_w - gutter * 2.0).max(120.0);
    let mut bar = row()
        .key(format!("{key_prefix}pr.moves"))
        .size(Size::Fixed(main_w), Size::Fixed(44.0))
        .fill(if t().dark {
            crate::view::brand::black(77)
        } else {
            crate::view::brand::black(8)
        })
        .padding(Edges::xy(gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD);
    let lead = tr("git.forge.pr.move_to");
    let lead_w = text_width(&lead, FS_BODY, false).ceil() + 1.0;
    bar = bar.child(El::text(lead, FS_BODY, muted()).size(Size::Fixed(lead_w), Size::Fixed(20.0)));
    let mut room = inner - lead_w - 8.0;
    for (index, target) in pr.moves.iter().enumerate() {
        let w = text_width(&target.name, 12.0, true).ceil() + 1.0 + 16.0 + 2.0 + 8.0;
        if w > room {
            break;
        }
        room -= w;
        let mut button = header_button(
            state,
            &target.name,
            &format!("{key_prefix}pr.move.{index}"),
            None,
        );
        button = crate::view::widgets::press::gate(button, !pr.is_busy(), move |s: &mut State| {
            s.forge_tracker_move(index)
        });
        bar = bar.child(button);
    }
    bar
}

/// The darker band: status dot and text, lifecycle offers, auto merge and the merge button.
fn pr_merge_bar(
    state: &State,
    detail: &PrDetail,
    main_w: f32,
    gutter: f32,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let decision = crate::state::merge_decision(detail);
    let dot_color = match decision.tone {
        MergeTone::Green => green(),
        MergeTone::Yellow => yellow(),
        MergeTone::Red => red(),
        MergeTone::Gray => muted(),
        MergeTone::Purple => t().callout_important,
    };
    let status_text = tr(&format!("forge.pr.merge.status.{}", decision.status));
    let mut bar = row()
        .key(format!("{key_prefix}pr.actions"))
        .size(Size::Fixed(main_w), Size::Fixed(44.0))
        .fill(if t().dark {
            crate::view::brand::black(77)
        } else {
            crate::view::brand::black(8)
        })
        .padding(Edges::xy(gutter, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .fill(dot_color)
                .radius(RADIUS_XS),
        )
        .child(El::text(status_text.clone(), FS_BODY, fg_text()).size(
            Size::Fixed(text_width(&status_text, FS_BODY, false).ceil() + 1.0),
            Size::Fixed(20.0),
        ));
    if !pr.is_busy() {
        let room =
            main_w - gutter * 2.0 - 8.0 - text_width(&status_text, FS_BODY, false).ceil() - 320.0;
        bar = pr_lifecycle_offers(state, bar, detail, &decision, room, key_prefix);
    }
    bar = bar.child(spacer());
    bar = pr_auto_merge(state, bar, &decision, key_prefix);
    if pr.confirm_merge {
        bar = bar.child(
            header_button(
                state,
                &tr("common.cancel"),
                &format!("{key_prefix}pr.cancel"),
                None,
            )
            .on_press(|s: &mut State| s.cancel_forge_merge()),
        );
    }
    bar.child(pr_merge_split(state, detail, &decision, key_prefix))
}

/// Left of the spacer: ready, update branch, close/reopen while the bar has room.
fn pr_lifecycle_offers(
    state: &State,
    mut bar: El,
    detail: &PrDetail,
    decision: &MergeDecision,
    mut room: f32,
    key_prefix: &str,
) -> El {
    let status = &detail.pr;
    let lowered = status.state.to_ascii_lowercase();
    let mut offers: Vec<(PrLifecycle, String)> = Vec::new();
    if !lowered.contains("merge") && !lowered.contains("clos") {
        if detail.draft {
            offers.push((PrLifecycle::Ready, tr("git.forge.pr.ready")));
        }
        if decision.status == "behind" {
            offers.push((PrLifecycle::UpdateBranch, tr("git.forge.pr.update_branch")));
        }
        offers.push((PrLifecycle::Close, tr("git.forge.pr.close")));
    } else if lowered.contains("clos") {
        offers.push((PrLifecycle::Reopen, tr("git.forge.pr.reopen")));
    }
    offers.retain(|(op, _)| state.forge_pr_lifecycle_supported(*op));
    for (op, label) in offers {
        let w = text_width(&label, 12.0, true).ceil() + 1.0 + 16.0 + 2.0 + 8.0;
        if w > room {
            break;
        }
        room -= w;
        bar = bar.child(
            header_button(state, &label, &format!("{key_prefix}pr.life.{op:?}"), None)
                .on_press(move |s: &mut State| s.forge_pr_lifecycle(op)),
        );
    }
    bar
}

fn pr_auto_merge(state: &State, mut bar: El, decision: &MergeDecision, key_prefix: &str) -> El {
    match decision.auto {
        AutoMerge::Hidden => {}
        AutoMerge::Available | AutoMerge::Armed(_) | AutoMerge::Disabled(_) => {
            let (label, enabled) = match decision.auto {
                AutoMerge::Armed(method) => (
                    tr_args("forge.pr.auto_merge.armed", &[("method", Arg::Str(method))]),
                    true,
                ),
                AutoMerge::Available => (tr("forge.pr.auto_merge.enable"), true),
                _ => (tr("forge.pr.auto_merge.enable"), false),
            };
            let key = format!("{key_prefix}pr.auto");
            let mut button = header_button(state, &label, &key, None);
            button = crate::view::widgets::press::gate(button, enabled, |s: &mut State| {
                s.pr_toggle_auto_merge()
            });
            bar = bar.child(button);
        }
    }
    bar
}

/// Merge and merge method: one split button.
fn pr_merge_split(
    state: &State,
    detail: &PrDetail,
    decision: &MergeDecision,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    let status = &detail.pr;
    let merge_enabled = !matches!(decision.merge, MergeButton::Disabled(_));
    let confirm = pr.confirm_merge;
    let merge_label = if confirm {
        tr_args(
            "forge.pr.confirm_merge",
            &[("n", Arg::Usize(status.number as usize))],
        )
    } else {
        match pr.merge_method {
            MergeMethod::Merge => tr("forge.pr.merge"),
            MergeMethod::Squash => tr("forge.pr.merge_squash"),
            MergeMethod::Rebase => tr("forge.pr.merge_rebase"),
        }
    };
    let merge_w = text_width(&merge_label, 12.0, true).ceil() + 1.0 + 16.0;
    let mhover = is_hovered(state, &format!("{key_prefix}pr.merge"));
    let chover = is_hovered(state, &format!("{key_prefix}pr.method"));
    // Success fill (theme token, so it follows dark/light/high contrast); hover pulls
    // 15% toward the foreground. The ink is chosen per fill to stay AA.
    let merge_fill = |hover: bool| {
        if !merge_enabled {
            mix_alpha(t().muted_foreground, 35.0, 255)
        } else if hover {
            crate::theme_tokens::mix(t().foreground, green(), 15.0)
        } else {
            green()
        }
    };
    let merge_ink = |hover: bool| {
        readable_ink(
            merge_fill(hover),
            &[crate::view::brand::WHITE, crate::view::brand::BLACK],
        )
    };
    // One split button: the halves 1px apart, as the Commit button draws it.
    row()
        .size(Size::Fixed(merge_w + 1.0 + 28.0), Size::Fixed(28.0))
        .gap(HAIRLINE)
        .child(
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}pr.merge"),
                merge_label.clone(),
            )
            .rest(merge_fill(mhover))
            .build(
                row()
                    .size(Size::Fixed(merge_w), Size::Fixed(28.0))
                    .radius_corners([8.0, 0.0, 0.0, 8.0])
                    .center()
                    .child(
                        El::text(merge_label, FS_SMALL, merge_ink(mhover))
                            .medium()
                            .size(Size::Fixed(merge_w - 16.0), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| {
                    if merge_enabled {
                        s.confirm_forge_merge();
                    }
                },
            ),
        )
        .child(
            crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &format!("{key_prefix}pr.method"),
                    &tr_args(
                        "forge.pr.method",
                        &[("flag", Arg::Str(pr.merge_method.flag()))],
                    ),
                    icons::svg(AppIcon::ChevronDown),
                )
                .size(28.0)
                .icon_size(ICON_MD)
                .ink(merge_ink(chover))
                .fill(merge_fill(chover))
                .radius(crate::view::theme::RADIUS_NONE),
                move |s: &mut State| {
                    if merge_enabled {
                        s.cycle_forge_merge_method();
                    }
                },
            )
            .radius_corners([0.0, 8.0, 8.0, 0.0]),
        )
}
