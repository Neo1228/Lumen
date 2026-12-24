//! The Files tab of the pull/merge request page and the review threads shared with the
//! Conversation tab. File diffs are the diff viewer's rows (`inspector::diff::embedded_rows`),
//! built only for the part of the page in view. Sizes: 36px file header, 12px chevron, 14px
//! viewed checkbox, 28px thread header, 18px comment meta line.

use crate::view::theme::red;
use crate::view::theme::{ICON_LG, ICON_MD, ICON_SM, ICON_XS};
use crate::view::theme::{RADIUS_CHIP, RADIUS_XXS};
use crate::view::widgets::controls::IconButtonSpec;
use std::collections::BTreeSet;

use lumen_integrations::forge::{ReviewThread, ThreadComment};

use super::forge_pages::{LINE_H, error_box, line, short_stamp};
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{DiffLayout, PrDraftTarget, PrFileView, PrLoad, ReactSpot, ScmKind};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::{fit_middle, text_width};
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_MICRO, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, canvas, divider, edges, fg_text,
    green, muted, over, yellow,
};
use crate::view::widgets::{ElExt, fixed_label, hairline, is_hovered, spacer};

const FILE_HEAD_H: f32 = 36.0;
const THREAD_HEAD_H: f32 = 28.0;
const META_H: f32 = 18.0;
const BLOCK_GAP: f32 = 8.0;
const DRAFT_H: f32 = 64.0;
const ACTION_H: f32 = 28.0;

pub(super) fn reaction_word(content: &str) -> &str {
    match content {
        "THUMBS_UP" | "+1" | "thumbsup" => "+1",
        "THUMBS_DOWN" | "-1" | "thumbsdown" => "-1",
        "LAUGH" => "laugh",
        "HOORAY" => "hooray",
        "CONFUSED" => "confused",
        "HEART" => "heart",
        "ROCKET" => "rocket",
        "EYES" => "eyes",
        other => other,
    }
}

/// Side padding and toggle-to-button gap of a thread card's header.
const HEAD_PAD: f32 = 10.0;
const HEAD_GAP: f32 = 4.0;

fn small_button(
    state: &State,
    key: String,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    small_button_sized(state, key, label, small_button_w(label), on_press)
}

fn small_button_w(label: &str) -> f32 {
    text_width(label, FS_TINY, true).ceil() + 17.0
}

fn small_button_sized(
    state: &State,
    key: String,
    label: &str,
    w: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(w), Size::Fixed(ACTION_H - 4.0))
                .border(t().input, 1.0)
                .radius(RADIUS_SM)
                .center()
                .child(
                    El::text(label, FS_TINY, fg_text())
                        .medium()
                        .size(Size::Fixed(small_button_w(label) - 16.0), Size::Fixed(16.0)),
                ),
            on_press,
        )
}

/// The typed reply or comment box: hint line, text, send and cancel. `DRAFT_H` high.
fn draft_box(state: &State, width: f32, key: &str, hint: &str) -> El {
    let text = state
        .forge_pr()
        .draft
        .as_ref()
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let shown = if text.is_empty() {
        fit_text(hint, FS_SMALL, width - 24.0, false)
    } else {
        let tail: String = text
            .chars()
            .rev()
            .take(((width - 24.0) / 7.0) as usize)
            .collect();
        format!("{}▏", tail.chars().rev().collect::<String>())
    };
    let color = if text.is_empty() { muted() } else { fg_text() };
    row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(DRAFT_H))
        .gap(8.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(width - 140.0), Size::Fixed(36.0))
                .border(t().input, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(shown, FS_SMALL, color)
                        .size(Size::Fixed(width - 160.0), Size::Fixed(16.0)),
                ),
        )
        .child(small_button(
            state,
            format!("{key}.send"),
            &tr("forge.pr.draft.send"),
            |s: &mut State| s.pr_submit_draft(),
        ))
        .child(small_button(
            state,
            format!("{key}.cancel"),
            &tr("forge.pr.draft.cancel"),
            |s: &mut State| s.pr_cancel_draft(),
        ))
}

fn comment_block(
    state: &State,
    comment: &ThreadComment,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    let author = if comment.author.is_empty() {
        tr("forge.comment_unknown")
    } else {
        comment.author.clone()
    };
    let meta = if comment.created_at.is_empty() {
        author
    } else {
        format!("{author} · {}", short_stamp(&comment.created_at))
    };
    let lines = wrap_to_width(&comment.body, FS_BODY, (width - 24.0).max(80.0), false);
    let body_h = lines.len().max(1) as f32 * LINE_H;
    let reactions = super::forge_pr_edit::reaction_bar(
        state,
        ReactSpot::Thread(comment.id.clone()),
        &comment.reactions,
        state.forge_pr_react_supported() && !comment.id.is_empty(),
        (width - 24.0).max(40.0),
        key_prefix,
    );
    let react_h = reactions.as_ref().map_or(0.0, |(_, bar_h)| bar_h + 6.0);
    let h = META_H + body_h + react_h + 8.0;
    let mut block = col()
        .size(Size::Fixed(width), Size::Fixed(h))
        .padding(edges(12.0, 4.0, 12.0, 4.0))
        .gap(0.0)
        .child(line(
            fit_text(&meta, FS_SMALL, width - 24.0, true),
            FS_SMALL,
            muted(),
            META_H,
        ));
    for text in lines {
        block = block.child(line(text, FS_BODY, fg_text(), LINE_H));
    }
    if let Some((bar, bar_h)) = reactions {
        block = block.child(
            row()
                .size(Size::Fixed(width - 24.0), Size::Fixed(bar_h + 6.0))
                .padding(edges(0.0, 6.0, 0.0, 0.0))
                .child(bar),
        );
    }
    (block, h)
}

