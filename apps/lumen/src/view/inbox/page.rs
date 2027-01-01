//! The page itself: header actions, filters, the list by bucket and the detail card.

use super::paired::paired_clients_section;
use super::rows::inbox_row;
use super::{inbox_bucket, inbox_icon, shown_title};
use crate::icons::{self, AppIcon};
use crate::state::{InboxFilter, ScrollRegion, SettingsField};
use crate::view::i18n::{tr, tr_args};
use crate::view::page::{page_column, scrollable_page};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, ICON_XL, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, ROW_DETAIL_H, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, cyan,
    dim, divider, edges, fg_body, fg_text, muted, yellow,
};
use crate::view::widgets::empty_state;
use crate::view::widgets::{
    blank, fixed_label, fixed_label_medium, hairline, segment_group, segment_group_height,
    small_button, spacer,
};
use lumen_core::layout::{INBOX_ROW_SPACER_H, INBOX_SCROLL_STEP};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

/// Room a header action needs for its label in the weight the button paints.
fn action_width(label: &str) -> f32 {
    crate::view::text::text_width_px_weight(label, FS_SMALL, FontWeight::Medium).ceil() + 24.0
}

pub(in crate::view) fn inbox_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let (mut page, content_w) = page_column(main_w, height);
    let actions = header_actions(state, key_prefix);
    // The page header carries the title and the section headers carry the counts; this row holds
    // only the actions, and is left out when there are none.
    let has_actions = !actions.is_empty();
    let actions_row = row()
        .key(format!("{key_prefix}inbox.actions"))
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_LARGE))
        .align(Align::Center)
        .gap(SPACE_MD)
        .padding(Edges::xy(SPACE_XS, 0.0))
        .child(spacer())
        .children(actions);
    if has_actions {
        page = page.child(actions_row).child(hairline(divider(), 1.0));
    }
    if !state.inbox().is_empty() {
        page = page.child(filter_row(state, content_w, key_prefix));
    }
    if state.inbox().is_empty() {
        page = page.child(empty_state(
            &tr("inbox.empty_title"),
            &tr("inbox.empty_detail"),
            None,
            content_w,
            240.0,
        ));
        let viewport = scrollable_page(
            state,
            Some(ScrollRegion::Inbox),
            page,
            state.scroll().inbox_scroll as f32 * INBOX_SCROLL_STEP,
            content_w,
            height,
            main_w,
        );
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .align(Align::Start)
            .justify(Justify::Center)
            .child(viewport);
    }
    let query = state
        .settings_ui()
        .text(SettingsField::InboxSearch)
        .trim()
        .to_lowercase();
    page = page.child(
        row()
            .key(format!("{key_prefix}inbox.search"))
            // The field and 8px under it, clear of the detail card.
            .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
            .child(crate::view::settings::fields::search_field(
                state,
                key_prefix,
                SettingsField::InboxSearch,
                "settings_a.inbox.search_placeholder",
                content_w.max(120.0),
                36.0,
            )),
    );
    let entries = matching_entries(state, &query);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let stacked = content_w < 620.0;
    let left_w = if stacked {
        content_w
    } else {
        ((content_w * 0.56).round()).clamp(260.0, (content_w - 200.0).max(260.0))
    };
    let right_w = if stacked {
        content_w
    } else {
        (content_w - left_w - 12.0).max(180.0)
    };
    let body_h = (height - 238.0).max(240.0);
    let list_h = if stacked {
        (body_h - 230.0).max(150.0)
    } else {
        body_h
    };
    let detail_h = if stacked { 222.0 } else { body_h };
    let mut left = inbox_list(state, entries, &query, (left_w, list_h, now), key_prefix);
    let (paired, _) = paired_clients_section(state, left_w, now);
    left = left.child(paired);
    let detail = detail_card(state, (right_w, detail_h), key_prefix);
    let body = if stacked {
        col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .gap(SPACE_MD)
            .child(left)
            .child(detail)
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .align(Align::Start)
            .gap(SPACE_LG)
            .child(left)
            .child(detail)
    };
    page = page.child(body);
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(page)
}

