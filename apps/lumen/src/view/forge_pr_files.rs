//! The Files tab of the pull/merge request page and the review threads shared with the
//! Conversation tab. File diffs are the diff viewer's rows (`inspector::diff::embedded_rows`),
//! built only for the part of the page in view. Sizes: 36px file header, 12px chevron, 14px
//! viewed checkbox, 28px thread header, 18px comment meta line.

use lumen_integrations::forge::{Reaction, ReviewThread, ThreadComment};

use super::forge_pages::{LINE_H, error_box, line, short_stamp};
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{PrDraftTarget, PrFileView, PrLoad, ScmKind};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::{fit_middle, text_width};
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, canvas, divider, edges, fg_text, muted, over,
    yellow,
};
use crate::view::widgets::{ElExt, fixed_label, fixed_label_semibold, is_hovered, spacer};

const FILE_HEAD_H: f32 = 36.0;
const THREAD_HEAD_H: f32 = 28.0;
const META_H: f32 = 18.0;
const BLOCK_GAP: f32 = 8.0;
const DRAFT_H: f32 = 64.0;
const ACTION_H: f32 = 28.0;

fn reaction_word(content: &str) -> &str {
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

/// A row of reaction chips (`+1 2`), 20px high.
pub(super) fn reaction_chips(reactions: &[Reaction]) -> El {
    let mut total = 0.0_f32;
    let mut chips = row().gap(6.0).align(Align::Center);
    for reaction in reactions {
        let text = format!("{} {}", reaction_word(&reaction.content), reaction.count);
        let w = text_width(&text, FS_TINY, false).ceil() + 14.0;
        total += w + 6.0;
        chips = chips.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(20.0))
                .fill(over(t().input, canvas()))
                .radius(10.0)
                .center()
                .label(tr_args(
                    "forge.pr.reactions",
                    &[("n", Arg::Usize(reaction.count as usize))],
                ))
                .child(
                    El::text(text.clone(), FS_TINY, muted())
                        .size(Size::Fixed(w - 12.0), Size::Fixed(16.0)),
                ),
        );
    }
    chips.size(Size::Fixed((total - 6.0).max(0.0)), Size::Fixed(20.0))
}