/// One review thread card and its height. `show_path` names the file in the header (the
/// Conversation tab lists threads of every file).
pub(super) fn thread_card(
    state: &State,
    thread: &ReviewThread,
    width: f32,
    show_path: bool,
    key_prefix: &str,
) -> (El, f32) {
    let open = state.pr_thread_open(&thread.id);
    let key = format!("{key_prefix}pr.thread.{}", thread.id);
    let place = match (show_path, thread.line) {
        (true, Some(n)) => format!("{}:{n}", thread.path),
        (true, None) => thread.path.clone(),
        (false, Some(n)) => tr_args("forge.pr.threads.line", &[("n", Arg::Usize(n as usize))]),
        (false, None) => String::new(),
    };
    let status = if thread.resolved {
        tr("forge.pr.threads.resolved")
    } else {
        tr("forge.pr.threads.unresolved")
    };
    let status_color = if thread.resolved { muted() } else { yellow() };
    let status_w = text_width(&status, FS_TINY, true).ceil() + 1.0;
    let outdated = thread.outdated.then(|| tr("forge.pr.threads.outdated"));
    let outdated_w = outdated.as_ref().map_or(0.0, |text| {
        text_width(text, FS_TINY, false).ceil() + 1.0 + 8.0
    });
    let hovered = is_hovered(state, &key);
    let label = if open {
        tr_args("forge.pr.threads.hide", &[("path", Arg::Str(&thread.path))])
    } else {
        tr_args("forge.pr.threads.show", &[("path", Arg::Str(&thread.path))])
    };
    let resolve_label = if thread.resolved {
        tr("forge.pr.threads.unresolve")
    } else {
        tr("forge.pr.threads.resolve")
    };
    // Resolve and Unresolve share a width, so the buttons of stacked threads line up.
    let resolve_w = if thread.can_resolve {
        crate::view::widgets::column_width(
            &[
                &tr("forge.pr.threads.resolve"),
                &tr("forge.pr.threads.unresolve"),
            ],
            small_button_w,
        )
    } else {
        0.0
    };
    // The button keeps the same inset from the card edge as the chevron does on the left.
    let toggle_w = width
        - 2.0
        - if thread.can_resolve {
            resolve_w + HEAD_GAP + HEAD_PAD
        } else {
            0.0
        };
    let toggle_inner = toggle_w - 20.0;
    let place_w = (toggle_inner - 12.0 - 8.0 - status_w - 8.0 - outdated_w).max(30.0);
    let id = thread.id.clone();
    let chev_key = format!("pr.thread.chev.{id}");
    let mut toggle = crate::view::widgets::press::Pressable::new(key.clone(), label)
        .rest(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(open)
                .size(Size::Fixed(toggle_w), Size::Fixed(THREAD_HEAD_H))
                .padding(Edges::xy(HEAD_PAD, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(crate::view::widgets::disclosure_chevron(
                    chev_key,
                    open,
                    12.0,
                    muted(),
                )),
            move |s: &mut State| s.pr_toggle_thread(&id),
        );
    if !place.is_empty() {
        toggle = toggle.child(fixed_label(
            &fit_middle(&place, FS_TINY, place_w, false),
            FS_TINY,
            muted(),
            16.0,
        ));
    }
    toggle = toggle.child(
        El::text(status, FS_TINY, status_color)
            .medium()
            .size(Size::Fixed(status_w), Size::Fixed(16.0)),
    );
    if let Some(text) = outdated {
        toggle = toggle.child(El::text(text.clone(), FS_TINY, muted()).size(
            Size::Fixed(text_width(&text, FS_TINY, false).ceil() + 1.0),
            Size::Fixed(16.0),
        ));
    }
    let mut head = row()
        .size(Size::Fixed(width - 2.0), Size::Fixed(THREAD_HEAD_H))
        .padding(edges(0.0, 0.0, HEAD_PAD, 0.0))
        .gap(HEAD_GAP)
        .align(Align::Center)
        .child(toggle);
    if thread.can_resolve {
        let id = thread.id.clone();
        head = head.child(small_button_sized(
            state,
            format!("{key}.resolve"),
            &resolve_label,
            resolve_w,
            move |s: &mut State| s.pr_resolve_thread(&id),
        ));
    }
    let mut h = THREAD_HEAD_H + 2.0;
    let mut body = col().size(Size::Fixed(width - 2.0), Size::Auto).gap(0.0);
    if open {
        for comment in &thread.comments {
            let (block, bh) = comment_block(state, comment, width - 2.0, key_prefix);
            body = body.child(block);
            h += bh;
        }
        let replying = state
            .forge_pr()
            .draft
            .as_ref()
            .is_some_and(|d| d.target == PrDraftTarget::Thread(thread.id.clone()));
        if replying {
            body = body.child(
                row()
                    .size(Size::Fixed(width - 2.0), Size::Fixed(DRAFT_H))
                    .padding(Edges::xy(12.0, 0.0))
                    .child(draft_box(
                        state,
                        width - 26.0,
                        &format!("{key_prefix}pr.reply.{}", thread.id),
                        &tr("forge.pr.draft.reply_hint"),
                    )),
            );
            h += DRAFT_H;
        } else {
            let id = thread.id.clone();
            let mut actions = row()
                .size(Size::Fixed(width - 2.0), Size::Fixed(ACTION_H + 4.0))
                .padding(edges(12.0, 0.0, 12.0, 4.0))
                .gap(8.0)
                .child(small_button(
                    state,
                    format!("{key}.reply"),
                    &tr("forge.pr.threads.reply"),
                    move |s: &mut State| s.pr_open_draft(PrDraftTarget::Thread(id.clone())),
                ));
            if !thread.resolved {
                let id = thread.id.clone();
                actions = actions.child(small_button(
                    state,
                    format!("{key}.address"),
                    &tr("review_loop.threads.address"),
                    move |s: &mut State| s.ask_agent_about_threads(Some(&id)),
                ));
            }
            body = body.child(actions);
            h += ACTION_H + 4.0;
        }
    }
    let card = col()
        .key(format!("{key}.card"))
        .role("group")
        .label(thread.path.clone())
        .size(Size::Fixed(width), Size::Fixed(h))
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .child(head)
        .child(body);
    (card, h)
}

/// The Conversation tab's threads: heading, a note while they load, the cards.
pub(super) fn threads_section(state: &State, mut page: El, width: f32, key_prefix: &str) -> El {
    let pr = state.forge_pr();
    page = page.child(super::forge_pages::heading_row(
        &format!("{key_prefix}pr.threads_heading"),
        &tr_args(
            "forge.pr.threads.heading",
            &[("n", Arg::Usize(pr.threads.len()))],
        ),
        width,
    ));
    match &pr.threads_load {
        PrLoad::Loading | PrLoad::Idle if pr.threads.is_empty() => {
            page = page.child(line(
                tr("forge.pr.threads.loading"),
                FS_SMALL,
                muted(),
                20.0,
            ));
        }
        PrLoad::Failed(said) => {
            let (el, _) = error_box(
                &[format!("{} — {said}", tr("forge.pr.threads.failed"))],
                width,
            );
            page = page.child(el);
        }
        _ if pr.threads.is_empty() => {
            page = page.child(line(tr("forge.pr.threads.none"), FS_SMALL, muted(), 20.0));
        }
        _ => {}
    }
    if pr.threads.iter().filter(|thread| !thread.resolved).count() > 1 {
        page = page.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(ACTION_H + BLOCK_GAP))
                .child(small_button(
                    state,
                    format!("{key_prefix}pr.threads.address_all"),
                    &tr("review_loop.threads.address_all"),
                    |s: &mut State| s.ask_agent_about_threads(None),
                )),
        );
    }
    for thread in &pr.threads {
        let (card, h) = thread_card(state, thread, width, true, key_prefix);
        page = page
            .child(card.size(Size::Fixed(width), Size::Fixed(h)))
            .child(row().size(Size::Fixed(width), Size::Fixed(BLOCK_GAP)));
    }
    page
}

