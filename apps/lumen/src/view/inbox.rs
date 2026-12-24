//! The Inbox page: notification rows with read/clear actions.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{InboxFilter, ScrollRegion, SettingsField};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::text_width;
use crate::view::page::{page_column, scrollable_page};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::text::{fit_text, short_time_ago, wrap_to_width};
use crate::view::theme::{ALPHA_SECONDARY, ALPHA_STRONG, ICON_2XL, LINE_H_SMALL};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_LG, cyan, dim, divider, edges, fg_body, fg_text,
    muted, red, yellow,
};
use crate::view::theme::{ICON_LG, ICON_MD, ICON_SM, ICON_XL, RADIUS_SM};
use crate::view::widgets::{
    blank, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    segment_group, segment_group_height, sized_label, small_button, spacer,
};
use lumen_framework::FontWeight;

pub(super) fn inbox_page(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let (mut page, content_w) = page_column(state, main_w, height);
    let unread = state.unread_count();
    let summary = if unread == 0 {
        tr("inbox.no_unread")
    } else {
        tr_args("inbox.unread_n", &[("n", Arg::Usize(unread))])
    };
    let has_read = state.inbox().iter().any(|entry| entry.read);
    let summary_color = {
        // The raw link blue is dark on black: lift it toward the foreground (dark only).
        if unread > 0 {
            crate::theme_tokens::mix(cyan(), t().foreground, if t().dark { 60.0 } else { 100.0 })
        } else {
            dim()
        }
    };
    // Visible actions with the widths `small_button` gives them (a longer label grows the pill).
    let mut actions: Vec<El> = Vec::new();
    if !state.inbox().is_empty() && unread > 0 {
        let label = tr("inbox.mark_all_read");
        let key = format!("{key_prefix}inbox.readall");
        let w = 96.0_f32.max(text_width(&label, FS_SMALL, false) + 9.0);
        actions.push(
            small_button(state, &label, &key, w).on_press(|s: &mut State| s.mark_all_inbox_read()),
        );
    }
    if has_read {
        let label = tr("settings_a.inbox.clear_completed");
        let key = format!("{key_prefix}inbox.clearread");
        let w = 108.0_f32.max(text_width(&label, FS_SMALL, false) + 9.0);
        actions.push(
            small_button(state, &label, &key, w).on_press(|s: &mut State| {
                s.clear_read_inbox();
            }),
        );
    }
    // The page header carries the title; this row holds the unread summary and the actions.
    page = page.child(
        row()
            .key(format!("{key_prefix}inbox.actions"))
            .size(Size::Grow(1.0), Size::Fixed(32.0))
            .align(Align::Center)
            .gap(10.0)
            .padding(Edges::xy(4.0, 0.0))
            .child(fixed_label_medium(&summary, FS_LABEL, summary_color, 17.0))
            .child(spacer())
            .children(actions),
    );
    page = page.child(hairline(divider(), 1.0));
    if !state.inbox().is_empty() {
        let active = state.inbox_filter();
        let labels = InboxFilter::ALL.map(|filter| crate::state::i18n::tr_source(filter.label()));
        let options: Vec<(&str, &str, bool, InboxFilter)> = InboxFilter::ALL
            .iter()
            .zip(&labels)
            .map(|(filter, label)| (label.as_str(), filter.key(), active == *filter, *filter))
            .collect();
        // Narrow panes wrap the chips, so the row is as tall as the group.
        let filters_h = segment_group_height(&options, content_w, true) + 8.0;
        page = page.child(
            row()
                .key(format!("{key_prefix}inbox.filters"))
                .size(Size::Grow(1.0), Size::Fixed(filters_h.max(38.0)))
                .align(Align::Center)
                .child(segment_group(
                    state,
                    &tr("inbox.filter_aria"),
                    &options,
                    content_w,
                    &format!("{key_prefix}inbox.filter."),
                    true,
                    |s: &mut State, filter: InboxFilter| s.set_inbox_filter(filter),
                )),
        );
    }
    if state.inbox().is_empty() {
        page = page.child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(240.0))
                .center()
                // ActivityInboxEmpty.tsx:16 `flex-col items-center gap-1.5 px-6 py-10 text-center`:
                // 20px muted glyph, 13px medium title, 12px muted detail at the app's small line height.
                .gap(6.0)
                .child(El::icon(icons::svg(AppIcon::CheckCheck), ICON_XL, muted()))
                .child(
                    El::text(tr("inbox.empty_title"), FS_BODY, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(19.5)),
                )
                // The paragraph's lines sit together: the column gap is between blocks only.
                .child(
                    col().gap(0.0).align(Align::Center).children(
                        wrap_to_width(
                            &tr("inbox.empty_detail"),
                            FS_SMALL,
                            content_w.min(360.0),
                            false,
                        )
                        .into_iter()
                        .map(|line| {
                            El::text(line, FS_SMALL, muted())
                                .fit_content()
                                .height(Size::Fixed(LINE_H_SMALL))
                        }),
                    ),
                ),
        );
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
            .size(Size::Grow(1.0), Size::Fixed(44.0))
            .child(crate::view::settings::fields::search_field(
                state,
                key_prefix,
                SettingsField::InboxSearch,
                "settings_a.inbox.search_placeholder",
                content_w.max(120.0),
                36.0,
            )),
    );
    let entries: Vec<(usize, &crate::state::InboxEntry)> = state
        .inbox_filtered()
        .into_iter()
        .filter(|(_, e)| {
            query.is_empty()
                || e.title.to_lowercase().contains(&query)
                || e.body.to_lowercase().contains(&query)
                || e.kind.to_lowercase().contains(&query)
        })
        .collect();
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
    let mut left = col()
        .key(format!("{key_prefix}inbox.list"))
        .role("list")
        .label(tr("inbox.list_aria"))
        .size(Size::Fixed(left_w), Size::Fixed(list_h))
        .gap(0.0)
        .clip();
    const BUCKET_H: f32 = 26.0;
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
                    .padding(edges(4.0, 0.0, 4.0, 0.0))
                    .align(Align::End)
                    .gap(6.0)
                    .child(
                        El::text(label, FS_SMALL, color)
                            .semibold()
                            .fit_content()
                            .height(Size::Fixed(17.0)),
                    )
                    .child(
                        El::text(count.to_string(), FS_TINY, dim())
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
                .gap(8.0)
                .child(El::icon(icons::svg(AppIcon::Search), ICON_XL, muted()))
                .child(
                    El::text(
                        tr_args("inbox.filter_none", &[("filter", Arg::Str(&query))]),
                        FS_BODY,
                        fg_text(),
                    )
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(19.5)),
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
    let (paired, _) = paired_clients_section(state, left_w, now);
    left = left.child(paired);
    let mut detail = col()
        .key(format!("{key_prefix}inbox.detail"))
        .role("region")
        .label(tr("settings_a.inbox.activity_title"))
        .size(Size::Fixed(right_w), Size::Fixed(detail_h))
        .padding(Edges::all(14.0))
        .gap(10.0)
        .radius(RADIUS_LG)
        .fill(t().card)
        .border(t().border, 1.0)
        .clip();
    if let Some(entry) = state.inbox_selected_entry() {
        let is_bot = entry.kind == "bot";
        let head = row()
            .size(Size::Fixed(right_w - 28.0), Size::Fixed(36.0))
            .align(Align::Center)
            .gap(8.0)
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
                .size(Size::Grow(1.0), Size::Fixed(20.0)),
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
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(22.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(
                        El::text(chip, FS_TINY, cyan())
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
                            FS_LABEL,
                            muted(),
                        )
                        .fit_content()
                        .height(Size::Fixed(18.0)),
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
                    FS_LABEL,
                    muted(),
                )
                .size(Size::Fixed(right_w - 28.0), Size::Fixed(18.0)),
            );
        if !entry.body.trim().is_empty() {
            let lines = wrap_to_width(entry.body.trim(), FS_BODY, right_w - 28.0, false);
            for line in lines.into_iter().take(4) {
                detail = detail.child(fixed_label(&line, FS_BODY, fg_body(), 20.0));
            }
        }
        detail = detail
            .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
            .child(
                El::text(tr("settings_a.inbox.quick_replies"), FS_SMALL, muted())
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(17.0)),
            )
            .child(
                row()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(28.0))
                    .align(Align::Center)
                    .gap(6.0)
                    .child({
                        let reply = tr("settings_a.inbox.quick_ok").to_string();
                        small_button(state, &reply, &format!("{key_prefix}inbox.quick.ok"), 96.0)
                            .on_press(move |s: &mut State| {
                                s.inbox_quick_reply(&reply);
                            })
                    })
                    .child({
                        let reply = tr("settings_a.inbox.quick_more").to_string();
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
            )
            .child(
                row()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(32.0))
                    .align(Align::Center)
                    .gap(6.0)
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
                        .rest(t().primary)
                        .build(
                            row()
                                .size(Size::Fixed(68.0), Size::Fixed(30.0))
                                .radius(RADIUS_SM)
                                .center()
                                .child(
                                    El::text(
                                        tr("settings_a.inbox.send"),
                                        FS_SMALL,
                                        t().primary_foreground,
                                    )
                                    .medium(),
                                ),
                            |s: &mut State| s.inbox_send_reply(),
                        ),
                    ),
            )
            .child(
                row()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(30.0))
                    .justify(Justify::End)
                    .child(action_button(
                        state,
                        key_prefix,
                        "inbox.open.session",
                        "automations.run.open",
                        |s| s.inbox_open_selected(),
                    )),
            );
    } else {
        detail = detail
            .child(row().size(Size::Grow(1.0), Size::Grow(1.0)))
            .child(
                col()
                    .size(Size::Fixed(right_w - 28.0), Size::Fixed(160.0))
                    .center()
                    .gap(8.0)
                    .child(El::icon(icons::svg(AppIcon::Inbox), ICON_2XL, muted()))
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
    let body = if stacked {
        col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .gap(8.0)
            .child(left)
            .child(detail)
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .align(Align::Start)
            .gap(12.0)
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
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .padding(edges(4.0, 0.0, 4.0, 0.0))
            .align(Align::End)
            .gap(6.0)
            .child(fixed_label_medium(&label, FS_SMALL, fg_text(), 17.0))
            .child(fixed_label(
                &working.len().to_string(),
                FS_TINY,
                dim(),
                16.0,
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
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(8.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label(&text, FS_SMALL, fg_text(), 17.0)),
                move |s: &mut State| s.select_session(index),
            ),
        );
    }
    list
}

/// Bucket of an inbox entry: 0 = needs you (unread approval/error), 1 = unread, 2 = read.
fn inbox_bucket(entry: &crate::state::InboxEntry) -> u8 {
    if entry.read {
        2
    } else if matches!(entry.kind.as_str(), "approval" | "error") {
        0
    } else {
        1
    }
}

/// Paired clients section at the end of the Activity page: phones/devices paired through the
/// companion server, newest seen first, or a short hint when none are paired.
fn paired_clients_section(state: &State, content_w: f32, now: u64) -> (El, f32) {
    let devices = state.settings_ui().mobile().devices();
    let header_h = 30.0;
    let mut rows: Vec<El> = Vec::new();
    let mut height = header_h;
    let title = tr("inbox.paired.title");
    let count_text = tr_args("inbox.paired.count", &[("n", Arg::Usize(devices.len()))]);
    rows.push(
        row()
            .key("inbox.paired.header")
            .size(Size::Grow(1.0), Size::Fixed(header_h))
            .padding(edges(4.0, 0.0, 4.0, 0.0))
            .align(Align::Center)
            .gap(6.0)
            .child(fixed_label_semibold(&title, FS_SMALL, fg_text(), 17.0))
            .child(fixed_label(&count_text, FS_TINY, muted(), 16.0)),
    );
    if devices.is_empty() {
        rows.push(
            row()
                .key("inbox.paired.empty")
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .padding(edges(4.0, 0.0, 4.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&tr("inbox.paired.empty"), FS_SMALL, content_w - 8.0, false),
                    FS_SMALL,
                    muted(),
                    17.0,
                )),
        );
        height += 24.0;
        if let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            "inbox.paired.open_pane",
            &tr("inbox.paired.empty"),
            24.0,
        ) {
            rows.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .padding(edges(4.0, 0.0, 4.0, 0.0))
                    .align(Align::Center)
                    .child(open),
            );
            height += 28.0;
        }
    } else {
        let mut sorted: Vec<_> = devices.iter().collect();
        sorted.sort_by_key(|device| std::cmp::Reverse(device.last_seen_unix));
        for (index, device) in sorted.into_iter().enumerate() {
            let seen = if device.last_seen_unix == 0 {
                tr("inbox.paired.never_seen")
            } else {
                short_time_ago(device.last_seen_unix, now)
            };
            let age_w = 56.0;
            rows.push(
                row()
                    .key(format!("inbox.paired.device.{index}"))
                    .size(Size::Grow(1.0), Size::Fixed(28.0))
                    .padding(edges(4.0, 0.0, 4.0, 0.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(El::icon(icons::svg(AppIcon::Server), ICON_MD, muted()))
                    .child(fixed_label_medium(
                        &fit_text(&device.name, FS_BODY, content_w - age_w - 64.0, false),
                        FS_BODY,
                        fg_text(),
                        18.0,
                    ))
                    .child(spacer())
                    .child(fixed_label(&seen, FS_TINY, muted(), 16.0)),
            );
            height += 28.0;
        }
    }
    let box_h = height + 16.0;
    let section = col()
        .key("inbox.paired")
        .role("region")
        .label(title)
        .size(Size::Grow(1.0), Size::Fixed(box_h))
        .padding(edges(0.0, 12.0, 0.0, 4.0))
        .gap(0.0)
        .children(rows);
    (section, box_h)
}

/// Inbox row card: a borderless `rounded-lg` card with
/// `px-1.5 py-1.5`; a 16px avatar slot and a `gap-0.5` column of title (13px/20px, semibold unread,
/// medium read, full colour either way) with the age at its end (`text-xs font-medium` at 60%),
/// a two-line 13px preview at 80%, then an 11px muted context line. Hover paints the sidebar card
/// wash; read toggle and Clear are the hover action pill that covers the age (`top-1 right-1.5`,
/// 20px ghost buttons in a `rounded-lg` bordered `p-px` pill).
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
            .radius(RADIUS_LG)
            .padding(Edges::all(INBOX_PAD))
            .gap(6.0)
            .align(Align::Start)
            .child(if is_bot {
                crate::view::bot_avatar::avatar("bot-entry", &entry.title, 28.0)
            } else {
                row()
                    .size(Size::Fixed(28.0), Size::Fixed(20.0))
                    .padding(edges(6.0, 2.0, 0.0, 0.0))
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

use lumen_core::layout::{
    INBOX_ROW_GAP as INBOX_GAP, INBOX_ROW_PAD as INBOX_PAD, INBOX_ROW_SPACER_H, INBOX_SCROLL_STEP,
    inbox_row_height,
};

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
    let context = fit_text(context, FS_TINY, (text_w - 12.0 - 6.0).max(40.0), false);
    // The same height `max_inbox_scroll` uses, so the page and its scroll range agree.
    let column_h = inbox_row_height(preview_lines.len()) - INBOX_PAD * 2.0;
    let title_row = row()
        .size(Size::Grow(1.0), Size::Fixed(20.0))
        .gap(8.0)
        .align(Align::Start)
        .child(sized_label(
            title,
            FS_BODY,
            fg_text(),
            20.0,
            if entry.read {
                FontWeight::Medium
            } else {
                FontWeight::SemiBold
            },
            !entry.read,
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
            .size(Size::Fixed(age_w + 1.0), Size::Fixed(20.0)),
        );
    let mut column = col()
        .size(Size::Grow(1.0), Size::Fixed(column_h))
        .gap(INBOX_GAP)
        .child(title_row);
    for line in &preview_lines {
        column = column.child(fixed_label(line, FS_BODY, fg_u8(ALPHA_STRONG), 20.0));
    }
    column = column.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(2.0 + 16.5))
            .padding(edges(0.0, 2.0, 0.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(inbox_icon(kind)), ICON_SM, muted()))
            .child(fixed_label(&context, FS_TINY, muted(), 16.5)),
    );
    (column, column_h)
}

fn inbox_icon(kind: &str) -> AppIcon {
    match kind {
        "agent" => AppIcon::Bot,
        "approval" => AppIcon::ShieldQuestion,
        "error" => AppIcon::CircleAlert,
        "job" => AppIcon::SquareTerminal,
        "test" => AppIcon::Inbox,
        _ => AppIcon::MessageSquare,
    }
}

/// The hover action pill: always laid out, but its buttons carry no key, focus or press handler
/// until the row is hovered. `RowAction`s: read/unread, then clear, 20px ghost buttons `gap-0.5` in a `p-px` pill.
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
        .size(Size::Fixed(pill_w), Size::Fixed(24.0))
        .absolute(inner_w - pill_w, 4.0 - INBOX_PAD)
        .padding(Edges::all(1.0))
        .gap(2.0)
        .fill(if pill_visible {
            t().popover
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
        .radius(RADIUS_LG)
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
        20.0,
        pill_visible,
        filled,
        press,
    )
}

/// The built-in titles are stored in English; any other title is the user's or the agent's text.
pub(in crate::view) fn shown_title(title: &str) -> String {
    use crate::state::ToastKind;
    let built_in = [
        ToastKind::Turn,
        ToastKind::Agent,
        ToastKind::Approval,
        ToastKind::Error,
        ToastKind::Job,
        ToastKind::Test,
    ]
    .iter()
    .any(|kind| kind.label() == title);
    // The one built-in title that is not a toast kind.
    let failed_job = "Background command failed"; // i18n-ignore
    if built_in || title == failed_job {
        // i18n-ignore
        crate::state::i18n::tr_source(title)
    } else {
        title.to_owned()
    }
}