fn small_button(
    state: &State,
    key: String,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    let w = text_width(label, FS_TINY, true).ceil() + 17.0;
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(w), Size::Fixed(ACTION_H - 4.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .border(t().input, 1.0)
        .radius(RADIUS_SM)
        .center()
        .on_press(on_press)
        .child(
            El::text(label, FS_TINY, fg_text())
                .medium()
                .size(Size::Fixed(w - 16.0), Size::Fixed(16.0)),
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

fn comment_block(comment: &ThreadComment, width: f32) -> (El, f32) {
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
    let react_h = if comment.reactions.is_empty() {
        0.0
    } else {
        26.0
    };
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
    if !comment.reactions.is_empty() {
        block = block.child(
            row()
                .size(Size::Fixed(width - 24.0), Size::Fixed(26.0))
                .padding(edges(0.0, 6.0, 0.0, 0.0))
                .child(reaction_chips(&comment.reactions)),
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
    let resolve_w = if thread.can_resolve {
        text_width(&resolve_label, FS_TINY, true).ceil() + 17.0
    } else {
        0.0
    };
    let toggle_inner = width
        - 2.0
        - if thread.can_resolve {
            resolve_w + 20.0
        } else {
            0.0
        }
        - 20.0;
    let place_w = (toggle_inner - 12.0 - 8.0 - status_w - 8.0 - outdated_w).max(30.0);
    let id = thread.id.clone();
    let toggle_w = width
        - 2.0
        - if thread.can_resolve {
            resolve_w + 20.0
        } else {
            0.0
        };
    let mut toggle = row()
        .button(key.clone(), label)
        .checked(open)
        .size(Size::Fixed(toggle_w), Size::Fixed(THREAD_HEAD_H))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .padding(Edges::xy(10.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.pr_toggle_thread(&id))
        .child(El::icon(
            icons::svg(if open {
                AppIcon::ChevronDown
            } else {
                AppIcon::ChevronRight
            }),
            12.0,
            muted(),
        ));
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
        .padding(edges(0.0, 0.0, 8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(toggle);
    if thread.can_resolve {
        let id = thread.id.clone();
        head = head.child(small_button(
            state,
            format!("{key}.resolve"),
            &resolve_label,
            move |s: &mut State| s.pr_resolve_thread(&id),
        ));
    }
    let mut h = THREAD_HEAD_H + 2.0;
    let mut body = col().size(Size::Fixed(width - 2.0), Size::Auto).gap(0.0);
    if open {
        for comment in &thread.comments {
            let (block, bh) = comment_block(comment, width - 2.0);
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
            body = body.child(
                row()
                    .size(Size::Fixed(width - 2.0), Size::Fixed(ACTION_H + 4.0))
                    .padding(edges(12.0, 0.0, 12.0, 4.0))
                    .child(small_button(
                        state,
                        format!("{key}.reply"),
                        &tr("forge.pr.threads.reply"),
                        move |s: &mut State| s.pr_open_draft(PrDraftTarget::Thread(id.clone())),
                    )),
            );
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
    for thread in &pr.threads {
        let (card, h) = thread_card(state, thread, width, true, key_prefix);
        page = page
            .child(card.size(Size::Fixed(width), Size::Fixed(h)))
            .child(row().size(Size::Fixed(width), Size::Fixed(BLOCK_GAP)));
    }
    page
}

fn status_word(status: &str) -> String {
    tr(match status {
        "added" => "forge.pr.files.added",
        "removed" | "deleted" => "forge.pr.files.removed",
        "renamed" => "forge.pr.files.renamed",
        "copied" => "forge.pr.files.copied",
        _ => "forge.pr.files.modified",
    })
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

fn file_header(state: &State, index: usize, view: &PrFileView, width: f32, key_prefix: &str) -> El {
    let file = &view.file;
    let viewed = state.forge_pr().files.viewed.contains(&file.path);
    let key = format!("{key_prefix}pr.file.{index}");
    let hovered = is_hovered(state, &format!("{key}.toggle"));
    let toggle_label = tr_args(
        if view.expanded {
            "forge.pr.files.collapse"
        } else {
            "forge.pr.files.expand"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let plus = format!("+{}", file.additions);
    let minus = format!("\u{2212}{}", file.deletions);
    let plus_w = text_width(&plus, FS_TINY, false).ceil() + 1.0;
    let minus_w = text_width(&minus, FS_TINY, false).ceil() + 1.0;
    let viewed_label = tr("forge.pr.files.viewed");
    // Narrow pages keep the box and drop its word (the button keeps its accessible name).
    let wide = width >= 520.0;
    let viewed_w = if wide {
        text_width(&viewed_label, FS_TINY, false).ceil() + 1.0
    } else {
        0.0
    };
    let comment_label = tr_args("forge.pr.files.comment", &[("path", Arg::Str(&file.path))]);
    let right_w =
        plus_w + minus_w + 24.0 + 14.0 + if wide { 6.0 } else { 0.0 } + viewed_w + 8.0 + 4.0 * 8.0;
    let status = status_word(&file.status);
    let status_w = text_width(&status, FS_TINY, false).ceil() + 1.0;
    let toggle_w = (width - right_w - 24.0).max(120.0);
    let path_budget = (toggle_w - 8.0 - 12.0 - status_w - 16.0 - 8.0).max(40.0);
    let shown = file.path.clone();
    let comment_path = file.path.clone();
    let viewed_path_label = tr_args(
        if viewed {
            "forge.pr.files.unmark_viewed"
        } else {
            "forge.pr.files.mark_viewed"
        },
        &[("path", Arg::Str(&file.path))],
    );
    let viewed_hover = is_hovered(state, &format!("{key}.viewed"));
    row()
        .size(Size::Fixed(width), Size::Fixed(FILE_HEAD_H))
        .fill(over(t().input, canvas()))
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            row()
                .button(format!("{key}.toggle"), toggle_label)
                .checked(view.expanded)
                .size(
                    Size::Fixed(width - right_w - 24.0),
                    Size::Fixed(FILE_HEAD_H - 4.0),
                )
                .fill(if hovered {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .padding(Edges::xy(4.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .on_press(move |s: &mut State| s.pr_toggle_file(index))
                .child(El::icon(
                    icons::svg(if view.expanded {
                        AppIcon::ChevronDown
                    } else {
                        AppIcon::ChevronRight
                    }),
                    12.0,
                    muted(),
                ))
                .child(
                    El::text(
                        status.clone(),
                        FS_TINY,
                        git_color(status_kind(&file.status)),
                    )
                    .size(Size::Fixed(status_w), Size::Fixed(16.0)),
                )
                .child(fixed_label(
                    &fit_middle(&shown, FS_SMALL, path_budget, false),
                    FS_SMALL,
                    fg_text(),
                    16.0,
                )),
        )
        .child(spacer())
        .child(
            El::text(plus, FS_TINY, git_color(ScmKind::Added))
                .size(Size::Fixed(plus_w), Size::Fixed(16.0)),
        )
        .child(
            El::text(minus, FS_TINY, git_color(ScmKind::Deleted))
                .size(Size::Fixed(minus_w), Size::Fixed(16.0)),
        )
        .child(
            row()
                .button(format!("{key}.comment"), comment_label)
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .fill(if is_hovered(state, &format!("{key}.comment")) {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .center()
                .on_press(move |s: &mut State| {
                    s.pr_open_draft(PrDraftTarget::File(comment_path.clone()))
                })
                .child(El::icon(icons::svg(AppIcon::MessageSquare), 14.0, muted())),
        )
        .child(
            row()
                .button(format!("{key}.viewed"), viewed_path_label)
                .role("checkbox")
                .checked(viewed)
                .size(
                    Size::Fixed(14.0 + if wide { 6.0 + viewed_w } else { 0.0 } + 8.0),
                    Size::Fixed(24.0),
                )
                .fill(if viewed_hover {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM)
                .padding(Edges::xy(4.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .on_press(move |s: &mut State| s.pr_toggle_viewed(index))
                .child(
                    row()
                        .size(Size::Fixed(14.0), Size::Fixed(14.0))
                        .border(if viewed { t().primary } else { t().input }, 1.0)
                        .fill(if viewed {
                            t().primary
                        } else {
                            Color::TRANSPARENT
                        })
                        .radius(3.0)
                        .center()
                        .child(if viewed {
                            El::icon(icons::svg(AppIcon::Check), 10.0, t().primary_foreground)
                        } else {
                            row().size(Size::Fixed(10.0), Size::Fixed(10.0))
                        }),
                )
                .then_if(wide, |el| {
                    el.child(fixed_label(&viewed_label, FS_TINY, muted(), 16.0))
                }),
        )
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
    let (added, removed) = files.totals();
    let summary = format!(
        "{} · +{added} \u{2212}{removed}",
        tr_args(
            "forge.pr.files.summary",
            &[
                ("viewed", Arg::Usize(state.pr_viewed_count())),
                ("total", Arg::Usize(files.files.len())),
            ],
        )
    );
    page = page.child(
        row()
            .key(format!("{key_prefix}pr.files.summary"))
            .heading(2)
            .label(summary.clone())
            .size(Size::Fixed(width), Size::Fixed(34.0))
            .align(Align::Center)
            .child(fixed_label_semibold(&summary, FS_SMALL, fg_text(), 18.0)),
    );
    let scroll = pr.scroll_offset();
    let mut y = view_top + 34.0;
    for (index, view) in files.files.iter().enumerate() {
        let mut block_h = FILE_HEAD_H;
        let mut block = col()
            .gap(0.0)
            .child(file_header(state, index, view, width, key_prefix));
        if view.expanded {
            let draft_here = pr
                .draft
                .as_ref()
                .is_some_and(|d| d.target == PrDraftTarget::File(view.file.path.clone()));
            if draft_here {
                block = block.child(row().size(Size::Fixed(width), Size::Fixed(DRAFT_H)).child(
                    draft_box(
                        state,
                        width,
                        &format!("{key_prefix}pr.filecomment.{index}"),
                        &tr("forge.pr.draft.file_hint"),
                    ),
                ));
                block_h += DRAFT_H;
            }
            for thread in pr.threads.iter().filter(|t| t.path == view.file.path) {
                let (card, h) = thread_card(state, thread, width, false, key_prefix);
                block = block
                    .child(row().size(Size::Fixed(width), Size::Fixed(6.0)))
                    .child(card.size(Size::Fixed(width), Size::Fixed(h)));
                block_h += h + 6.0;
            }
            match view.diff.as_ref().map(|d| &d.0) {
                Some(diff) if diff.content_h() > 0.0 => {
                    let top = scroll - (y + block_h);
                    block = block.child(crate::view::inspector::diff::embedded_rows(
                        state,
                        diff,
                        width,
                        &format!("{key_prefix}pr.diff.{index}."),
                        top,
                        view_h,
                    ));
                    block_h += diff.content_h();
                }
                _ => {
                    block = block.child(
                        row()
                            .size(Size::Fixed(width), Size::Fixed(32.0))
                            .padding(Edges::xy(12.0, 0.0))
                            .align(Align::Center)
                            .child(line(tr("forge.pr.files.no_patch"), FS_SMALL, muted(), 16.0)),
                    );
                    block_h += 32.0;
                }
            }
        }
        y += block_h + BLOCK_GAP;
        page = page
            .child(
                block
                    .key(format!("{key_prefix}pr.fileblock.{index}"))
                    .size(Size::Fixed(width), Size::Fixed(block_h)),
            )
            .child(row().size(Size::Fixed(width), Size::Fixed(BLOCK_GAP)));
    }
    page
}