fn status_kind(status: &str) -> ScmKind {
    match status {
        "added" => ScmKind::Added,
        "removed" | "deleted" => ScmKind::Deleted,
        "renamed" => ScmKind::Renamed,
        "copied" => ScmKind::Copied,
        _ => ScmKind::Modified,
    }
}

fn status_letter(status: &str) -> char {
    match status {
        "added" => 'A',
        "removed" | "deleted" => 'D',
        "renamed" => 'R',
        "copied" => 'C',
        _ => 'M',
    }
}

fn pr_file_icon(path: &str) -> AppIcon {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "css" | "html" | "json") => {
            AppIcon::FileCode
        }
        Some("md" | "txt" | "toml" | "yaml" | "yml") => AppIcon::FileText,
        _ => AppIcon::File,
    }
}

/// Section header of one changed file: path on the left, line counts, Viewed checkbox, open
/// button and the section toggle on the right. 36px row plus its 1px bottom hairline.
fn file_header(state: &State, index: usize, view: &PrFileView, width: f32, key_prefix: &str) -> El {
    let file = &view.file;
    let viewed = state.forge_pr().files.viewed.contains(&file.path);
    let key = format!("{key_prefix}pr.file.{index}");
    let hovered = is_hovered(state, &format!("{key}.header"));
    let toggle_label = tr_args(
        if view.expanded {
            "forge.pr.files.collapse"
        } else {
            "forge.pr.files.expand"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let plus = format!("+{}", file.additions);
    let minus = format!("-{}", file.deletions);
    let plus_w = text_width(&plus, FS_SMALL, false).ceil() + 1.0;
    let minus_w = text_width(&minus, FS_SMALL, false).ceil() + 1.0;
    let counts_w = if file.additions > 0 && file.deletions > 0 {
        plus_w + 4.0 + minus_w
    } else if file.additions > 0 {
        plus_w
    } else if file.deletions > 0 {
        minus_w
    } else {
        0.0
    };
    let viewed_label = tr("forge.pr.files.viewed");
    let wide = width >= 520.0;
    let viewed_w = if wide {
        text_width(&viewed_label, FS_SMALL, false).ceil() + 1.0
    } else {
        0.0
    };
    let (dir, name) = file
        .path
        .rsplit_once('/')
        .map_or(("", file.path.as_str()), |(d, n)| (d, n));
    let dir_prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let dir_w = if dir_prefix.is_empty() {
        0.0
    } else {
        text_width(&dir_prefix, FS_SMALL, false).ceil() + 1.0
    };
    let checkbox_w = 14.0 + if wide { 6.0 + viewed_w } else { 0.0 };
    let mut right_w = checkbox_w + 24.0 + 24.0 + 24.0 + 12.0;
    if counts_w > 0.0 {
        right_w += counts_w + 4.0;
    }
    let toggle_w = (width - 24.0 - right_w).max(60.0);
    let viewed_path_label = tr_args(
        if viewed {
            "forge.pr.files.unmark_viewed"
        } else {
            "forge.pr.files.mark_viewed"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let viewed_hover = is_hovered(state, &format!("{key}.viewed"));
    let link_hover = is_hovered(state, &format!("{key}.link"));
    let toggle_hover = is_hovered(state, &format!("{key}.toggle"));
    let path_budget = (toggle_w - 12.0).max(40.0);
    let name_full_w = text_width(name, FS_SMALL, false);
    let mut shown_dir = if dir_w + name_full_w <= path_budget || dir_prefix.is_empty() {
        dir_prefix.clone()
    } else {
        let name_reserve = name_full_w.min((path_budget * 0.55).max(24.0));
        let dir_budget = (path_budget - name_reserve - 2.0).max(0.0);
        if dir_budget >= 12.0 {
            fit_middle(&dir_prefix, FS_SMALL, dir_budget, false)
        } else {
            String::new()
        }
    };
    let mut dir_shown_w = if shown_dir.is_empty() {
        0.0
    } else {
        text_width(&shown_dir, FS_SMALL, false).ceil() + 1.0
    };
    if dir_shown_w > path_budget - 16.0 {
        shown_dir = fit_middle(&dir_prefix, FS_SMALL, (path_budget - 16.0).max(0.0), false);
        dir_shown_w = if shown_dir.is_empty() {
            0.0
        } else {
            text_width(&shown_dir, FS_SMALL, false).ceil() + 1.0
        };
    }
    let name_budget = (path_budget - dir_shown_w - 2.0).max(16.0);
    let shown_name = if dir_shown_w + name_full_w <= path_budget {
        name.to_owned()
    } else {
        fit_middle(name, FS_SMALL, name_budget, false)
    };
    let name_shown_w = text_width(&shown_name, FS_SMALL, false).ceil() + 1.0;
    let path_row = if shown_dir.is_empty() {
        row()
            .size(Size::Fixed(name_shown_w), Size::Fixed(16.0))
            .align(Align::Center)
            .child(
                El::text(shown_name.clone(), FS_SMALL, fg_text())
                    .size(Size::Fixed(name_shown_w), Size::Fixed(16.0)),
            )
    } else {
        row()
            .size(
                Size::Fixed(dir_shown_w + name_shown_w + 2.0),
                Size::Fixed(16.0),
            )
            .align(Align::Center)
            .child(
                El::text(shown_dir.clone(), FS_SMALL, muted())
                    .size(Size::Fixed(dir_shown_w), Size::Fixed(16.0)),
            )
            .child(
                El::text(shown_name.clone(), FS_SMALL, fg_text())
                    .size(Size::Fixed(name_shown_w), Size::Fixed(16.0)),
            )
    };
    let mut right = row()
        .size(Size::Auto, Size::Fixed(24.0))
        .align(Align::Center)
        .gap(4.0);
    if counts_w > 0.0 {
        let mut counts = row()
            .size(Size::Fixed(counts_w), Size::Fixed(16.0))
            .align(Align::Center)
            .gap(4.0);
        if file.additions > 0 {
            counts = counts.child(
                El::text(plus, FS_SMALL, green()).size(Size::Fixed(plus_w), Size::Fixed(16.0)),
            );
        }
        if file.deletions > 0 {
            counts = counts.child(
                El::text(minus, FS_SMALL, red_text()).size(Size::Fixed(minus_w), Size::Fixed(16.0)),
            );
        }
        right = right.child(counts);
    }
    right = right.child(
        crate::view::widgets::press::Pressable::new(format!("{key}.viewed"), viewed_path_label)
            .rest(if viewed_hover {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .role("checkbox")
                    .checked(viewed)
                    .size(
                        Size::Fixed(14.0 + if wide { 6.0 + viewed_w } else { 0.0 }),
                        Size::Fixed(24.0),
                    )
                    .radius(RADIUS_SM)
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(Size::Fixed(14.0), Size::Fixed(14.0))
                            .border(
                                if viewed {
                                    t().primary
                                } else {
                                    t().muted_foreground
                                },
                                1.0,
                            )
                            .fill(if viewed {
                                t().primary
                            } else {
                                Color::TRANSPARENT
                            })
                            .radius(RADIUS_CHIP)
                            .center()
                            .child(if viewed {
                                El::icon(
                                    icons::svg(AppIcon::Check),
                                    ICON_XS,
                                    t().primary_foreground,
                                )
                            } else {
                                row().size(Size::Fixed(10.0), Size::Fixed(10.0))
                            }),
                    )
                    .then_if(wide, |el| {
                        el.child(fixed_label(&viewed_label, FS_SMALL, muted(), 16.0))
                    }),
                move |s: &mut State| s.pr_toggle_viewed(index),
            ),
    );
    let copy_path = file.path.clone();
    let copy_hover = is_hovered(state, &format!("{key}.copy"));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            format!("{key}.copy"),
            tr("git.forge.pr.files.copy_path"),
        )
        .build(row(), move |s: &mut State| s.copy_text(&copy_path, "path")),
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .fill(if copy_hover {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(icons::svg(AppIcon::Copy), ICON_MD, muted())),
    ));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(
            format!("{key}.link"),
            tr_args("forge.pr.files.expand", &[("path", Arg::Str(&file.path))]),
        )
        .build(row(), move |s: &mut State| s.pr_toggle_file(index)),
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .fill(if link_hover {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(icons::svg(AppIcon::Link), ICON_MD, muted())),
    ));
    right = right.child(crate::view::widgets::hit_target(
        crate::view::widgets::press::Pressable::new(format!("{key}.toggle"), toggle_label.clone())
            .build(row().checked(view.expanded), move |s: &mut State| {
                s.pr_toggle_file(index)
            }),
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .fill(if toggle_hover {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM)
            .center()
            .child(El::icon(
                icons::svg(if view.expanded {
                    AppIcon::ChevronDown
                } else {
                    AppIcon::ChevronRight
                }),
                ICON_MD,
                muted(),
            )),
    ));
    col()
        .size(Size::Fixed(width), Size::Fixed(FILE_HEAD_H + 1.0))
        .fill(if hovered { t().accent } else { canvas() })
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(FILE_HEAD_H))
                .padding(edges(12.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new(
                        format!("{key}.header"),
                        toggle_label.clone(),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(toggle_w), Size::Fixed(FILE_HEAD_H))
                            .align(Align::Center)
                            .child(
                                row()
                                    .size(Size::Fixed(toggle_w), Size::Fixed(16.0))
                                    .clip()
                                    .align(Align::Center)
                                    .child(path_row),
                            ),
                        move |s: &mut State| s.pr_toggle_file(index),
                    ),
                )
                .child(right.size(Size::Fixed(right_w), Size::Fixed(24.0))),
        )
        .child(hairline(divider(), 1.0))
}

