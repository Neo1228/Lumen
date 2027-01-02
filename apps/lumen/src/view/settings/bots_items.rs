//! The items part of one bot's page: the board of lanes and, once a card is opened, the item
//! pane with its note, status, assignee, due day, links, comments and activity.

use crate::state::bots::{Item, ItemStatus};
use crate::state::{Board, SettingsField};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::i18n::{lang, tr_args};
use crate::view::prelude::*;
use crate::view::settings::bots_controls::{gated_button, who_label};
use crate::view::settings::fields::{action_button, destructive_action, named_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, controls_width, settings_action_row, settings_group_marker_desc,
    settings_info_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{
    ALPHA_ROW_HOVER, CONTROL, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, HAIRLINE,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_MD, SPACE_SM, SPACE_XS, dim, edges, fg_text, muted,
};
use crate::view::widgets::spacer;
use lumen_i18n::Arg;

pub(super) fn status_label(status: ItemStatus) -> String {
    tr(&format!("bots.item_status.{}", status.slug()))
}

const ITEM_LANE_PAD: f32 = SPACE_MD;
const ITEM_HEADER_H: f32 = CONTROL_COMPACT;
const ITEM_CARD_H: f32 = 56.0;
const ITEM_GAP: f32 = SPACE_SM;
const ITEM_EMPTY_H: f32 = CONTROL;

pub(super) fn items_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    if let Some(item) = state.bots_open_item() {
        return item_pane(state, &item, cols, kp, field_w);
    }
    let items = state.bots_items();
    let mut rows = vec![settings_group_marker_desc(
        "Items",
        "Work the bot tracks. Drag an item to another column, or press its status button to move it to the next one.",
    )];
    if items.is_empty() {
        rows.push(settings_info_row(
            "No items yet",
            tr("Add one below or let the bot add its own."),
        ));
    } else {
        rows.extend(items_board(state, &items, cols, kp));
    }
    let can_add = !state
        .settings_ui()
        .text(SettingsField::BotItemAdd)
        .trim()
        .is_empty();
    rows.push(settings_action_row(
        cols,
        "Add an item",
        "Press Enter to add it as Open.",
        vec![
            text_field(
                state,
                kp,
                SettingsField::BotItemAdd,
                "Review PR #412",
                field_w,
            ),
            gated_button(state, kp, "bots.item.add", "Add", None, can_add, |s| {
                s.bots_add_item();
            }),
        ],
    ));
    rows
}

