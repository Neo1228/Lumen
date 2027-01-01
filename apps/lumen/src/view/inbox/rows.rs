//! One inbox entry: its card, text column and hover action pill.

use super::{inbox_icon, shown_title};
use crate::icons::{self, AppIcon};
use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::text_width;
use crate::view::prelude::*;
use crate::view::text::{fit_text, short_time_ago, wrap_to_width};
use crate::view::theme::{ALPHA_SECONDARY, ALPHA_STRONG, SPACE_2XS, SPACE_MD, SPACE_SM};
use crate::view::theme::{FS_BODY, FS_SMALL, FS_CAPTION, RADIUS_MD, cyan, edges, fg_text, muted, red, yellow};
use crate::view::theme::{ICON_LG, ICON_SM, ICON_XL};
use crate::view::widgets::{fixed_label, is_hovered, sized_label, spacer};
use lumen_core::layout::{
    INBOX_ROW_GAP as INBOX_GAP, INBOX_ROW_PAD as INBOX_PAD, inbox_row_height,
};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_INNER};

/// Inbox row card: borderless, 10px corners, 6px padding; a 16px avatar slot and a column of title
/// (13px/20px, semibold unread, medium read, full colour either way) with the age at its end (12px
/// medium at 60%), a two-line 13px preview at 80%, then an 11px muted context line, 2px apart.
/// Hover paints the sidebar card wash; read toggle and Clear are the hover action pill that covers
/// the age (4px from the top, 6px from the right, 20px ghost buttons in a bordered pill).
pub(super) fn inbox_row(
    state: &State,
    index: usize,
    entry: &crate::state::InboxEntry,
    content_w: f32,
    key_prefix: &str,
    now: u64,
) -> El {
    let kind = if entry.kind.is_empty() {
        "event"
    } else {
        entry.kind.as_str()
    };
    let entry_id = entry.id();
    let row_key = format!("{key_prefix}inbox.entry.{index}");
    let open_key = format!("{key_prefix}inbox.open.{index}");
    let toggle_key = format!("{key_prefix}inbox.toggle.{index}");
    let clear_key = format!("{key_prefix}inbox.clear.{index}");
    let row_hovered = is_hovered(state, &row_key)
        || is_hovered(state, &open_key)
        || is_hovered(state, &toggle_key)
        || is_hovered(state, &clear_key);
    let open_hovered = is_hovered(state, &open_key);
    let toggle_hovered = is_hovered(state, &toggle_key);
    let clear_hovered = is_hovered(state, &clear_key);
    let is_bot = kind == "bot";
    // One leading column for every row, so titles line up whether it holds a bot or an icon.
    let avatar_w = 28.0;
    let inner_w = (content_w - INBOX_PAD * 2.0).max(60.0);
    let text_w = (inner_w - avatar_w - 6.0).max(40.0);
    let (column, column_h) = inbox_text_column(state, entry, kind, text_w, now, row_hovered);
    let row_h = INBOX_PAD * 2.0 + column_h;
    let avatar_icon = inbox_icon(kind);
    let pill = inbox_action_pill(
        state,
        entry,
        index,
        inner_w,
        row_hovered,
        (open_key, open_hovered),
        (toggle_key, toggle_hovered),
        (clear_key, clear_hovered),
    );
    crate::view::widgets::press::Pressable::new(
        row_key,
        tr_args(
            if entry.read {
                "korean.inbox.read"
            } else {
                "korean.inbox.unread"
            },
            &[("title", Arg::Str(&shown_title(&entry.title)))],
        ),
    )
    .rest(if row_hovered {
        fg_u8(if t().dark { 14 } else { 11 })
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .role("listitem")
            .size(Size::Grow(1.0), Size::Fixed(row_h))
            .radius(RADIUS_MD)
            .padding(Edges::all(INBOX_PAD))
            .gap(SPACE_SM)
            .align(Align::Start)
            .child(if is_bot {
                crate::view::bot_avatar::avatar("bot-entry", &entry.title, 28.0)
            } else {
                row()
                    .size(Size::Fixed(28.0), Size::Fixed(CONTROL_INNER))
                    .padding(edges(SPACE_SM, SPACE_2XS, 0.0, 0.0))
                    .child(El::icon(
                        icons::svg(avatar_icon),
                        ICON_LG,
                        if entry.read {
                            muted()
                        } else {
                            match kind {
                                "approval" => yellow(),
                                "error" => red(),
                                "agent" => cyan(),
                                _ => fg_text(),
                            }
                        },
                    ))
            })
            .child(column)
            .child(pill),
        move |s: &mut State| s.select_inbox_detail(entry_id),
    )
}

/// Title + age, up to two preview lines and the context line; returns the column and its height.
fn inbox_text_column(
    state: &State,
    entry: &crate::state::InboxEntry,
    kind: &str,
    text_w: f32,
    now: u64,
    row_hovered: bool,
) -> (El, f32) {
    let age = short_time_ago(entry.ts, now);
    let age_w = text_width(&age, FS_SMALL, true);
    let title = fit_text(
        &shown_title(&entry.title),
        FS_BODY,
        (text_w - age_w - 8.0).max(40.0),
        !entry.read,
    );
    let mut preview_lines = if entry.body.trim().is_empty() {
        Vec::new()
    } else {
        wrap_to_width(entry.body.trim(), FS_BODY, text_w, false)
    };
    if preview_lines.len() > 2 {
        let rest = preview_lines.split_off(1).join(" ");
        preview_lines.push(fit_text(&rest, FS_BODY, text_w, false));
    }
    let context = state
        .sessions()
        .iter()
        .find(|session| !entry.session_id.is_empty() && session.id == entry.session_id)
        .map_or(kind, |session| session.title.as_str());
    let context = fit_text(context, FS_CAPTION, (text_w - 12.0 - 6.0).max(40.0), false);
    // The same height `max_inbox_scroll` uses, so the page and its scroll range agree.
    let column_h = inbox_row_height(preview_lines.len()) - INBOX_PAD * 2.0;
    let title_row = row()
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY))
        .gap(SPACE_MD)
        .align(Align::Start)
        .child(sized_label(
            title,
            FS_BODY,
            fg_text(),
            LINE_H_BODY,
            if entry.read {
                FontWeight::Medium
            } else {
                FontWeight::SemiBold
            },
        ))
        .child(spacer())
        .child(
            El::text(
                age,
                FS_SMALL,
                if row_hovered {
                    Color::TRANSPARENT
                } else {
                    fg_u8(ALPHA_SECONDARY)
                },
            )
            .medium()
            .size(Size::Fixed(age_w + 1.0), Size::Fixed(LINE_H_BODY)),
        );
    let mut column = col()
        .size(Size::Grow(1.0), Size::Fixed(column_h))
        .gap(INBOX_GAP)
        .child(title_row);
    for line in &preview_lines {
        column = column.child(fixed_label(line, FS_BODY, fg_u8(ALPHA_STRONG), LINE_H_BODY));
    }
    column = column.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(El::icon(icons::svg(inbox_icon(kind)), ICON_SM, muted()))
            .child(fixed_label(&context, FS_CAPTION, muted(), LINE_H_SMALL)),
    );
    (column, column_h)
}

