//! Review threads and their comments.

use super::*;
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XS, edges, fg_text, yellow,
};
use crate::view::widgets::line_label;

pub(in crate::view) fn reaction_word(content: &str) -> &str {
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
pub(super) const HEAD_PAD: f32 = SPACE_MD;

pub(super) const HEAD_GAP: f32 = SPACE_XS;

pub(super) fn comment_block(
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
    let reactions = super::super::forge_pr_edit::reaction_bar(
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
        .padding(edges(SPACE_LG, SPACE_XS, SPACE_LG, SPACE_XS))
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
                .padding(edges(0.0, SPACE_SM, 0.0, 0.0))
                .child(bar),
        );
    }
    (block, h)
}

/// One review thread card and its height. `show_path` names the file in the header (the
/// Conversation tab lists threads of every file).
pub(in crate::view) fn thread_card(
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
    let status_w = text_width(&status, FS_CAPTION, true).ceil() + 1.0;
    let outdated = thread.outdated.then(|| tr("forge.pr.threads.outdated"));
    let outdated_w = outdated.as_ref().map_or(0.0, |text| {
        text_width(text, FS_CAPTION, false).ceil() + 1.0 + 8.0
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
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(open)
                .size(Size::Fixed(toggle_w), Size::Fixed(THREAD_HEAD_H))
                .padding(Edges::xy(HEAD_PAD, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(crate::view::widgets::disclosure_chevron(
                    chev_key,
                    open,
                    ICON_SM,
                    muted(),
                )),
            move |s: &mut State| s.pr_toggle_thread(&id),
        );
    if !place.is_empty() {
        toggle = toggle.child(line_label(
            &fit_middle(&place, FS_CAPTION, place_w, false),
            FS_CAPTION,
            muted(),
        ));
    }
    toggle = toggle.child(
        El::text(status, FS_CAPTION, status_color)
            .medium()
            .size(Size::Fixed(status_w), Size::Fixed(LINE_H_SMALL)),
    );
    if let Some(text) = outdated {
        toggle = toggle.child(El::text(text.clone(), FS_CAPTION, muted()).size(
            Size::Fixed(text_width(&text, FS_CAPTION, false).ceil() + 1.0),
            Size::Fixed(LINE_H_SMALL),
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
                    .padding(Edges::xy(SPACE_LG, 0.0))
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
                .padding(edges(SPACE_LG, 0.0, SPACE_LG, SPACE_XS))
                .gap(SPACE_MD)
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
pub(in crate::view) fn threads_section(
    state: &State,
    mut page: El,
    width: f32,
    key_prefix: &str,
) -> El {
    let pr = state.forge_pr();
    page = page.child(super::super::forge_pages::heading_row(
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
