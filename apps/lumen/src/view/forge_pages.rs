//! Forge pages: the Tasks list (GitHub/GitLab/Linear/Jira issues and pull requests) and the
//! pull/merge request page (description, comments, checks, merge with confirmation).

use crate::icons::{self, AppIcon};
use crate::state::PrTab;
use crate::state::i18n::Arg;
use crate::state::{AutoMerge, MergeButton, MergeTone, PrEditScope, PrLifecycle, ReviewKind};
use crate::theme_tokens::mix_alpha;
use crate::view::forge_checks::check_tone;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::fit_middle;
use crate::view::inspector::fit_path::text_width;
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::RADIUS_CARD;
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, accent, canvas, divider, edges,
    fg_text, green, muted, over, readable_ink, red, t, yellow,
};
use crate::view::theme::{FS_MD, ICON_LG, ICON_MD, ICON_SM, RADIUS_XS};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    blank, fixed_label_semibold, hairline, icon_button, is_hovered, loading_row, spacer,
};
use lumen_integrations::forge::MergeMethod;

pub(super) const LINE_H: f32 = 18.0;

pub(super) fn line(text: impl Into<String>, size: f32, color: Color, height: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(height))
}

pub(super) fn heading_row(key: &str, title: &str, width: f32) -> El {
    row()
        .key(key.to_owned())
        .heading(2)
        .label(title.to_owned())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(8.0)
        .child(fixed_label_semibold(title, FS_LABEL, fg_text(), 18.0))
}

pub(super) use crate::view::widgets::feedback::error_box;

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
    if key.ends_with("pr.merge") || key.ends_with("pr.method") {
        let detail = state.forge_pr().detail.as_ref()?;
        let decision = crate::state::merge_decision(detail);
        let tip = match decision.merge {
            MergeButton::Enabled => "ready",
            MergeButton::Warn(tip) | MergeButton::Disabled(tip) => tip,
        };
        return Some(tr(&format!("forge.pr.merge.tip.{tip}")));
    }
    if key.ends_with("pr.auto") {
        let detail = state.forge_pr().detail.as_ref()?;
        return Some(match crate::state::merge_decision(detail).auto {
            AutoMerge::Armed(_) => tr("forge.pr.auto_merge.tip_armed"),
            AutoMerge::Disabled(why) => tr(&format!("forge.pr.auto_merge.tip_{why}")),
            _ => tr("forge.pr.auto_merge.tip_enable"),
        });
    }
    let i = index("pr.check.").or_else(|| index("checks.item."))?;
    let name = if key.contains("pr.check.") {
        state.forge_pr().checks.get(i)?.name.clone()
    } else {
        state.forge_checks().items.get(i)?.name.clone()
    };
    Some(name)
}

// ---- Pull/merge request page ----

/// Bordered 28px action button of the PR header (`Refresh`, merge options).
pub(super) fn header_button(state: &State, label: &str, key: &str, icon: Option<AppIcon>) -> El {
    let hovered = is_hovered(state, key);
    let shown_w = text_width(label, 12.0, true).ceil() + 1.0;
    let icon_w = if icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let mut el = crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(row())
        .size(
            Size::Fixed(shown_w + icon_w + 16.0 + 2.0),
            Size::Fixed(28.0),
        )
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(t().input, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center);
    if let Some(icon) = icon {
        el = el.child(El::icon(icons::svg(icon), ICON_MD, fg_text()));
    }
    el.child(
        El::text(label, FS_SMALL, fg_text())
            .medium()
            .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
    )
}

/// 28px icon-only action button of the PR/issue header (copy link, open in browser).
fn header_icon_button(state: &State, label: &str, key: &str, icon: AppIcon) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .frame(row())
        .size(Size::Fixed(28.0), Size::Fixed(28.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(icons::svg(icon), ICON_MD, fg_text()))
}