/// The hover action pill: always laid out, but its buttons carry no key, focus or press handler
/// until the row is hovered. Read/unread, then clear: 20px ghost buttons 2px apart.
#[allow(
    clippy::too_many_arguments,
    reason = "each action carries its key and hover state from the row"
)]
fn inbox_action_pill(
    state: &State,
    entry: &crate::state::InboxEntry,
    index: usize,
    inner_w: f32,
    pill_visible: bool,
    (open_key, _): (String, bool),
    (toggle_key, _): (String, bool),
    (clear_key, _): (String, bool),
) -> El {
    let toggle_label = if entry.read {
        tr("inbox.mark_unread")
    } else {
        tr("inbox.mark_read")
    };
    let pill_w = 20.0 * 3.0 + 2.0 * 2.0 + 2.0;
    row()
        .size(Size::Fixed(pill_w), Size::Fixed(CONTROL_COMPACT))
        .absolute(inner_w - pill_w, 4.0 - INBOX_PAD)
        .padding(Edges::all(HAIRLINE))
        .gap(SPACE_2XS)
        .fill(if pill_visible {
            t().surface_raised
        } else {
            Color::TRANSPARENT
        })
        .border(
            if pill_visible {
                t().border
            } else {
                Color::TRANSPARENT
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .child(pill_button(
            state,
            open_key,
            || tr_args("inbox.open_source", &[("title", Arg::Str(&entry.title))]),
            AppIcon::ArrowRight,
            false,
            pill_visible,
            move |s: &mut State| s.select_inbox_entry(index),
        ))
        .child(pill_button(
            state,
            toggle_key,
            || {
                tr_args(
                    "inbox.toggle_aria",
                    &[
                        ("action", Arg::Str(&toggle_label)),
                        ("title", Arg::Str(&entry.title)),
                    ],
                )
            },
            if entry.read {
                AppIcon::MarkUnread
            } else {
                AppIcon::Check
            },
            false,
            pill_visible,
            move |s: &mut State| s.toggle_inbox_unread(index),
        ))
        .child(pill_button(
            state,
            clear_key,
            || tr_args("inbox.clear_aria", &[("title", Arg::Str(&entry.title))]),
            AppIcon::Close,
            false,
            pill_visible,
            move |s: &mut State| {
                s.clear_inbox_entry(index);
            },
        ))
}

/// One 20px hover action of the inbox row pill; the label is only built when the pill shows.
fn pill_button(
    state: &State,
    key: String,
    label: impl FnOnce() -> String,
    icon: AppIcon,
    filled: bool,
    pill_visible: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    crate::view::widgets::icon_pill_button(
        state,
        key,
        label,
        icon,
        ICON_XL,
        pill_visible,
        filled,
        press,
    )
}