/// One lane per status, stacked; every item is a card that can be dragged to another lane.
fn items_board(state: &State, items: &[Item], cols: SettingsCols, kp: &str) -> Vec<El> {
    state.kanban_reset(Board::Items);
    let drag = state
        .kanban_drag()
        .filter(|drag| drag.board == Board::Items);
    let lane_w = cols.content_w.max(240.0);
    let card_w = lane_w - 2.0 * ITEM_LANE_PAD;
    let mut lanes = Vec::new();
    for status in ItemStatus::ALL {
        let slug = status.slug();
        let in_lane: Vec<&Item> = items.iter().filter(|item| item.status == status).collect();
        let lane_key = format!("{kp}bots.items.lane.{slug}");
        state.kanban_lane(&lane_key, Board::Items, slug);
        let drop_here = drag
            .as_ref()
            .is_some_and(|drag| drag.over.as_deref() == Some(slug));
        let label = status_label(status);
        let lane_aria = tr_args(
            "a11y_i18n.plural.dashboard.lane_aria",
            &[("lane", Arg::Str(&label)), ("n", Arg::Usize(in_lane.len()))],
        );
        let mut lane = col()
            .key(lane_key)
            .role("list")
            .label(lane_aria)
            .fill(if drop_here {
                mix(t().selected, t().surface_raised, 24.0)
            } else {
                t().surface_raised
            })
            .border(
                if drop_here {
                    t().ring
                } else {
                    t().border_raised
                },
                1.0,
            )
            .radius(RADIUS_MD)
            .padding(Edges::all(ITEM_LANE_PAD))
            .gap(ITEM_GAP)
            .child(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(ITEM_HEADER_H))
                    .align(Align::Center)
                    .gap(SPACE_MD)
                    .child(
                        El::text(label, FS_SMALL, fg_text())
                            .semibold()
                            .fit_content()
                            .height(Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(spacer())
                    .child(
                        El::text(in_lane.len().to_string(), FS_CAPTION, muted())
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    ),
            );
        let mut lane_h = 2.0 * ITEM_LANE_PAD + ITEM_HEADER_H;
        if in_lane.is_empty() {
            lane = lane.child(
                row()
                    .size(Size::Fixed(card_w), Size::Fixed(ITEM_EMPTY_H))
                    .center()
                    .child(
                        El::text(tr("dashboard.lane_empty"), FS_SMALL, dim())
                            .fit_content()
                            .height(Size::Fixed(LINE_H_SMALL)),
                    ),
            );
            lane_h += ITEM_GAP + ITEM_EMPTY_H;
        }
        for item in in_lane {
            lane = lane.child(item_card(state, item, status, card_w, kp, drag.as_ref()));
            lane_h += ITEM_GAP + ITEM_CARD_H;
        }
        lanes.push(lane.size(Size::Fixed(lane_w), Size::Fixed(lane_h)));
    }
    lanes
}

fn item_card(
    state: &State,
    item: &Item,
    status: ItemStatus,
    width: f32,
    kp: &str,
    drag: Option<&crate::state::CardDragView>,
) -> El {
    let card_key = format!("{kp}bots.items.card.{}", item.id);
    state.kanban_card(&card_key, Board::Items, status.slug(), &item.id);
    let carried = drag.is_some_and(|drag| drag.card == item.id);
    let selected = state.bots_selected_item().as_deref() == Some(item.id.as_str());
    let cycle_id = item.id.clone();
    let open_id = item.id.clone();
    let next = status_label(status.next());
    let buttons = vec![
        named_button(
            state,
            kp,
            &format!("bots.item.cycle.{}", item.id),
            &next,
            format!("{} {} -> {}", tr("Move"), item.title, next),
            move |s| {
                s.bots_cycle_item(&cycle_id);
            },
        ),
        named_button(
            state,
            kp,
            &format!("bots.item.open.{}", item.id),
            "Open",
            format!("{} {}", tr("Open"), item.title),
            move |s| s.bots_select_item(Some(&open_id)),
        ),
    ];
    let buttons_w = controls_width(&buttons);
    let text_w = (width - 16.0 - buttons_w - 8.0).max(60.0);
    let mut detail = if item.detail.is_empty() {
        String::new()
    } else {
        item.detail.clone()
    };
    if !item.assignee.is_empty() {
        let who = who_label(&item.assignee);
        detail = if detail.is_empty() {
            who
        } else {
            format!("{who} · {detail}")
        };
    }
    let detail = if detail.is_empty() {
        detail
    } else {
        fit_text(&detail, FS_CAPTION, text_w, false)
    };
    row()
        .key(card_key)
        .role("listitem")
        .label(item.title.clone())
        .size(Size::Fixed(width), Size::Fixed(ITEM_CARD_H))
        .fill(if carried || selected {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            t().surface
        })
        .border(
            if selected {
                t().selected
            } else {
                t().border_raised
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            col()
                .size(
                    Size::Fixed(text_w),
                    Size::Fixed(ITEM_CARD_H - 2.0 * (SPACE_SM + HAIRLINE)),
                )
                .gap(SPACE_XS)
                .justify(Justify::Center)
                .child(
                    El::text(
                        fit_text(&item.title, FS_BODY, text_w, true),
                        FS_BODY,
                        fg_text(),
                    )
                    .semibold()
                    .fit_content()
                    .height(Size::Fixed(LINE_H_BODY)),
                )
                .child(
                    El::text(detail, FS_CAPTION, muted())
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(buttons_w), Size::Fixed(CONTROL_COMPACT))
                .gap(SPACE_SM)
                .align(Align::Center)
                .children(buttons),
        )
}

fn when(secs: u64) -> String {
    crate::state::i18n::format_datetime(lang(), i64::try_from(secs).unwrap_or(0))
}

/// One opened item: everything the board file keeps about it, each part editable.
fn item_pane(state: &State, item: &Item, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let ui = state.settings_ui();
    let filled = |field| !ui.text(field).trim().is_empty();
    let saved_due = if item.due > 0 {
        crate::state::bots::day_text(item.due)
    } else {
        String::new()
    };
    let mut rows = vec![settings_group_marker_desc(
        "settings_a.bots_ui.item_title",
        "settings_a.bots_ui.item_desc",
    )];
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.back_items",
        "",
        vec![action_button(state, kp, "bots.item.back", "Back", |s| {
            s.bots_select_item(None);
        })],
    ));
    rows.push(settings_action_row(
        cols,
        "Title",
        "settings_a.bots_ui.title_desc",
        vec![text_field(
            state,
            kp,
            SettingsField::BotItemTitle,
            "Review PR #412",
            field_w,
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.note",
        "settings_a.bots_ui.note_desc",
        vec![
            text_field(
                state,
                kp,
                SettingsField::BotItemDetail,
                &crate::view::i18n::tr("korean.bots.read_the_diff_and_list_the_risks"),
                field_w,
            ),
            gated_button(
                state,
                kp,
                "bots.item.save",
                "Save",
                None,
                state.bots_item_dirty() && filled(SettingsField::BotItemTitle),
                |s| s.bots_save_item(),
            ),
        ],
    ));
    // Status and assignee move on press; the board shows the same values.
    let next = item.status.next();
    let cycle_id = item.id.clone();
    rows.push(settings_action_row(
        cols,
        "Status",
        &status_label(item.status),
        vec![named_button(
            state,
            kp,
            "bots.item.pane.status",
            &status_label(next),
            format!("{} {} -> {}", tr("Move"), item.title, status_label(next)),
            move |s| {
                s.bots_cycle_item(&cycle_id);
            },
        )],
    ));
    let choices = state.bots_assignee_choices();
    let at = choices
        .iter()
        .position(|who| *who == item.assignee)
        .unwrap_or(0);
    let following = choices
        .get((at + 1) % choices.len().max(1))
        .cloned()
        .unwrap_or_default();
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.assigned_to",
        &who_label(&item.assignee),
        vec![gated_button(
            state,
            kp,
            "bots.item.assignee",
            "Reassign",
            Some(format!("{} {}", tr("Reassign"), who_label(&following))),
            choices.len() > 1,
            move |s| s.bots_set_item_assignee(&following),
        )],
    ));
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.due_day",
        "settings_a.bots_ui.due_desc",
        vec![
            text_field(state, kp, SettingsField::BotItemDue, "2026-03-31", 140.0),
            gated_button(
                state,
                kp,
                "bots.item.due",
                "Save",
                None,
                ui.text(SettingsField::BotItemDue).trim() != saved_due,
                |s| s.bots_set_item_due(),
            ),
        ],
    ));
    rows.push(settings_info_row("Created", when(item.created_at)));
    rows.push(settings_info_row("Updated", when(item.updated_at)));
    if !item.source.is_empty() {
        rows.push(settings_info_row("Source", who_label(&item.source)));
    }
    // Links.
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.links",
        "settings_a.bots_ui.links_desc",
    ));
    for (index, link) in item.links.iter().enumerate() {
        let target = link.clone();
        rows.push(settings_action_row(
            cols,
            link,
            "",
            vec![named_button(
                state,
                kp,
                &format!("bots.item.link.remove.{index}"),
                "Remove",
                format!("{} {link}", tr("Remove")),
                move |s| s.bots_remove_item_link(&target),
            )],
        ));
    }
    if item.links.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.no_links",
            tr("settings_a.bots_ui.no_links_desc"),
        ));
    }
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.add_link",
        "settings_a.bots_ui.add_link_desc",
        vec![
            text_field(
                state,
                kp,
                SettingsField::BotItemLink,
                "https://github.com/owner/repo/pull/412",
                field_w,
            ),
            gated_button(
                state,
                kp,
                "bots.item.link.add",
                "Add",
                None,
                filled(SettingsField::BotItemLink),
                |s| s.bots_add_item_link(),
            ),
        ],
    ));
    // Comments.
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.comments",
        "settings_a.bots_ui.comments_desc",
    ));
    for comment in &item.comments {
        rows.push(settings_info_row(
            &format!("{} · {}", who_label(&comment.author), when(comment.at)),
            comment.text.clone(),
        ));
    }
    if item.comments.is_empty() {
        rows.push(settings_info_row(
            "settings_a.bots_ui.no_comments",
            tr("settings_a.bots_ui.no_comments_desc"),
        ));
    }
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.add_comment",
        "settings_a.bots_ui.add_comment_desc",
        vec![
            text_field(
                state,
                kp,
                SettingsField::BotItemComment,
                &crate::view::i18n::tr("korean.bots.looks_good_merge_it"),
                field_w,
            ),
            gated_button(
                state,
                kp,
                "bots.item.comment.add",
                "Add",
                None,
                filled(SettingsField::BotItemComment),
                |s| s.bots_add_item_comment(),
            ),
        ],
    ));
    // Activity.
    rows.push(settings_group_marker_desc(
        "settings_a.bots_ui.item_activity",
        "settings_a.bots_ui.item_activity_desc",
    ));
    let events = state.bots_item_events(item);
    if events.is_empty() {
        rows.push(settings_info_row(
            "Nothing yet",
            tr("settings_a.bots_ui.item_activity_empty"),
        ));
    }
    for event in events {
        rows.push(settings_info_row("Item", event.text));
    }
    let armed = state
        .settings_ui()
        .confirm_armed(&crate::state::Confirm::BotItemRemove(item.id.clone()));
    let remove_id = item.id.clone();
    rows.push(settings_action_row(
        cols,
        "settings_a.bots_ui.remove_item",
        "This cannot be undone.",
        vec![
            destructive_action(
                state,
                kp,
                "bots.item.remove",
                "settings_a.bots_ui.remove_item_button",
                armed,
                move |s| {
                    s.bots_remove_item(&remove_id);
                },
            )
            .label(format!("{} {}", tr("Remove"), item.title)),
        ],
    ));
    rows
}
