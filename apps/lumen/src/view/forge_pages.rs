//! Forge pages: the Tasks list (GitHub/GitLab/Linear/Jira issues and pull requests) and the
//! pull/merge request page (description, comments, checks, merge with confirmation).

use crate::icons::{self, AppIcon};
use crate::state::PrTab;
use crate::state::i18n::Arg;
use crate::state::{AutoMerge, MergeButton, MergeTone, ReviewKind};
use crate::theme_tokens::mix_alpha;
use crate::view::forge_checks::check_tone;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::fit_middle;
use crate::view::inspector::fit_path::text_width;
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, accent, canvas, divider, edges, fg_text,
    green, muted, over, red, yellow,
};
use crate::view::widgets::{
    blank, fixed_label_semibold, hairline, is_hovered, loading_row, spacer,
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

pub(super) fn error_box(lines: &[String], width: f32) -> (El, f32) {
    let inner = (width - 24.0).max(40.0);
    let mut wrapped: Vec<String> = Vec::new();
    for text in lines {
        wrapped.extend(wrap_to_width(text, FS_SMALL, inner, false));
    }
    let h = wrapped.len().max(1) as f32 * LINE_H + 16.0;
    let mut box_col = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .fill(mix_alpha(t().destructive, 10.0, 255))
        .border(mix_alpha(t().destructive, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 8.0));
    for text in wrapped {
        box_col = box_col.child(line(text, FS_SMALL, red(), LINE_H));
    }
    (box_col, h)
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
    let mut el = row()
        .button(key.to_owned(), label.to_owned())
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
        el = el.child(El::icon(icons::svg(icon), 14.0, fg_text()));
    }
    el.child(
        El::text(label, 12.0, fg_text())
            .medium()
            .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
    )
}

/// 28px icon-only action button of the PR/issue header (copy link, open in browser).
fn header_icon_button(state: &State, label: &str, key: &str, icon: AppIcon) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key.to_owned(), label.to_owned())
        .size(Size::Fixed(28.0), Size::Fixed(28.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(icons::svg(icon), 14.0, fg_text()))
}