/// A code-style chip for a branch name (`main`, `feature/x`): dark fill, hairline border.
fn branch_chip(text: &str) -> El {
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

fn tab_button(state: &State, tab: PrTab, label: &str, count: Option<usize>, icon: AppIcon) -> El {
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
        .gap(4.0)
        .padding(Edges::xy(6.0, 0.0))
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

pub(super) fn pr_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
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

    // Row 1 (44px): back, repository, number; Refresh on the right.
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
    let number_tail = ["\u{b7}  ", number.as_str()].concat();
    let repo_shown = fit_text(&repo, FS_BODY, (inner * 0.4).max(60.0), false);
    let mut top = row()
        .key(format!("{key_prefix}pr.title"))
        .heading(1)
        .label(title.clone())
        .size(Size::Fixed(main_w), Size::Fixed(44.0))
        .padding(edges(gutter - 6.0, 0.0, gutter, 0.0))
        .align(Align::Center)
        .gap(8.0)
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
    if pr.detail.is_some() && pr.kind == lumen_integrations::forge::TaskKind::Issue {
        let compact = main_w < 640.0;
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
        let compact = main_w < 640.0;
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
    if pr.is_busy() {
        top = top.child(line(tr("forge.pr.working"), FS_SMALL, muted(), 17.0));
    }
    top = top.child(
        header_button(
            state,
            &tr("forge.tasks.refresh"),
            &format!("{key_prefix}pr.refresh"),
            Some(AppIcon::Refresh),
        )
        .on_press(|s: &mut State| s.reload_forge_pr()),
    );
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

    let mut header = col().size(Size::Fixed(main_w), Size::Auto).child(top);
    let mut fixed_h = 44.0;
    // Row 2 (title, 18px semibold) and row 3 (state pill, author, base <- head), when loaded.
    if let Some(detail) = &pr.detail {
        let status = &detail.pr;
        let heading = if status.title.is_empty() {
            title.clone()
        } else {
            status.title.clone()
        };
        let shown = fit_text(&heading, 20.0, inner, true);
        header = header.child(
            row()
                .size(Size::Fixed(main_w), Size::Fixed(35.0))
                .padding(edges(gutter, 4.0, gutter, 0.0))
                .align(Align::Center)
                .child(fixed_label_semibold(&shown, 20.0, fg_text(), 28.0)),
        );
        let lowered = status.state.to_ascii_lowercase();
        let mut chars = lowered.chars();
        let state_text = match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
            None => String::new(),
        };
        let state_text = crate::state::i18n::tr_source(&state_text);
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
            .gap(10.0)
            .child(
                row()
                    .size(Size::Fixed(pill_w), Size::Fixed(20.0))
                    .fill(tone)
                    .radius(RADIUS_LG)
                    .center()
                    .child(
                        El::text(state_text.clone(), FS_SMALL, pill_ink)
                            .medium()
                            .size(Size::Fixed(pill_w - 16.0), Size::Fixed(16.0)),
                    ),
            )
            .child(
                row()
                    .size(Size::Fixed(16.0 + 6.0 + author_w), Size::Fixed(18.0))
                    .align(Align::Center)
                    .gap(6.0)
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
        header = header.child(meta);
        fixed_h += 35.0 + 34.0;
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
                .gap(6.0)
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
                            El::text(shown.clone(), FS_TINY, muted())
                                .size(Size::Fixed(w - 14.0), Size::Fixed(14.0)),
                        ),
                );
            }
            header = header.child(chip_row);
            fixed_h += 28.0;
        }
    }
    header = header.child(hairline(divider(), 1.0));
    fixed_h += 1.0;

    // Tabs (38px). Issues show only the conversation; checks and files are pull request tabs.
    let is_pr = pr.kind == lumen_integrations::forge::TaskKind::PullRequest;
    if let Some(detail) = &pr.detail {
        let mut tabs = row()
            .key(format!("{key_prefix}pr.tabs"))
            .role("tablist")
            .label(tr("tab.pull_request"))
            .size(Size::Fixed(main_w), Size::Fixed(38.0))
            .padding(edges(gutter - 8.0, 0.0, gutter, 0.0))
            .gap(4.0)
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
        header = header.child(tabs).child(hairline(divider(), 1.0));
        fixed_h += 39.0;
        // Tracker issues (Linear, Jira): the statuses the issue can move to.
        if !pr.source.is_empty() && !pr.moves.is_empty() {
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
                .gap(8.0);
            let lead = tr("git.forge.pr.move_to");
            let lead_w = text_width(&lead, FS_BODY, false).ceil() + 1.0;
            bar = bar.child(
                El::text(lead, FS_BODY, muted()).size(Size::Fixed(lead_w), Size::Fixed(20.0)),
            );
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
                button = crate::view::widgets::press::gate(
                    button,
                    !pr.is_busy(),
                    move |s: &mut State| s.forge_tracker_move(index),
                );
                bar = bar.child(button);
            }
            header = header.child(bar).child(hairline(divider(), 1.0));
            fixed_h += 45.0;
        }
        // Merge bar (44px, darker band): status dot and text, merge split button.
        if is_pr {
            let status = &detail.pr;
            let decision = crate::state::merge_decision(detail);
            let dot_color = match decision.tone {
                MergeTone::Green => green(),
                MergeTone::Yellow => yellow(),
                MergeTone::Red => red(),
                MergeTone::Gray => muted(),
                MergeTone::Purple => t().callout_important,
            };
            let status_text = tr(&format!("forge.pr.merge.status.{}", decision.status));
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
                .gap(8.0)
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
                // Left of the spacer: ready, update branch, close/reopen while the bar has room.
                let mut room = main_w
                    - gutter * 2.0
                    - 8.0
                    - text_width(&status_text, FS_BODY, false).ceil()
                    - 320.0;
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
            }
            bar = bar.child(spacer());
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
            if confirm {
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
            // One split button: the halves 1px apart, as the Commit button draws it.
            let split = row()
                .size(Size::Fixed(merge_w + 1.0 + 28.0), Size::Fixed(28.0))
                .gap(1.0)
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
                                El::text(merge_label.clone(), FS_SMALL, merge_ink(mhover))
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
                );
            bar = bar.child(split);
            header = header.child(bar).child(hairline(divider(), 1.0));
            fixed_h += 45.0;
        }
    }

    // Scrolling body: the active tab.
    let body_h = (height - fixed_h).max(80.0);
    let mut page = col()
        .size(Size::Fixed(inner), Size::Fixed(body_h))
        .padding(edges(0.0, 16.0, 0.0, 16.0))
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