fn red_text() -> Color {
    red()
}

const TOOLBAR_H: f32 = 40.0;
const TREE_ROW_H: f32 = 24.0;

struct PrTreeDir {
    name: String,
    path: String,
    dirs: Vec<PrTreeDir>,
    files: Vec<(String, usize)>,
    count: usize,
}

fn build_pr_tree(
    items: &[(String, usize)],
    prefix: &str,
) -> (Vec<PrTreeDir>, Vec<(String, usize)>) {
    let base_len = if prefix.is_empty() {
        0
    } else {
        prefix.len() + 1
    };
    let mut names: Vec<String> = Vec::new();
    let mut files: Vec<(String, usize)> = Vec::new();
    for (path, idx) in items {
        if base_len > path.len() {
            continue;
        }
        let rel = &path[base_len..];
        if let Some((first, _)) = rel.split_once('/') {
            if !names.iter().any(|n| n == first) {
                names.push(first.to_owned());
            }
        } else {
            files.push((rel.to_owned(), *idx));
        }
    }
    names.sort();
    let mut dirs = Vec::new();
    for name in names {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let start = format!("{path}/");
        let sub: Vec<(String, usize)> = items
            .iter()
            .filter(|(p, _)| p.starts_with(&start))
            .cloned()
            .collect();
        let count = sub.len();
        let (subdirs, subfiles) = build_pr_tree(&sub, &path);
        dirs.push(PrTreeDir {
            name,
            path,
            dirs: subdirs,
            files: subfiles,
            count,
        });
    }
    (dirs, files)
}