/// A code-style chip for a branch name (`main`, `feature/x`): dark fill, hairline border.
fn branch_chip(text: &str) -> El {
    let w = crate::view::text::mono_width(text, 12.0).ceil() + 12.0 + 2.0;
    row()
        .size(Size::Fixed(w), Size::Fixed(24.0))
        .fill(if t().dark {
            Color::rgba(0, 0, 0, 102)
        } else {
            Color::rgba(0, 0, 0, 10)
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
        8.0 + 14.0 + 6.0 + label_w + if badge.is_some() { 6.0 + badge_w } else { 0.0 } + 8.0;
    let mut content = row()
        .size(Size::Fixed(inner_w), Size::Fixed(35.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(8.0, 0.0))
        .child(El::icon(icons::svg(icon), 14.0, color))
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
                .radius(9.0)
                .center()
                .child(El::text(badge.clone(), 11.0, muted()).medium().size(
                    Size::Fixed(text_width(&badge, 11.0, true).ceil() + 1.0),
                    Size::Fixed(16.0),
                )),
        );
    }
    col()
        .button(key.to_owned(), label.to_owned())
        .role("tab")
        .checked(active)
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
        )
        .on_press(move |s: &mut State| s.set_forge_pr_tab(tab))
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
    let number = pr
        .detail
        .as_ref()
        .map_or_else(|| pr.selector.clone(), |d| format!("#{}", d.pr.number));

    // Row 1 (44px): back, repository, number; Refresh on the right.
    let back = {
        let key = format!("{key_prefix}pr.back");
        let hovered = is_hovered(state, &key);
        row()
            .button(key, tr("forge.pr.back"))
            .size(Size::Fixed(28.0), Size::Fixed(28.0))
            .fill(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD)
            .center()
            .on_press(|s: &mut State| s.open_tasks())
            .child(El::icon(icons::svg(AppIcon::ChevronLeft), 16.0, muted()))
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
        let tone = if lowered.contains("merge") {
            Color::rgb(0x82, 0x50, 0xdf)
        } else if lowered.contains("clos") || lowered.contains("cancel") {
            Color::rgb(0xdc, 0x26, 0x26)
        } else {
            Color::rgb(0x05, 0x96, 0x69)
        };
        let pill_w = text_width(&state_text, 12.0, true).ceil() + 17.0;
        let author = if detail.author.is_empty() {
            tr("forge.pr.unknown_author")
        } else {
            detail.author.clone()
        };
        let initials: String = author.chars().take(2).collect::<String>().to_uppercase();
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
                    .radius(10.0)
                    .center()
                    .child(
                        El::text(state_text.clone(), 12.0, Color::rgb(255, 255, 255))
                            .medium()
                            .size(Size::Fixed(pill_w - 16.0), Size::Fixed(16.0)),
                    ),
            )
            .child(
                row()
                    .size(Size::Fixed(16.0 + 6.0 + author_w), Size::Fixed(18.0))
                    .align(Align::Center)
                    .gap(6.0)
                    .child(
                        row()
                            .size(Size::Fixed(16.0), Size::Fixed(16.0))
                            .fill(over(t().input, canvas()))
                            .radius(8.0)
                            .center()
                            .child(El::text(initials.clone(), 10.0, muted()).semibold().size(
                                Size::Fixed(text_width(&initials, 10.0, true).ceil() + 1.0),
                                Size::Fixed(14.0),
                            )),
                    )
                    .child(
                        El::text(author.clone(), 12.0, fg_text())
                            .medium()
                            .size(Size::Fixed(author_w), Size::Fixed(16.0)),
                    ),
            )
            .child(branch_chip(&fit_middle(
                &status.base_ref,
                12.0,
                (inner * 0.2).max(40.0),
                false,
            )))
            .child(El::icon(icons::svg(AppIcon::ArrowLeft), 14.0, muted()))
            .child(branch_chip(&head_shown));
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
                        .radius(10.0)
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
        // Merge bar (44px, darker band): status dot and text, merge split button.
        if is_pr {
            let status = &detail.pr;
            let decision = crate::state::merge_decision(detail);
            let dot_color = match decision.tone {
                MergeTone::Green => green(),
                MergeTone::Yellow => yellow(),
                MergeTone::Red => red(),
                MergeTone::Gray => muted(),
                MergeTone::Purple => Color::rgb(0x82, 0x50, 0xdf),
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
            // Reference merge button: green-600, green-700 on hover.
            let merge_fill = |hover: bool| {
                if !merge_enabled {
                    mix_alpha(t().muted_foreground, 35.0, 255)
                } else if hover {
                    Color::rgb(0x15, 0x80, 0x3d)
                } else {
                    Color::rgb(0x16, 0xa3, 0x4a)
                }
            };
            let mut bar = row()
                .key(format!("{key_prefix}pr.actions"))
                .size(Size::Fixed(main_w), Size::Fixed(44.0))
                .fill(if t().dark {
                    Color::rgba(0, 0, 0, 77)
                } else {
                    Color::rgba(0, 0, 0, 8)
                })
                .padding(Edges::xy(gutter, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .child(
                    row()
                        .size(Size::Fixed(8.0), Size::Fixed(8.0))
                        .fill(dot_color)
                        .radius(4.0),
                )
                .child(El::text(status_text.clone(), FS_BODY, fg_text()).size(
                    Size::Fixed(text_width(&status_text, FS_BODY, false).ceil() + 1.0),
                    Size::Fixed(20.0),
                ))
                .child(spacer());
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
                    if enabled {
                        button = button.on_press(|s: &mut State| s.pr_toggle_auto_merge());
                    }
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
            bar = bar
                .child(
                    row()
                        .button(format!("{key_prefix}pr.merge"), merge_label.clone())
                        .size(Size::Fixed(merge_w), Size::Fixed(28.0))
                        .fill(merge_fill(mhover))
                        .radius_corners([8.0, 0.0, 0.0, 8.0])
                        .center()
                        .on_press(move |s: &mut State| {
                            if merge_enabled {
                                s.confirm_forge_merge();
                            }
                        })
                        .child(
                            El::text(merge_label.clone(), 12.0, Color::rgb(255, 255, 255))
                                .medium()
                                .size(Size::Fixed(merge_w - 16.0), Size::Fixed(16.0)),
                        ),
                )
                .child(
                    row()
                        .button(
                            format!("{key_prefix}pr.method"),
                            tr_args(
                                "forge.pr.method",
                                &[("flag", Arg::Str(pr.merge_method.flag()))],
                            ),
                        )
                        .size(Size::Fixed(28.0), Size::Fixed(28.0))
                        .fill(merge_fill(chover))
                        .radius_corners([0.0, 8.0, 8.0, 0.0])
                        .center()
                        .on_press(move |s: &mut State| {
                            if merge_enabled {
                                s.cycle_forge_merge_method();
                            }
                        })
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronDown),
                            14.0,
                            Color::rgb(255, 255, 255),
                        )),
                );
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
                list = list.child(check_row(index, check, width, key_prefix));
            }
            page = page.child(list);
        }
        return page;
    }
    page = reviewers_section(state, page, detail, width, key_prefix);
    page = page.child(heading_row(
        &format!("{key_prefix}pr.desc_heading"),
        &tr("forge.pr.description"),
        width,
    ));
    let (body_el, _) = paragraph(&detail.body, width, fg_text());
    page = page.child(body_el);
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
        page = page.child(line(tr("forge.pr.no_comments"), FS_SMALL, muted(), 20.0));
    } else {
        let mut list = col()
            .key(format!("{key_prefix}pr.comments"))
            .role("list")
            .label(tr_args(
                "forge.pr.comments_heading",
                &[("n", Arg::Usize(detail.comments.len()))],
            ))
            .gap(0.0);
        let mut list_h = 0.0_f32;
        for (index, comment) in detail.comments.iter().enumerate() {
            let block = comment_block(comment, index, width, key_prefix);
            if let Size::Fixed(h) = block.style.height {
                list_h += h;
            }
            list = list.child(block);
        }
        page = page.child(list.size(Size::Fixed(width), Size::Fixed(list_h)));
    }
    if pr.kind == lumen_integrations::forge::TaskKind::PullRequest {
        page = page.child(blank(8.0));
        page = super::forge_pr_files::threads_section(state, page, width, key_prefix);
    }
    page
}