fn pr_detail_sections(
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
        return super::forge_pr_files::files_tab(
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
            let (box_el, _) = error_box(std::slice::from_ref(error), width);
            page = page.child(box_el);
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
        page = super::forge_pr_files::threads_section(state, page, width, key_prefix);
    }
    page
}

/// Left conversation column: description card, comments list and the comment composer.
fn conversation_left(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    let mut column = col()
        .key(format!("{key_prefix}pr.conversation_left"))
        .size(Size::Fixed(width), Size::Auto)
        .gap(16.0);
    let mut total_h = 0.0_f32;
    let mut parts = 0.0_f32;

    // Description card: card surface, header row (44px with its 28px edit affordance), body `p-4`.
    let author = if detail.author.is_empty() {
        tr("forge.pr.unknown_author")
    } else {
        detail.author.clone()
    };
    let body_lines = if detail.body.trim().is_empty() {
        vec![tr("forge.tasks.no_description")]
    } else {
        wrap_to_width(detail.body.trim(), 14.0, (width - 34.0).max(80.0), false)
    };
    let desc_body_h = body_lines.len().max(1) as f32 * 23.0 + 32.0;
    let body_reactions = super::forge_pr_edit::reaction_bar(
        state,
        crate::state::ReactSpot::Body,
        &state.forge_pr().body_reactions,
        state.forge_pr_react_supported(),
        (width - 34.0).max(60.0),
        key_prefix,
    );
    let react_h = body_reactions.as_ref().map_or(0.0, |(_, h)| h + 12.0);
    let desc_h = 2.0 + 44.0 + 1.0 + desc_body_h + react_h;
    let desc_edit =
        super::forge_pr_edit::edit_pencil(state, PrEditScope::Description, key_prefix, 28.0);
    let mut desc = col()
        .key(format!("{key_prefix}pr.description_card"))
        .size(Size::Fixed(width), Size::Fixed(desc_h))
        .fill(t().card)
        .border(divider(), 1.0)
        .radius(RADIUS_LG)
        .clip()
        .child(
            row()
                .size(Size::Fixed(width - 2.0), Size::Fixed(44.0))
                .padding(Edges::xy(12.0, 8.0))
                .gap(8.0)
                .align(Align::Center)
                .child({
                    let w = text_width(&author, FS_SMALL, true).ceil() + 2.0;
                    El::text(author, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(w), Size::Fixed(16.0))
                })
                .child(spacer())
                .then_if(desc_edit.is_some(), |el| match desc_edit {
                    Some(pencil) => el.child(pencil),
                    None => el,
                }),
        )
        .child(
            col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child({
            let mut body_col = col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(desc_body_h))
                .padding(Edges::xy(16.0, 16.0))
                .gap(0.0);
            for text in body_lines {
                body_col = body_col.child(
                    El::text(text, FS_MD, fg_text()).size(Size::Grow(1.0), Size::Fixed(23.0)),
                );
            }
            body_col
        })
        .then_if(body_reactions.is_some(), |el| match body_reactions {
            Some((bar, bar_h)) => el.child(
                row()
                    .size(Size::Fixed(width - 2.0), Size::Fixed(bar_h + 12.0))
                    .padding(edges(16.0, 0.0, 16.0, 12.0))
                    .child(bar),
            ),
            None => el,
        });
    desc = desc.size(Size::Fixed(width), Size::Fixed(desc_h));
    let (desc, desc_h) = match super::forge_pr_edit::description_editor(state, width, key_prefix) {
        Some(editor) => editor,
        None => (desc, desc_h),
    };
    column = column.child(desc);
    total_h += desc_h;
    parts += 1.0;

    // Comments heading + list / empty state.
    let comments_label = tr("git.forge.pr.comments");
    let comments_w = text_width(&comments_label, FS_BODY, true).ceil() + 2.0;
    let heading = row()
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            ICON_MD,
            muted(),
        ))
        .child(
            El::text(comments_label, FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(comments_w), Size::Fixed(18.0)),
        );
    column = column.child(heading);
    total_h += 24.0;
    parts += 1.0;
    if detail.comments.is_empty() {
        column = column.child(
            row()
                .key(format!("{key_prefix}pr.comments_empty"))
                .size(Size::Fixed(width), Size::Fixed(70.0))
                .border(divider(), 1.0)
                .radius(RADIUS_LG)
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("git.forge.pr.no_comments"), FS_BODY, muted())
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                ),
        );
        total_h += 70.0;
        parts += 1.0;
    } else {
        let mut list = col()
            .key(format!("{key_prefix}pr.comments"))
            .role("list")
            .label(tr_args(
                "forge.pr.comments_heading",
                &[("n", Arg::Usize(detail.comments.len()))],
            ))
            .gap(8.0);
        for (index, comment) in detail.comments.iter().enumerate() {
            list = list.child(comment_block(state, comment, index, width, key_prefix));
        }
        let list_h: f32 = list
            .children
            .iter()
            .filter_map(|c| match c.style.height {
                Size::Fixed(h) => Some(h),
                _ => None,
            })
            .sum::<f32>()
            + list.children.len().saturating_sub(1) as f32 * 8.0;
        column = column.child(list.size(Size::Fixed(width), Size::Fixed(list_h)));
        total_h += list_h;
        parts += 1.0;
    }

    // Comment composer card (placeholder + send affordance).
    column = column.child(
        row()
            .key(format!("{key_prefix}pr.composer"))
            .size(Size::Fixed(width), Size::Fixed(80.0))
            .fill(t().card)
            .border(t().input, 1.0)
            .radius(RADIUS_LG)
            .padding(Edges::xy(12.0, 10.0))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(58.0))
                    .child(
                        El::text(tr("git.forge.pr.add_comment"), FS_BODY, muted())
                            .fit_content()
                            .height(Size::Fixed(18.0)),
                    )
                    .child(spacer())
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(24.0))
                            .justify(Justify::End)
                            .child(
                                crate::view::widgets::press::Pressable::new(
                                    format!("{key_prefix}pr.send"),
                                    tr("git.forge.pr.send_comment"),
                                )
                                .frame(row())
                                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                                .fill(t().secondary)
                                .radius(RADIUS_MD)
                                .center()
                                .child(El::icon(
                                    icons::svg(AppIcon::ArrowRight),
                                    ICON_SM,
                                    muted(),
                                )),
                            ),
                    ),
            ),
    );

    total_h += 80.0;
    parts += 1.0;
    let h = total_h + (parts - 1.0).max(0.0) * 16.0;
    column = column.size(Size::Fixed(width), Size::Fixed(h));
    (column, h)
}