/// Mark all read and clear completed, when there is something for them to do.
fn header_actions(state: &State, key_prefix: &str) -> Vec<El> {
    let unread = state.unread_count();
    let has_read = state.inbox().iter().any(|entry| entry.read);
    // Visible actions with the widths `small_button` gives them (a longer label grows the pill).
    let mut actions: Vec<El> = Vec::new();
    if !state.inbox().is_empty() && unread > 0 {
        let label = tr("inbox.mark_all_read");
        let key = format!("{key_prefix}inbox.readall");
        let w = 96.0_f32.max(action_width(&label));
        actions.push(
            small_button(state, &label, &key, w).on_press(|s: &mut State| s.mark_all_inbox_read()),
        );
    }
    if has_read {
        let label = tr("settings_a.inbox.clear_completed");
        let key = format!("{key_prefix}inbox.clearread");
        let w = 108.0_f32.max(action_width(&label));
        actions.push(
            small_button(state, &label, &key, w).on_press(|s: &mut State| {
                s.clear_read_inbox();
            }),
        );
    }
    actions
}

/// The filter chips.
fn filter_row(state: &State, content_w: f32, key_prefix: &str) -> El {
    let active = state.inbox_filter();
    let labels = InboxFilter::ALL.map(|filter| lumen_i18n::tr_source(filter.label()));
    let options: Vec<(&str, &str, bool, InboxFilter)> = InboxFilter::ALL
        .iter()
        .zip(&labels)
        .map(|(filter, label)| (label.as_str(), filter.key(), active == *filter, *filter))
        .collect();
    // Narrow panes wrap the chips, so the row is as tall as the group.
    let filters_h = segment_group_height(&options, content_w, true) + 8.0;

    row()
        .key(format!("{key_prefix}inbox.filters"))
        .size(Size::Grow(1.0), Size::Fixed(filters_h.max(CONTROL_LARGE)))
        .align(Align::Center)
        .child(segment_group(
            state,
            &tr("inbox.filter_aria"),
            &options,
            content_w,
            &format!("{key_prefix}inbox.filter."),
            true,
            |s: &mut State, filter: InboxFilter| s.set_inbox_filter(filter),
        ))
}

/// The entries whose title, body or kind contain the search text.
fn matching_entries<'a>(
    state: &'a State,
    query: &str,
) -> Vec<(usize, &'a crate::state::InboxEntry)> {
    state
        .inbox_filtered()
        .into_iter()
        .filter(|(_, e)| {
            query.is_empty()
                || e.title.to_lowercase().contains(query)
                || e.body.to_lowercase().contains(query)
                || e.kind.to_lowercase().contains(query)
        })
        .collect()
}

/// The entries grouped by how urgent they are.
fn inbox_list(
    state: &State,
    entries: Vec<(usize, &crate::state::InboxEntry)>,
    query: &str,
    (left_w, list_h, now): (f32, f32, u64),
    key_prefix: &str,
) -> El {
    let mut left = col()
        .key(format!("{key_prefix}inbox.list"))
        .role("list")
        .label(tr("inbox.list_aria"))
        .size(Size::Fixed(left_w), Size::Fixed(list_h))
        .gap(0.0)
        .clip();
    const BUCKET_H: f32 = CONTROL_COMPACT;
    let bucket_counts = [
        entries.iter().filter(|(_, e)| inbox_bucket(e) == 0).count(),
        entries.iter().filter(|(_, e)| inbox_bucket(e) == 1).count(),
        entries.iter().filter(|(_, e)| inbox_bucket(e) == 2).count(),
    ];
    let has_entries = !entries.is_empty();
    let mut bucket_entries = entries;
    bucket_entries.sort_by_key(|(index, entry)| {
        let bucket = inbox_bucket(entry);
        (bucket, *index)
    });
    left = working_group(state, left, left_w, key_prefix);
    let mut current_bucket: Option<u8> = None;
    for (index, entry) in bucket_entries {
        let bucket = inbox_bucket(entry);
        if current_bucket != Some(bucket) {
            current_bucket = Some(bucket);
            let (key, label, color) = match bucket {
                0 => (
                    "needs_you",
                    tr("settings_a.inbox.bucket.attention"),
                    yellow(),
                ),
                1 => ("unread", tr("settings_a.inbox.bucket.unread"), fg_text()),
                _ => ("read", tr("settings_a.inbox.bucket.earlier"), muted()),
            };
            let count = bucket_counts[bucket as usize];
            left = left.child(
                row()
                    .key(format!("{key_prefix}inbox.bucket.{key}"))
                    .heading(2)
                    .label(label.clone())
                    .size(Size::Grow(1.0), Size::Fixed(BUCKET_H))
                    .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                    .align(Align::End)
                    .gap(SPACE_SM)
                    .child(
                        El::text(label, FS_SMALL, color)
                            .semibold()
                            .fit_content()
                            .height(Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text(count.to_string(), FS_CAPTION, dim())
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    ),
            );
        }
        let row_el = inbox_row(state, index, entry, left_w, key_prefix, now);
        left = left.child(row_el).child(blank(INBOX_ROW_SPACER_H));
    }
    if !has_entries {
        left = left.child(
            col()
                .size(Size::Fixed(left_w), Size::Fixed(180.0))
                .center()
                .gap(SPACE_MD)
                .child(El::icon(icons::svg(AppIcon::Search), ICON_XL, muted()))
                .child(
                    El::text(
                        tr_args("inbox.filter_none", &[("filter", Arg::Str(query))]),
                        FS_BODY,
                        fg_text(),
                    )
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(LINE_H_BODY)),
                )
                .child(
                    small_button(
                        state,
                        &tr("inbox.show_all"),
                        &format!("{key_prefix}inbox.filter.reset"),
                        76.0,
                    )
                    .on_press(|s: &mut State| {
                        s.set_inbox_filter(InboxFilter::All);
                        s.inbox_clear_search();
                    }),
                ),
        );
    }
    left
}