enum PrTreeRow {
    Dir {
        depth: usize,
        name: String,
        path: String,
        count: usize,
        collapsed: bool,
    },
    File {
        depth: usize,
        name: String,
        dir: String,
        index: usize,
    },
}

fn flatten_pr_tree(
    dirs: &[PrTreeDir],
    files: &[(String, usize)],
    depth: usize,
    collapsed: &BTreeSet<String>,
    ignore_collapsed: bool,
    out: &mut Vec<PrTreeRow>,
) {
    for dir in dirs {
        let is_collapsed = !ignore_collapsed && collapsed.contains(&dir.path);
        out.push(PrTreeRow::Dir {
            depth,
            name: dir.name.clone(),
            path: dir.path.clone(),
            count: dir.count,
            collapsed: is_collapsed,
        });
        if !is_collapsed {
            flatten_pr_tree(
                &dir.dirs,
                &dir.files,
                depth + 1,
                collapsed,
                ignore_collapsed,
                out,
            );
        }
    }
    for (name, index) in files {
        let dir = match name.rsplit_once('/') {
            Some((d, _)) => d.to_owned(),
            None => String::new(),
        };
        let leaf = name.rsplit('/').next().unwrap_or(name).to_owned();
        out.push(PrTreeRow::File {
            depth,
            name: leaf,
            dir,
            index: *index,
        });
    }
}