/// Right conversation column: Assignees, Reviewers and the Checks card.
fn conversation_right(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    let mut column = col()
        .key(format!("{key_prefix}pr.conversation_right"))
        .size(Size::Fixed(width), Size::Auto)
        .gap(20.0);
    let mut heights: Vec<f32> = Vec::new();

    // Assignees.
    let assignees_editor =
        super::forge_pr_edit::list_editor(state, PrEditScope::Assignees, width, key_prefix);
    let mut assignees = col().size(Size::Fixed(width), Size::Auto).gap(6.0);
    assignees = assignees.child(section_heading(
        &format!("{key_prefix}pr.assignees_heading"),
        &tr("git.forge.pr.assignees"),
        width,
        super::forge_pr_edit::edit_pencil(state, PrEditScope::Assignees, key_prefix, 20.0),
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
            .gap(6.0);
        for (index, assignee) in detail.assignees.iter().enumerate() {
            list = list.child(avatar_row(
                &format!("{key_prefix}pr.assignee.{index}"),
                assignee,
            ));
        }
        assignees = assignees.child(list);
    }
    let assignees_h = if let Some(editor_h) = assignees_editor_h {
        20.0 + 6.0 + editor_h
    } else if detail.assignees.is_empty() {
        20.0 + 6.0 + 20.0
    } else {
        20.0 + 6.0
            + detail.assignees.len() as f32 * 24.0
            + detail.assignees.len().saturating_sub(1) as f32 * 6.0
    };
    column = column.child(assignees.size(Size::Fixed(width), Size::Fixed(assignees_h)));
    heights.push(assignees_h);

    // Reviewers (pull requests only).
    let reviewers_editor =
        super::forge_pr_edit::list_editor(state, PrEditScope::Reviewers, width, key_prefix);
    let mut reviewers = col().size(Size::Fixed(width), Size::Auto).gap(6.0);
    reviewers = reviewers.child(section_heading(
        &format!("{key_prefix}pr.reviewers_heading"),
        &tr("forge.pr.reviewers.heading"),
        width,
        super::forge_pr_edit::edit_pencil(state, PrEditScope::Reviewers, key_prefix, 20.0),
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
            .gap(6.0);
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
        20.0 + 6.0 + editor_h
    } else if detail.reviewers.is_empty() {
        20.0 + 6.0 + 20.0
    } else {
        20.0 + 6.0
            + detail.reviewers.len() as f32 * 24.0
            + detail.reviewers.len().saturating_sub(1) as f32 * 6.0
    };
    if state.forge_pr().kind == lumen_integrations::forge::TaskKind::PullRequest {
        column = column.child(reviewers.size(Size::Fixed(width), Size::Fixed(reviewers_h)));
        heights.push(reviewers_h);
    }

    // Labels.
    let labels_editor =
        super::forge_pr_edit::list_editor(state, PrEditScope::Labels, width, key_prefix);
    let mut labels = col().size(Size::Fixed(width), Size::Auto).gap(6.0);
    labels = labels.child(section_heading(
        &format!("{key_prefix}pr.labels_heading"),
        &tr("git.forge.pr.labels"),
        width,
        super::forge_pr_edit::edit_pencil(state, PrEditScope::Labels, key_prefix, 20.0),
    ));
    let label_rows = labels_wrap(&detail.labels, width);
    let labels_h = if let Some((editor, editor_h)) = labels_editor {
        labels = labels.child(editor);
        20.0 + 6.0 + editor_h
    } else if detail.labels.is_empty() {
        labels = labels.child(
            El::text(tr("git.forge.pr.no_labels"), FS_BODY, muted())
                .fit_content()
                .height(Size::Fixed(20.0)),
        );
        20.0 + 6.0 + 20.0
    } else {
        let rows = label_rows.len() as f32;
        let mut list = col()
            .key(format!("{key_prefix}pr.labels"))
            .role("list")
            .label(tr("git.forge.pr.labels"))
            .gap(6.0);
        for (index, names) in label_rows.iter().enumerate() {
            let mut line_el = row().size(Size::Fixed(width), Size::Fixed(22.0)).gap(6.0);
            for (offset, name) in names.iter().enumerate() {
                let shown = fit_text(name, FS_TINY, width - 14.0, false);
                let w = text_width(&shown, FS_TINY, false).ceil() + 15.0;
                line_el = line_el.child(
                    row()
                        .key(format!("{key_prefix}pr.label.{}", index * 1000 + offset))
                        .role("listitem")
                        .label(name.clone())
                        .size(Size::Fixed(w), Size::Fixed(22.0))
                        .fill(over(t().input, canvas()))
                        .border(divider(), 1.0)
                        .radius(RADIUS_CARD)
                        .center()
                        .child(
                            El::text(shown, FS_TINY, fg_text())
                                .size(Size::Fixed(w - 14.0), Size::Fixed(16.0)),
                        ),
                );
            }
            list = list.child(line_el);
        }
        labels = labels.child(list);
        20.0 + 6.0 + rows * 22.0 + (rows - 1.0).max(0.0) * 6.0
    };
    column = column.child(labels.size(Size::Fixed(width), Size::Fixed(labels_h)));
    heights.push(labels_h);

    // Checks card.
    let card_w = width;
    let header_h = 54.0;
    let row_h = 32.0;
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
        (12.0 + 12.0 + 4.0 + text_width(&rerun_label, FS_TINY, true).ceil() + 12.0).ceil()
    };
    let rerun_gap = if can_rerun { 10.0 } else { 0.0 };
    let header_col_w =
        (card_w - 2.0 - 24.0 - 16.0 - 10.0 - 24.0 - 10.0 - rerun_w - rerun_gap).max(40.0);
    let summary_shown = fit_text(&summary_label, FS_TINY, header_col_w, false);
    let mut card = col()
        .key(format!("{key_prefix}pr.checks_card"))
        .role("list")
        .label(tr("forge.checks.checks"))
        .size(Size::Fixed(card_w), Size::Fixed(checks_h))
        .fill(t().card)
        .border(divider(), 1.0)
        .radius(RADIUS_LG)
        .clip()
        .child(
            row()
                .size(Size::Fixed(card_w - 2.0), Size::Fixed(header_h))
                .padding(Edges::xy(12.0, 10.0))
                .gap(10.0)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::CircleCheck),
                    ICON_LG,
                    summary_color,
                ))
                .child(
                    col()
                        .size(Size::Grow(1.0), Size::Fixed(34.0))
                        .gap(0.0)
                        .child({
                            let title = tr("forge.checks.checks");
                            let w = text_width(&title, FS_BODY, true).ceil() + 2.0;
                            El::text(title, FS_BODY, fg_text())
                                .semibold()
                                .size(Size::Fixed(w), Size::Fixed(18.0))
                        })
                        .child(
                            El::text(summary_shown, FS_TINY, muted())
                                .size(Size::Fixed(header_col_w), Size::Fixed(16.0)),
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
                            .size(Size::Fixed(rerun_w), Size::Fixed(24.0))
                            .border(t().input, 1.0)
                            .radius(RADIUS_MD)
                            .gap(4.0)
                            .align(Align::Center)
                            .padding(Edges::xy(6.0, 0.0))
                            .child(El::icon(icons::svg(AppIcon::Refresh), ICON_SM, fg_text())),
                        |s: &mut State| s.forge_pr_lifecycle(PrLifecycle::RerunChecks),
                    );
                    if !rerun_icon_only {
                        let lw = text_width(&rerun_label, FS_TINY, true).ceil() + 2.0;
                        rerun = rerun.child(
                            El::text(rerun_label.clone(), FS_TINY, fg_text())
                                .medium()
                                .size(Size::Fixed(lw), Size::Fixed(16.0)),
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
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("forge.checks.none"), FS_SMALL, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
    } else {
        for (index, check) in checks.iter().enumerate() {
            let tone = check_tone(check);
            let label = tone.label();
            let label_w = text_width(&label, FS_TINY, false).ceil() + 2.0;
            let name_budget = (card_w - 2.0 - 24.0 - 14.0 - 12.0 - label_w - 24.0).max(24.0);
            let shown_name = fit_middle(&check.name, FS_BODY, name_budget, true);
            let name_w = text_width(&shown_name, FS_BODY, true).ceil() + 2.0;
            card = card.child(
                row()
                    .key(format!("{key_prefix}pr.side_check.{index}"))
                    .role("listitem")
                    .focusable(true)
                    .label(tr_args(
                        "forge.comment_meta",
                        &[
                            ("author", Arg::Str(&check.name)),
                            ("created_at", Arg::Str(&label)),
                        ],
                    ))
                    .size(Size::Fixed(card_w - 2.0), Size::Fixed(row_h))
                    .padding(Edges::xy(12.0, 0.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .on_press(|s: &mut State| s.set_forge_pr_tab(PrTab::Checks))
                    .hover_wash(state)
                    .child(El::icon(icons::svg(tone.icon()), ICON_MD, tone.color()))
                    .child(
                        El::text(shown_name, FS_BODY, fg_text())
                            .medium()
                            .size(Size::Fixed(name_w), Size::Fixed(18.0)),
                    )
                    .child(spacer())
                    .child(
                        El::text(label, FS_TINY, muted())
                            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                    )
                    .child(El::icon(
                        icons::svg(AppIcon::ChevronRight),
                        ICON_SM,
                        muted(),
                    )),
            );
        }
    }
    column = column.child(card);
    heights.push(checks_h);
    let h = heights.iter().sum::<f32>() + (heights.len().saturating_sub(1)) as f32 * 20.0;
    column = column.size(Size::Fixed(width), Size::Fixed(h));
    (column, h)
}

/// Label names laid out in rows of chips that fit `width`.
fn labels_wrap(labels: &[String], width: f32) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut used = 0.0_f32;
    for name in labels {
        let shown = fit_text(name, FS_TINY, (width - 14.0).max(20.0), false);
        let w = text_width(&shown, FS_TINY, false).ceil() + 15.0;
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
fn section_heading(key: &str, label: &str, width: f32, edit: Option<El>) -> El {
    let upper = label.to_uppercase();
    let upper_w = text_width(&upper, FS_TINY, true).ceil() + 2.0;
    row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(20.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            El::text(upper, FS_TINY, muted())
                .semibold()
                .size(Size::Fixed(upper_w), Size::Fixed(16.0)),
        )
        .child(spacer())
        .then_if(edit.is_some(), |el| match edit {
            Some(pencil) => el.child(pencil),
            None => el,
        })
}

/// 24px avatar + login row for assignees.
fn avatar_row(key: &str, name: &str) -> El {
    row()
        .key(key.to_owned())
        .role("listitem")
        .size(Size::Fixed(1.0), Size::Fixed(24.0))
        .gap(8.0)
        .align(Align::Center)
        .child(crate::view::widgets::blob::blob_avatar(name, name, 24.0))
        .child({
            let w = text_width(name, FS_BODY, true).ceil() + 2.0;
            El::text(name, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(w), Size::Fixed(18.0))
        })
}

fn avatar_row_with_state(key: &str, name: &str, word: &str, tone: Color, width: f32) -> El {
    let word_w = text_width(word, FS_SMALL, false).ceil() + 2.0;
    let name_w = (width - 24.0 - 24.0 - word_w).max(20.0);
    row()
        .key(key.to_owned())
        .role("listitem")
        .label(tr_args(
            "forge.comment_meta",
            &[("author", Arg::Str(name)), ("created_at", Arg::Str(word))],
        ))
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .gap(8.0)
        .align(Align::Center)
        .child(crate::view::widgets::blob::blob_avatar(name, name, 24.0))
        .child(
            El::text(fit_text(name, FS_BODY, name_w, true), FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(name_w), Size::Fixed(18.0)),
        )
        .child(spacer())
        .child(
            El::text(word.to_owned(), FS_SMALL, tone).size(Size::Fixed(word_w), Size::Fixed(16.0)),
        )
}

fn checks_card_summary(checks: &[lumen_integrations::forge::CheckItem]) -> (String, Color) {
    let mut failing = 0usize;
    let mut running = 0usize;
    for check in checks {
        let tone = check_tone(check);
        match tone {
            crate::view::forge_checks::CheckTone::Passed => {}
            crate::view::forge_checks::CheckTone::Failed => failing += 1,
            _ => running += 1,
        }
    }
    if failing > 0 {
        (tr("git.forge.pr.checks_failing"), red())
    } else if running > 0 {
        (tr("git.forge.pr.checks_running"), yellow())
    } else {
        (tr("git.forge.pr.checks_passing"), green())
    }
}
fn check_row(
    state: &State,
    index: usize,
    check: &lumen_integrations::forge::CheckItem,
    width: f32,
    key_prefix: &str,
) -> El {
    let tone = check_tone(check);
    let label = tone.label();
    let label_w = text_width(&label, FS_TINY, false).ceil();
    let failed = tone == crate::view::forge_checks::CheckTone::Failed;
    let fix_w = if failed { 24.0 } else { 0.0 };
    let name_w = (width - 12.0 - 14.0 - 8.0 - 8.0 - label_w - fix_w).max(60.0);
    let mut item = row()
        .key(format!("{key_prefix}pr.check.{index}"))
        .role("listitem")
        .label(format!("{} · {}", check.name, label))
        .size(Size::Fixed(width), Size::Fixed(36.0))
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(tone.icon()), ICON_MD, tone.color()))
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
        .child(line(label, FS_TINY, tone.color(), 16.0));
    if failed {
        item = item.child(
            icon_button(
                state,
                AppIcon::Sparkles,
                &format!("{key_prefix}pr.check.fix.{index}"),
                &tr("review_loop.check.fix"),
                13.0,
                muted(),
            )
            .on_press(move |s: &mut State| s.ask_agent_about_pr_check(index)),
        );
    }
    item
}

/// `2026-12-18T09:12:00Z` as `2026-12-18 09:12`; any other text stays as it came.
pub(super) fn short_stamp(raw: &str) -> String {
    match raw.get(..16) {
        Some(head) if raw.as_bytes().get(10) == Some(&b'T') => head.replace('T', " "),
        _ => raw.to_owned(),
    }
}

fn comment_block(
    state: &State,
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
    let lines = wrap_to_width(&comment.body, 14.0, (width - 34.0).max(80.0), false);
    let body_h = lines.len().max(1) as f32 * 23.0 + 32.0;
    let reactions = super::forge_pr_edit::reaction_bar(
        state,
        crate::state::ReactSpot::Comment(index),
        &comment.reactions,
        state.forge_pr_react_supported() && !comment.url.is_empty(),
        (width - 34.0).max(60.0),
        key_prefix,
    );
    let react_h = reactions.as_ref().map_or(0.0, |(_, h)| h + 12.0);
    let total_h = 2.0 + 44.0 + 1.0 + body_h + react_h;
    let mut card = col()
        .key(format!("{key_prefix}pr.comment.{index}"))
        .role("listitem")
        .label(meta.clone())
        .size(Size::Fixed(width), Size::Fixed(total_h))
        .fill(t().card)
        .border(divider(), 1.0)
        .radius(RADIUS_LG)
        .clip()
        .child(
            row()
                .size(Size::Fixed(width - 2.0), Size::Fixed(44.0))
                .padding(Edges::xy(16.0, 8.0))
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(&meta, FS_SMALL, width - 34.0, true),
                        FS_SMALL,
                        muted(),
                    )
                    .fit_content()
                    .height(Size::Fixed(16.0)),
                ),
        )
        .child(
            col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child({
            let mut body = col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(body_h))
                .padding(Edges::xy(16.0, 16.0))
                .gap(0.0);
            for text in lines {
                body = body.child(
                    El::text(text, FS_MD, fg_text()).size(Size::Grow(1.0), Size::Fixed(23.0)),
                );
            }
            body
        });
    if let Some((bar, bar_h)) = reactions {
        card = card.child(
            row()
                .key(format!("{key_prefix}pr.comment_reactions.{index}"))
                .size(Size::Fixed(width - 2.0), Size::Fixed(bar_h + 12.0))
                .padding(edges(16.0, 0.0, 16.0, 12.0))
                .child(bar),
        );
    }
    card
}