/// The selected entry with its quick replies, or a prompt to pick one.
fn detail_card(state: &State, (right_w, detail_h): (f32, f32), key_prefix: &str) -> El {
    let mut detail = col()
        .key(format!("{key_prefix}inbox.detail"))
        .role("region")
        .label(tr("settings_a.inbox.activity_title"))
        .size(Size::Fixed(right_w), Size::Fixed(detail_h))
        .padding(Edges::all(SPACE_LG))
        .gap(SPACE_MD)
        .radius(RADIUS_MD)
        .fill(t().surface_raised)
        .border(t().border, 1.0)
        .clip();
    if let Some(entry) = state.inbox_selected_entry() {
        let is_bot = entry.kind == "bot";
        let head = row()
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(CONTROL_LARGE))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(if is_bot {
                crate::view::bot_avatar::avatar("bot-entry", &entry.title, 28.0)
            } else {
                El::icon(
                    icons::svg(inbox_icon(entry.kind.as_str())),
                    ICON_XL,
                    muted(),
                )
            })
            .child(
                El::text(
                    fit_text(&shown_title(&entry.title), FS_BODY, right_w - 100.0, true),
                    FS_BODY,
                    fg_text(),
                )
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
            );
        let status_text = match inbox_bucket(entry) {
            0 => tr("settings_a.inbox.bucket.attention"),
            1 => tr("settings_a.inbox.bucket.unread"),
            _ => tr("settings_a.inbox.bucket.earlier"),
        };
        let chip = if is_bot {
            format!("#{}", entry.id())
        } else {
            tr("settings_a.inbox.item_chip")
        };
        let assignee_fallback = tr("settings_a.inbox.agent");
        detail = detail
            .child(head)
            .child(
                row()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(CONTROL_COMPACT))
                    .align(Align::Center)
                    .gap(SPACE_MD)
                    .child(
                        El::text(chip, FS_CAPTION, cyan())
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    )
                    .child(
                        El::text(
                            tr_args(
                                "settings_a.inbox.status_value",
                                &[
                                    ("label", Arg::Str(&tr("settings_a.inbox.status_label"))),
                                    ("value", Arg::Str(&status_text)),
                                ],
                            ),
                            FS_SMALL,
                            muted(),
                        )
                        .fit_content()
                        .height(Size::Fixed(LINE_H_BODY)),
                    ),
            )
            .child(
                El::text(
                    format!(
                        "{}: {} · {}",
                        tr("settings_a.inbox.assignee_label"),
                        if is_bot {
                            entry.title.as_str()
                        } else {
                            assignee_fallback.as_str()
                        },
                        tr("settings_a.bot_new.host_this")
                    ),
                    FS_SMALL,
                    muted(),
                )
                .size(Size::Fixed(right_w - 28.0), Size::Fixed(LINE_H_SMALL)),
            );
        if !entry.body.trim().is_empty() {
            let lines = wrap_to_width(entry.body.trim(), FS_BODY, right_w - 28.0, false);
            for line in lines.into_iter().take(4) {
                detail = detail.child(fixed_label(&line, FS_BODY, fg_body(), LINE_H_BODY));
            }
        }
        detail = detail.children(reply_rows(state, right_w, key_prefix));
    } else {
        detail = detail
            .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
            .child(
                col()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(160.0))
                    .center()
                    .gap(SPACE_MD)
                    .child(El::icon(icons::svg(AppIcon::Inbox), ICON_XL, muted()))
                    .children(
                        wrap_to_width(&tr("shell_ux.inbox.pick"), FS_BODY, right_w - 44.0, false)
                            .into_iter()
                            .map(|line| {
                                El::text(line, FS_BODY, muted())
                                    .medium()
                                    .fit_content()
                                    .height(Size::Fixed(20.0))
                            }),
                    ),
            )
            .child(row().size(Size::Grow(1.0), Size::Grow(1.0)));
    }
    detail
}