fn files_toolbar(state: &State, width: f32, key_prefix: &str) -> El {
    let files = &state.forge_pr().files;
    let total = files.files.len();
    let viewed = state.pr_viewed_count();
    let label = tr_args(
        "forge.pr.files.viewed_short",
        &[("viewed", Arg::Usize(viewed)), ("count", Arg::Usize(total))],
    );
    let show_bar = width >= 460.0;
    let show_toggle = width >= 520.0;
    let bar_w = 64.0;
    let fill_w = if total > 0 {
        (bar_w * viewed as f32 / total as f32).round()
    } else {
        0.0
    };
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H - 1.0))
        .padding(edges(24.0, 0.0, 24.0, 0.0))
        .gap(8.0)
        .align(Align::Center);
    if files.tree_collapsed || width < 620.0 {
        let key = format!("{key_prefix}pr.tree.show");
        let hovered = is_hovered(state, &key);
        let toggle_label = if files.tree_collapsed {
            tr("forge.pr.files.tree_show")
        } else {
            tr("forge.pr.files.tree_collapse")
        };
        bar = bar.child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&key, &toggle_label, icons::svg(AppIcon::LayoutPanelLeft))
                .icon_size(ICON_LG)
                .ink(muted())
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
            |s: &mut State| s.pr_toggle_file_tree(),
        ));
    }
    if show_bar {
        bar = bar.child(
            row()
                .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                .fill(over(t().input, canvas()))
                .radius(RADIUS_XXS)
                .clip_rounded()
                .child(
                    row()
                        .size(Size::Fixed(fill_w), Size::Fixed(4.0))
                        .fill(green())
                        .radius(RADIUS_XXS),
                ),
        );
    }
    let label_budget = (width
        - 48.0
        - 28.0
        - if show_bar { bar_w + 8.0 } else { 0.0 }
        - if show_toggle { 110.0 } else { 0.0 }
        - 16.0)
        .max(40.0);
    let label_shown = fit_text(&label, FS_SMALL, label_budget, false);
    bar = bar
        .child(fixed_label(&label_shown, FS_SMALL, muted(), 16.0))
        .child(spacer());
    // Unified / Split toggle group.
    let layout = files.layout;
    let defs = [
        ("unified", tr("forge.pr.files.unified"), DiffLayout::Inline),
        ("split", tr("forge.pr.files.split"), DiffLayout::Split),
    ];
    let mut seg_w = 0.0_f32;
    let widths: Vec<f32> = defs
        .iter()
        .map(|(_, text, _)| text_width(text, FS_SMALL, true).ceil() + 1.0 + 14.0)
        .collect();
    for w in &widths {
        seg_w += *w;
    }
    let mut group = row()
        .size(Size::Fixed(seg_w), Size::Fixed(28.0))
        .fill(canvas())
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip_rounded();
    for (i, ((slug, text, value), seg_w_one)) in defs.iter().zip(widths.iter()).enumerate() {
        let active = layout == *value;
        let key = format!("{key_prefix}pr.layout.{slug}");
        let hovered = is_hovered(state, &key);
        let fill = if active {
            over(t().input, canvas())
        } else if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        };
        let value = *value;
        if i > 0 {
            group = group.child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(26.0))
                    .fill(divider()),
            );
        }
        group = group.child(
            crate::view::widgets::press::Pressable::new(key, text.clone())
                .rest(fill)
                .build(
                    row()
                        .checked(active)
                        .role("radio")
                        .size(
                            Size::Fixed((seg_w_one - if i > 0 { 1.0 } else { 0.0 }).max(20.0)),
                            Size::Fixed(26.0),
                        )
                        .center()
                        .child(
                            El::text(
                                text.clone(),
                                FS_SMALL,
                                if active { fg_text() } else { muted() },
                            )
                            .medium()
                            .size(
                                Size::Fixed(text_width(text, FS_SMALL, true) + 1.0),
                                Size::Fixed(16.0),
                            ),
                        ),
                    move |s: &mut State| s.pr_set_file_layout(value),
                ),
        );
    }
    if show_toggle {
        bar = bar.child(group);
    }
    let ellipsis_key = format!("{key_prefix}pr.files.more");
    let ellipsis_hover = is_hovered(state, &ellipsis_key);
    bar = bar.child(crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &ellipsis_key,
            &tr("inspector.files.collapse_all"),
            icons::svg(AppIcon::Ellipsis),
        )
        .size(28.0)
        .icon_size(ICON_LG)
        .ink(muted())
        .fill(if ellipsis_hover {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM),
        |s: &mut State| s.pr_toggle_all_files(),
    ));
    col()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .child(bar)
        .child(hairline(divider(), 1.0))
}