/// Requested and past reviewers with the state of their review.
fn reviewers_section(
    state: &State,
    mut page: El,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> El {
    if state.forge_pr().kind != lumen_integrations::forge::TaskKind::PullRequest {
        return page;
    }
    page = page.child(heading_row(
        &format!("{key_prefix}pr.reviewers_heading"),
        &tr("forge.pr.reviewers.heading"),
        width,
    ));
    if detail.reviewers.is_empty() {
        return page
            .child(line(tr("forge.pr.reviewers.none"), FS_SMALL, muted(), 20.0))
            .child(blank(8.0));
    }
    let mut list = col()
        .key(format!("{key_prefix}pr.reviewers"))
        .role("list")
        .label(tr("forge.pr.reviewers.heading"))
        .gap(0.0);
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
        list = list.child(
            row()
                .key(format!("{key_prefix}pr.reviewer.{index}"))
                .role("listitem")
                .label(tr_args(
                    "forge.comment_meta",
                    &[
                        ("author", Arg::Str(&reviewer.name)),
                        ("created_at", Arg::Str(&word)),
                    ],
                ))
                .size(Size::Fixed(width), Size::Fixed(26.0))
                .padding(Edges::xy(6.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(8.0), Size::Fixed(8.0))
                        .fill(tone)
                        .radius(4.0),
                )
                .child({
                    let initials: String = reviewer
                        .name
                        .chars()
                        .take(2)
                        .collect::<String>()
                        .to_uppercase();
                    let initials_w = text_width(&initials, 9.0, true).ceil() + 1.0;
                    row()
                        .size(Size::Fixed(16.0), Size::Fixed(16.0))
                        .fill(over(t().input, canvas()))
                        .radius(8.0)
                        .center()
                        .child(
                            El::text(initials, 9.0, muted()).semibold().size(
                                Size::Fixed(initials_w),
                                Size::Fixed(12.0),
                            ),
                        )
                })
                .child(line(
                    fit_text(&reviewer.name, FS_SMALL, width * 0.5, true),
                    FS_SMALL,
                    fg_text(),
                    16.0,
                ))
                .child(spacer())
                .child(super::widgets::fixed_label(&word, FS_TINY, tone, 16.0)),
        );
    }
    let h = detail.reviewers.len() as f32 * 26.0;
    page.child(list.size(Size::Fixed(width), Size::Fixed(h)))
        .child(blank(8.0))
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
pub(super) fn short_stamp(raw: &str) -> String {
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
    let lines = wrap_to_width(&comment.body, FS_BODY, (width - 12.0).max(80.0), false);
    let body_h = lines.len().max(1) as f32 * LINE_H;
    let react_h = if comment.reactions.is_empty() {
        0.0
    } else {
        26.0
    };
    let total_h = 20.0 + body_h + react_h + 10.0;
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
    if !comment.reactions.is_empty() {
        col = col.child(
            row()
                .size(Size::Fixed(width - 12.0), Size::Fixed(26.0))
                .padding(edges(0.0, 6.0, 0.0, 0.0))
                .child(super::forge_pr_files::reaction_chips(&comment.reactions)),
        );
    }
    col
}