/// Quick replies, the reply field and the way into the session.
fn reply_rows(state: &State, right_w: f32, key_prefix: &str) -> Vec<El> {
    vec![
        row().size(Size::Grow(1.0), Size::Grow(1.0)),
        El::text(tr("settings_a.inbox.quick_replies"), FS_SMALL, muted())
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(LINE_H_SMALL)),
        row()
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(CONTROL))
            .align(Align::Center)
            .gap(SPACE_SM)
            .child({
                let reply = tr("settings_a.inbox.quick_ok");
                small_button(state, &reply, &format!("{key_prefix}inbox.quick.ok"), 96.0).on_press(
                    move |s: &mut State| {
                        s.inbox_quick_reply(&reply);
                    },
                )
            })
            .child({
                let reply = tr("settings_a.inbox.quick_more");
                small_button(
                    state,
                    &reply,
                    &format!("{key_prefix}inbox.quick.more"),
                    128.0,
                )
                .on_press(move |s: &mut State| {
                    s.inbox_quick_reply(&reply);
                })
            }),
        row()
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(CONTROL_LARGE))
            .align(Align::Center)
            .gap(SPACE_SM)
            .child(text_field(
                state,
                key_prefix,
                SettingsField::InboxReply,
                "settings_a.inbox.reply_placeholder",
                (right_w - 28.0 - 78.0).max(90.0),
            ))
            .child(
                crate::view::widgets::press::Pressable::new(
                    format!("{key_prefix}inbox.reply.send"),
                    tr("settings_a.inbox.send"),
                )
                .rest(t().accent)
                .build(
                    row()
                        .size(Size::Fixed(68.0), Size::Fixed(CONTROL))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(tr("settings_a.inbox.send"), FS_SMALL, t().on_accent).medium(),
                        ),
                    |s: &mut State| s.inbox_send_reply(),
                ),
            ),
        row()
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(CONTROL))
            .justify(Justify::End)
            .child(action_button(
                state,
                key_prefix,
                "inbox.open.session",
                "automations.run.open",
                |s| s.inbox_open_selected(),
            )),
    ]
}

/// Chats whose turn is running now: not an inbox entry, but the first thing people look for.
fn working_group(state: &State, mut list: El, width: f32, key_prefix: &str) -> El {
    let working: Vec<(usize, String)> = state
        .sessions()
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            state.session_state(*index) == Some(crate::state::AgentMarkState::Working)
        })
        .map(|(index, session)| (index, State::display_session_title(&session.title)))
        .collect();
    if working.is_empty() {
        return list;
    }
    let label = tr("settings_a.inbox.bucket.working");
    list = list.child(
        row()
            .key(format!("{key_prefix}inbox.bucket.working"))
            .heading(2)
            .label(label.clone())
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
            .align(Align::End)
            .gap(SPACE_SM)
            .child(fixed_label_medium(
                &label,
                FS_SMALL,
                fg_text(),
                LINE_H_SMALL,
            ))
            .child(fixed_label(
                &working.len().to_string(),
                FS_CAPTION,
                dim(),
                LINE_H_SMALL,
            )),
    );
    for (index, title) in working {
        let text = fit_text(&title, FS_SMALL, width - 16.0, false);
        list = list.child(
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}inbox.working.{index}"),
                title,
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(fixed_label(&text, FS_SMALL, fg_text(), LINE_H_SMALL)),
                move |s: &mut State| s.select_session(index),
            ),
        );
    }
    list
}