fn pr_tree_sidebar(state: &State, width: f32, height: f32, key_prefix: &str) -> El {
    let files = &state.forge_pr().files;
    let query = files.query.trim().to_lowercase();
    let indices: Vec<(String, usize)> = files
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| query.is_empty() || f.file.path.to_lowercase().contains(&query))
        .map(|(i, f)| (f.file.path.clone(), i))
        .take(400)
        .collect();
    let (dirs, top_files) = build_pr_tree(&indices, "");
    let mut rows: Vec<PrTreeRow> = Vec::new();
    flatten_pr_tree(
        &dirs,
        &top_files,
        0,
        &files.collapsed_dirs,
        !query.is_empty(),
        &mut rows,
    );
    let head_key = format!("{key_prefix}pr.tree.collapse");
    let head_hover = is_hovered(state, &head_key);
    let header = row()
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .padding(edges(10.0, 0.0, 6.0, 0.0))
        .align(Align::Center)
        .child(
            El::text(tr("forge.pr.tab_files").to_uppercase(), FS_MICRO, muted())
                .semibold()
                .size(Size::Auto, Size::Fixed(14.0)),
        )
        .child(spacer())
        .child(crate::view::widgets::hit_target(
            crate::view::widgets::press::Pressable::new(
                head_key,
                tr("forge.pr.files.tree_collapse"),
            )
            .build(row(), |s: &mut State| s.pr_toggle_file_tree()),
            row()
                .size(Size::Fixed(20.0), Size::Fixed(20.0))
                .fill(if head_hover {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::LayoutPanelLeft),
                    ICON_MD,
                    muted(),
                )),
        ));
    // Filter row.
    let focus = files.filter_focus;
    let filter_h = 36.0;
    let field_w = (width - 20.0 - 6.0 - 28.0).max(60.0);
    let field = row()
        .key(format!("{key_prefix}pr.tree.filter"))
        .role("textbox")
        .label(tr("inspector.files.filter"))
        .focusable(true)
        .size(Size::Fixed(field_w), Size::Fixed(28.0))
        .fill(if t().dark {
            over(t().input, canvas())
        } else {
            t().background
        })
        .border(if focus { t().ring } else { divider() }, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.pr_focus_file_filter())
        .child(El::icon(icons::svg(AppIcon::Search), ICON_SM, muted()));
    let field = if files.query.is_empty() {
        field.child(
            El::text(tr("scm.filter_files"), FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
    } else {
        let budget = (field_w - 16.0 - 12.0 - 6.0).max(20.0);
        let shown = fit_text(&files.query, FS_SMALL, budget, false);
        field.child(
            El::text(shown, FS_SMALL, fg_text())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
    };
    let filter_hover = is_hovered(state, &format!("{key_prefix}pr.tree.filter_toggle"));
    let filter_row = row()
        .size(Size::Fixed(width), Size::Fixed(filter_h))
        .padding(edges(10.0, 0.0, 10.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(field)
        .child(
            crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &format!("{key_prefix}pr.tree.filter_toggle"),
                    &tr("inspector.files.filter"),
                    icons::svg(AppIcon::Search),
                )
                .size(28.0)
                .icon_size(ICON_MD)
                .ink(if files.filter_focus || !files.query.is_empty() {
                    fg_text()
                } else {
                    muted()
                })
                .fill(if filter_hover { t().accent } else { canvas() })
                .radius(RADIUS_MD),
                |s: &mut State| s.pr_clear_file_filter(),
            )
            .border(divider(), 1.0),
        );
    let list_h = (height - 32.0 - 1.0 - filter_h).max(0.0);
    let mut list = col().size(Size::Fixed(width), Size::Fixed(list_h)).clip();
    let mut y = 0.0_f32;
    for (count_shown, item) in rows.iter().enumerate() {
        if y + TREE_ROW_H > list_h + TREE_ROW_H || count_shown > 200 {
            break;
        }
        match item {
            PrTreeRow::Dir {
                depth,
                name,
                path,
                count,
                collapsed,
            } => {
                let key = format!("{key_prefix}pr.tree.dir.{path}");
                let hovered = is_hovered(state, &key);
                let dir_path = path.clone();
                let row_h = TREE_ROW_H;
                let indent = 8.0 + *depth as f32 * 12.0;
                let name_budget = (width - indent - 14.0 - 4.0 - 12.0 - 16.0 - 8.0).max(20.0);
                let shown = fit_text(name, FS_SMALL, name_budget, false);
                let count_text = count.to_string();
                let count_w = text_width(&count_text, FS_MICRO, false).ceil() + 1.0;
                list = list.child(
                    crate::view::widgets::press::Pressable::new(key, path.clone())
                        .rest(if hovered {
                            t().accent
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .checked(!*collapsed)
                                .size(Size::Fixed(width), Size::Fixed(row_h))
                                .padding(edges(indent, 0.0, 12.0, 0.0))
                                .gap(4.0)
                                .align(Align::Center)
                                .child(El::icon(
                                    icons::svg(if *collapsed {
                                        AppIcon::ChevronRight
                                    } else {
                                        AppIcon::ChevronDown
                                    }),
                                    ICON_SM,
                                    muted(),
                                ))
                                .child(El::icon(icons::svg(AppIcon::Folder), ICON_MD, muted()))
                                .child(fixed_label(&shown, FS_SMALL, fg_text(), 16.0))
                                .child(spacer())
                                .child(
                                    El::text(count_text, FS_MICRO, muted())
                                        .size(Size::Fixed(count_w), Size::Fixed(14.0)),
                                ),
                            move |s: &mut State| s.pr_toggle_dir(&dir_path),
                        ),
                );
            }
            PrTreeRow::File {
                depth,
                name,
                dir,
                index,
            } => {
                let fle = &state.forge_pr().files.files[*index].file;
                let _ = dir;
                let key = format!("{key_prefix}pr.tree.file.{index}");
                let hovered = is_hovered(state, &key);
                let color = git_color(status_kind(&fle.status));
                let indent = 8.0 + *depth as f32 * 12.0 + 16.0;
                let row_h = TREE_ROW_H;
                let letter = status_letter(&fle.status).to_string();
                let letter_w = 14.0;
                let full_dir = fle.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                let hint_w = if full_dir.is_empty() {
                    0.0
                } else {
                    text_width(full_dir, FS_TINY, false).min(76.0).ceil() + 1.0
                };
                let name_budget = (width
                    - indent
                    - 14.0
                    - 4.0
                    - if full_dir.is_empty() {
                        0.0
                    } else {
                        6.0 + hint_w
                    }
                    - letter_w
                    - 16.0)
                    .max(16.0);
                let shown = fit_text(name, FS_SMALL, name_budget, false);
                let shown_w = text_width(&shown, FS_SMALL, false).ceil() + 1.0;
                let idx = *index;
                let mut row_el = crate::view::widgets::press::Pressable::new(key, fle.path.clone())
                    .rest(if hovered {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(width), Size::Fixed(row_h))
                            .padding(edges(indent, 0.0, 12.0, 0.0))
                            .gap(4.0)
                            .align(Align::Center)
                            .child(El::icon(
                                icons::svg(pr_file_icon(&fle.path)),
                                ICON_MD,
                                color,
                            ))
                            .child(
                                El::text(shown, FS_SMALL, fg_text())
                                    .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
                            ),
                        move |s: &mut State| s.pr_toggle_file(idx),
                    );
                if !full_dir.is_empty() && hint_w > 8.0 {
                    let hint = fit_text(full_dir, FS_TINY, hint_w - 1.0, false);
                    let hw = text_width(&hint, FS_TINY, false).ceil() + 1.0;
                    row_el = row_el.child(
                        El::text(hint, FS_TINY, muted()).size(Size::Fixed(hw), Size::Fixed(16.0)),
                    );
                }
                row_el = row_el.child(spacer()).child(
                    row()
                        .size(Size::Fixed(letter_w), Size::Fixed(row_h))
                        .center()
                        .child(
                            El::text(letter, FS_MICRO, color)
                                .bold()
                                .size(Size::Fixed(10.0), Size::Fixed(14.0)),
                        ),
                );
                list = list.child(row_el);
            }
        }
        y += TREE_ROW_H;
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .clip()
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(filter_row)
        .child(list)
}

/// The Files tab. `view_top` is the page offset where the tab's first child starts; the diff
/// rows of every expanded file are built for the part of the page in `[scroll, scroll + view_h)`.
pub(super) fn files_tab(
    state: &State,
    mut page: El,
    width: f32,
    key_prefix: &str,
    view_top: f32,
    view_h: f32,
) -> El {
    let pr = state.forge_pr();
    let files = &pr.files;
    match &files.load {
        PrLoad::Idle | PrLoad::Loading => {
            return page.child(line(tr("forge.pr.files.loading"), FS_SMALL, muted(), 20.0));
        }
        PrLoad::Failed(said) => {
            let (el, _) = error_box(
                &[format!("{} — {said}", tr("forge.pr.files.failed"))],
                width,
            );
            return page.child(el);
        }
        PrLoad::Ready => {}
    }
    if files.files.is_empty() {
        return page.child(line(tr("forge.pr.files.none"), FS_SMALL, muted(), 20.0));
    }
    let total_h = view_h.max(240.0);
    page = page.child(files_toolbar(state, width, key_prefix));
    let narrow = width < 620.0;
    let show_tree = !files.tree_collapsed && !narrow;
    let show_tree_inline = !files.tree_collapsed && narrow;
    let tree_w = if show_tree {
        248.0_f32.min(width * 0.4)
    } else {
        0.0
    };
    let right_w = (width - if show_tree { tree_w + 1.0 } else { 0.0 }).max(160.0);
    let mut right = col().size(Size::Fixed(right_w), Size::Auto);
    let scroll = pr.scroll_offset();
    let mut y = view_top + TOOLBAR_H;
    for (index, view) in files.files.iter().enumerate() {
        let mut block_h = FILE_HEAD_H + 1.0;
        let mut block = col()
            .gap(0.0)
            .child(file_header(state, index, view, right_w, key_prefix));
        if view.expanded {
            let draft_here = pr
                .draft
                .as_ref()
                .is_some_and(|d| d.target == PrDraftTarget::File(view.file.path.clone()));
            if draft_here {
                block = block.child(
                    row()
                        .size(Size::Fixed(right_w), Size::Fixed(DRAFT_H))
                        .child(draft_box(
                            state,
                            right_w,
                            &format!("{key_prefix}pr.filecomment.{index}"),
                            &tr("forge.pr.draft.file_hint"),
                        )),
                );
                block_h += DRAFT_H;
            }
            for thread in pr.threads.iter().filter(|t| t.path == view.file.path) {
                let (card, h) = thread_card(state, thread, right_w, false, key_prefix);
                block = block
                    .child(row().size(Size::Fixed(right_w), Size::Fixed(6.0)))
                    .child(card.size(Size::Fixed(right_w), Size::Fixed(h)));
                block_h += h + 6.0;
            }
            match view.diff.as_ref().map(|d| &d.0) {
                Some(diff) if diff.content_h() > 0.0 => {
                    let top = scroll - (y + block_h);
                    block = block.child(crate::view::inspector::diff::embedded_rows(
                        state,
                        diff,
                        right_w,
                        &format!("{key_prefix}pr.diff.{index}."),
                        top,
                        view_h,
                    ));
                    block_h += diff.content_h();
                }
                _ => {
                    block = block.child(
                        row()
                            .size(Size::Fixed(right_w), Size::Fixed(32.0))
                            .padding(Edges::xy(12.0, 0.0))
                            .align(Align::Center)
                            .child(line(tr("forge.pr.files.no_patch"), FS_SMALL, muted(), 16.0)),
                    );
                    block_h += 32.0;
                }
            }
        }
        y += block_h;
        right = right.child(
            block
                .key(format!("{key_prefix}pr.fileblock.{index}"))
                .size(Size::Fixed(right_w), Size::Fixed(block_h)),
        );
    }
    page = if show_tree {
        page.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(total_h))
                .align(Align::Start)
                .child(pr_tree_sidebar(state, tree_w, total_h, key_prefix))
                .child(
                    row()
                        .size(Size::Fixed(1.0), Size::Fixed(total_h))
                        .fill(divider()),
                )
                .child(right),
        )
    } else if show_tree_inline {
        page.child(pr_tree_sidebar(state, width, 240.0, key_prefix))
            .child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(1.0))
                    .fill(divider()),
            )
            .child(right)
    } else {
        page.child(right)
    };
    page
}
