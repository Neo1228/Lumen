//! Agent dashboard: workspace cards grouped into state buckets (Needs you, Working, Idle, Done)
//! with move controls between buckets, open-workspace action and reset to live state.

mod agent_rows;

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{Board, DashboardCard, DashboardLane, State};
use crate::theme_tokens::mix;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_ROW_HOVER, ALPHA_SOFT, ICON_MD, ICON_XL, RADIUS_XS};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, cyan, dim, edges, fg_text, green, muted,
    yellow,
};
use crate::view::theme::{ICON_SM, RADIUS_CHIP};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, icon_button, is_hovered, spacer,
};

const LANE_GAP: f32 = 10.0;
const LANE_HEADER_H: f32 = 32.0;
const CARD_H: f32 = 108.0;
const CARD_GAP: f32 = 8.0;

fn lane_color(lane: DashboardLane) -> Color {
    match lane {
        DashboardLane::NeedsYou => yellow(),
        DashboardLane::Working => cyan(),
        DashboardLane::Idle => muted(),
        DashboardLane::Done => green(),
    }
}

fn lane_label(lane: DashboardLane) -> String {
    match lane {
        DashboardLane::NeedsYou => tr("dashboard.lane.needs_you"),
        DashboardLane::Working => tr("dashboard.lane.working"),
        DashboardLane::Idle => tr("dashboard.lane.idle"),
        DashboardLane::Done => tr("dashboard.lane.done"),
    }
}

fn summary_line(state: &State, cards: &[DashboardCard]) -> String {
    let needs = cards
        .iter()
        .filter(|card| card.lane == DashboardLane::NeedsYou)
        .count();
    let working = cards
        .iter()
        .filter(|card| card.lane == DashboardLane::Working)
        .count();
    let _ = state;
    tr_args(
        "a11y_i18n.plural.dashboard.summary",
        &[
            ("total", Arg::Usize(cards.len())),
            ("needs", Arg::Usize(needs)),
            ("working", Arg::Usize(working)),
        ],
    )
}

/// Height of the search field and the filter pills beside it.
const TOOLBAR_H: f32 = 34.0;

/// Search field, project filter pill and the clear pill, in one row.
fn dashboard_toolbar(state: &State, width: f32) -> El {
    let query = state.dashboard_query().to_owned();
    let placeholder = tr("a11y_i18n.dashboard.search_placeholder");
    let shown = if query.is_empty() {
        placeholder.clone()
    } else {
        query.clone()
    };
    let project_label = state
        .dashboard_project()
        .map(|root| {
            std::path::Path::new(root).file_name().map_or_else(
                || root.to_owned(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
        .unwrap_or_else(|| tr("a11y_i18n.dashboard.all_projects"));
    let project_w = crate::view::pages::pill_width(&project_label, 96.0).min(width * 0.4);
    let clear_label = tr("history.clear");
    let clear_w = crate::view::pages::pill_width(&clear_label, 56.0);
    let filtered = state.dashboard_filtered();
    let search_w =
        (width - project_w - 8.0 - if filtered { clear_w + 8.0 } else { 0.0 }).max(120.0);
    let mut bar = row()
        .key("dashboard.toolbar")
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .align(Align::Center)
        .gap(8.0)
        .child(
            row()
                .key("dashboard.search")
                .role("text")
                .label(placeholder)
                .size(Size::Fixed(search_w), Size::Fixed(TOOLBAR_H))
                .fill(t().input)
                .border(t().ring, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .on_press(|_s: &mut State| {})
                .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
                .child(fixed_label(
                    &fit_text(&shown, FS_BODY, (search_w - 48.0).max(40.0), false),
                    FS_BODY,
                    if query.is_empty() { dim() } else { fg_text() },
                    18.0,
                )),
        )
        .child(
            crate::view::pages::pill_button(
                state,
                &project_label,
                "dashboard.filter.project",
                project_w,
                state.dashboard_project().is_some(),
            )
            .on_press(|s: &mut State| s.dashboard_cycle_project()),
        );
    if filtered {
        bar = bar.child(
            crate::view::pages::pill_button(
                state,
                &clear_label,
                "dashboard.filter.clear",
                clear_w,
                false,
            )
            .on_press(|s: &mut State| s.dashboard_clear_filters()),
        );
    }
    bar
}

pub(super) fn dashboard_body(state: &State, width: f32) -> (El, f32) {
    let cards = state.dashboard_visible_cards();
    let all_cards = state.dashboard_cards().len();
    // Lanes and cards take part in drags: register this frame's keys.
    state.kanban_reset(Board::Dashboard);
    for card in &cards {
        let index = cards
            .iter()
            .position(|other| other.path == card.path)
            .unwrap_or(0);
        state.kanban_card(
            &format!("dashboard.card.{index}"),
            Board::Dashboard,
            card.lane.key(),
            &card.path,
        );
        state.kanban_card(
            &format!("dashboard.card.body.{index}"),
            Board::Dashboard,
            card.lane.key(),
            &card.path,
        );
    }
    let drag = state
        .kanban_drag()
        .filter(|drag| drag.board == Board::Dashboard);
    let columns = if width >= 780.0 { 4 } else { 2 };
    let lane_w = ((width - LANE_GAP * (columns - 1) as f32) / columns as f32).floor();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;

    if all_cards > 0 {
        blocks.push(dashboard_toolbar(state, width));
        total += TOOLBAR_H + 12.0;
    }
    let summary = summary_line(state, &cards);
    blocks.push(
        row()
            .key("dashboard.summary")
            .size(Size::Fixed(width), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(fixed_label(
                &fit_text(&summary, FS_SMALL, width - 8.0, false),
                FS_SMALL,
                muted(),
                17.0,
            )),
    );
    total += 28.0 + 12.0;

    if cards.is_empty() && all_cards > 0 {
        blocks.push(
            col()
                .key("dashboard.no_matches")
                .size(Size::Fixed(width), Size::Fixed(120.0))
                .center()
                .gap(8.0)
                .child(fixed_label(
                    &fit_text(
                        &tr("a11y_i18n.dashboard.no_matches"),
                        FS_BODY,
                        width - 24.0,
                        false,
                    ),
                    FS_BODY,
                    muted(),
                    20.0,
                )),
        );
        total += 120.0 + 12.0;
    } else if cards.is_empty() {
        blocks.push(
            col()
                .key("dashboard.empty")
                .size(Size::Fixed(width), Size::Fixed(180.0))
                .center()
                .gap(8.0)
                .child(El::icon(
                    icons::svg(AppIcon::LayoutPanelLeft),
                    ICON_XL,
                    muted(),
                ))
                .child(fixed_label_semibold(
                    &tr("dashboard.empty_title"),
                    FS_BODY,
                    fg_text(),
                    20.0,
                ))
                .child(fixed_label(
                    &tr("dashboard.empty_detail"),
                    FS_SMALL,
                    muted(),
                    18.0,
                ))
                .child(
                    crate::view::widgets::small_button(
                        state,
                        &tr("shell.workspaces.new"),
                        "dashboard.empty.new_workspace",
                        120.0,
                    )
                    .on_press(|s: &mut State| s.open_new_workspace()),
                ),
        );
        total += 180.0 + 12.0;
    } else {
        let lane_rows: Vec<Vec<DashboardLane>> = DashboardLane::ALL
            .chunks(columns)
            .map(|chunk| chunk.to_vec())
            .collect();
        for (row_index, lanes) in lane_rows.iter().enumerate() {
            let mut lane_cols: Vec<(El, f32)> = Vec::new();
            let mut row_h = 0.0_f32;
            for lane in lanes {
                let mut lane_cards: Vec<(usize, &DashboardCard)> = cards
                    .iter()
                    .enumerate()
                    .filter(|(_, card)| card.lane == *lane)
                    .collect();
                lane_cards.sort_by(|a, b| a.1.name.cmp(&b.1.name));
                let inner = lane_w;
                let lane_aria = tr_args(
                    "a11y_i18n.plural.dashboard.lane_aria",
                    &[
                        ("lane", Arg::Str(&lane_label(*lane))),
                        ("n", Arg::Usize(lane_cards.len())),
                    ],
                );
                let header = row()
                    .size(Size::Fixed(inner), Size::Fixed(LANE_HEADER_H))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(
                        row()
                            .size(Size::Fixed(8.0), Size::Fixed(8.0))
                            .fill(lane_color(*lane))
                            .radius(RADIUS_XS),
                    )
                    .child(fixed_label_semibold(
                        &lane_label(*lane),
                        FS_SMALL,
                        fg_text(),
                        17.0,
                    ))
                    .child(spacer())
                    .child(fixed_label(
                        &lane_cards.len().to_string(),
                        FS_TINY,
                        muted(),
                        16.0,
                    ));
                state.kanban_lane(
                    &format!("dashboard.column.{}", lane.key()),
                    Board::Dashboard,
                    lane.key(),
                );
                let drop_here = drag
                    .as_ref()
                    .is_some_and(|drag| drag.over.as_deref() == Some(lane.key()));
                let mut lane_col = col()
                    .key(format!("dashboard.column.{}", lane.key()))
                    .role("list")
                    .label(lane_aria)
                    .size(Size::Fixed(inner), Size::Fixed(0.0))
                    .fill(if drop_here {
                        mix(t().accent, t().panel_surface, 24.0)
                    } else {
                        t().panel_surface
                    })
                    .border(
                        if drop_here {
                            t().ring
                        } else {
                            t().panel_border
                        },
                        1.0,
                    )
                    .radius(RADIUS_LG)
                    .padding(edges(8.0, 8.0, 8.0, 8.0))
                    .gap(CARD_GAP)
                    .child(header);
                let mut lane_h = 16.0 + LANE_HEADER_H + 2.0;
                if lane_cards.is_empty() {
                    lane_col = lane_col.child(
                        row()
                            .size(Size::Fixed(inner - 16.0), Size::Fixed(44.0))
                            .center()
                            .child(fixed_label(
                                &fit_text(
                                    &tr("dashboard.lane_empty"),
                                    FS_SMALL,
                                    inner - 24.0,
                                    false,
                                ),
                                FS_SMALL,
                                dim(),
                                17.0,
                            )),
                    );
                    lane_h += 44.0 + CARD_GAP;
                } else {
                    for (index, card) in lane_cards {
                        lane_col = lane_col.child(dashboard_card(state, index, card, inner - 16.0));
                        lane_h += CARD_H + agent_rows::height(card) + CARD_GAP;
                    }
                }
                lane_h = lane_h - CARD_GAP + 8.0;
                lane_col = lane_col.size(Size::Fixed(inner), Size::Fixed(lane_h));
                row_h = row_h.max(lane_h);
                lane_cols.push((lane_col, lane_h));
            }
            // Pad shorter lanes so every lane box in the row shares the row height.
            let mut lanes_row = row()
                .key(format!("dashboard.row.{row_index}"))
                .size(Size::Fixed(width), Size::Fixed(row_h))
                .align(Align::Start)
                .gap(LANE_GAP);
            for (mut lane_col, lane_h) in lane_cols {
                if lane_h < row_h {
                    lane_col = lane_col.size(Size::Fixed(lane_w), Size::Fixed(row_h));
                }
                lanes_row = lanes_row.child(lane_col);
            }
            blocks.push(lanes_row);
            total += row_h + 12.0;
        }
    }

    total += 8.0;
    let body = col()
        .key("dashboard.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(12.0)
        .children(blocks);
    (body, total)
}

fn dashboard_card(state: &State, index: usize, card: &DashboardCard, width: f32) -> El {
    let path = card.path.clone();
    let left_path = card.path.clone();
    let right_path = card.path.clone();
    let open_path = card.path.clone();
    let reset_path = card.path.clone();
    let hovered = is_hovered(state, &format!("dashboard.card.{index}"));
    let selected = state.dashboard_selected() == Some(card.path.as_str());
    let carried = state
        .kanban_drag()
        .is_some_and(|drag| drag.board == Board::Dashboard && drag.card == card.path);
    let name = fit_text(&card.name, FS_BODY, width - 12.0, true);
    let detail = fit_text(&card.detail, FS_TINY, width - 12.0, false);
    let status_color = lane_color(card.lane);
    let status = match card.lane {
        DashboardLane::NeedsYou => tr("dashboard.lane.needs_you"),
        DashboardLane::Working => tr("dashboard.lane.working"),
        DashboardLane::Idle => tr("dashboard.lane.idle"),
        DashboardLane::Done => tr("dashboard.lane.done"),
    };
    let status_text = if card.archived {
        tr("dashboard.state.archived")
    } else if card.sleeping {
        tr("dashboard.state.sleeping")
    } else {
        status
    };
    let moved_note = if card.moved {
        tr("dashboard.moved")
    } else {
        String::new()
    };
    let meta = if moved_note.is_empty() {
        fit_text(&card.activity, FS_TINY, width - 12.0, false)
    } else {
        fit_text(
            &tr_args(
                "dashboard.activity_moved",
                &[
                    ("activity", Arg::Str(&card.activity)),
                    ("moved", Arg::Str(&moved_note)),
                ],
            ),
            FS_TINY,
            width - 12.0,
            false,
        )
    };
    let status_w = 72.0_f32.min((width - 24.0) * 0.48);
    let open_w = 48.0_f32.min((width - 68.0).max(24.0));
    let card_label = tr_args(
        "dashboard.card_aria",
        &[
            ("name", Arg::Str(&card.name)),
            ("status", Arg::Str(&status_text)),
        ],
    );
    let card_h = CARD_H + agent_rows::height(card);
    let card_col = col()
        .key(format!("dashboard.card.{}", index))
        .enter(crate::view::widgets::enter::board_card(&format!(
            "dashboard.card.{index}"
        )))
        .size(Size::Fixed(width), Size::Fixed(card_h))
        .fill(if carried {
            crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER)
        } else if selected {
            t().accent
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_SOFT)
        } else {
            t().background
        })
        .border(if selected { t().ring } else { t().panel_border }, 1.0)
        .radius(RADIUS_MD)
        .clip()
        .padding(edges(8.0, 6.0, 8.0, 6.0))
        .gap(2.0)
        .child(
            crate::view::widgets::press::Pressable::new(
                format!("dashboard.card.body.{}", index),
                card_label,
            )
            .build(
                row()
                    .role("listitem")
                    .checked(selected)
                    .size(Size::Fixed(width - 16.0), Size::Fixed(CARD_H - 40.0))
                    .align(Align::Start)
                    .gap(2.0)
                    .child(
                        col()
                            .size(Size::Fixed(width - 16.0), Size::Fixed(CARD_H - 44.0))
                            .gap(2.0)
                            .child(
                                row()
                                    .size(Size::Fixed(width - 16.0), Size::Fixed(20.0))
                                    .align(Align::Center)
                                    .gap(6.0)
                                    .child(
                                        El::text(name.clone(), FS_BODY, fg_text()).semibold().size(
                                            Size::Fixed(text_width_px(&name, FS_BODY, true)),
                                            Size::Fixed(18.0),
                                        ),
                                    )
                                    .then_if(card.unread, |el| {
                                        el.child(
                                            row()
                                                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                                                .fill(cyan())
                                                .radius(RADIUS_CHIP),
                                        )
                                    }),
                            )
                            .child(
                                El::text(detail, FS_TINY, muted())
                                    .fit_content()
                                    .height(Size::Fixed(16.0)),
                            )
                            .child(
                                row()
                                    .size(Size::Fixed(width - 16.0), Size::Fixed(16.0))
                                    .align(Align::Center)
                                    .gap(4.0)
                                    .child(
                                        row()
                                            .size(Size::Fixed(6.0), Size::Fixed(6.0))
                                            .fill(if card.lane == DashboardLane::Done {
                                                green()
                                            } else if card.lane == DashboardLane::Working {
                                                cyan()
                                            } else if card.archived || card.sleeping {
                                                dim()
                                            } else {
                                                status_color
                                            })
                                            .radius(RADIUS_CHIP),
                                    )
                                    .child(
                                        El::text(
                                            fit_text(&status_text, FS_TINY, status_w, false),
                                            FS_TINY,
                                            if card.archived || card.sleeping {
                                                dim()
                                            } else {
                                                status_color
                                            },
                                        )
                                        .fit_content()
                                        .height(Size::Fixed(16.0)),
                                    )
                                    .child(spacer())
                                    .child(
                                        El::text(
                                            fit_text(
                                                &meta,
                                                FS_TINY,
                                                (width - 24.0 - status_w - 10.0).max(24.0),
                                                false,
                                            ),
                                            FS_TINY,
                                            dim(),
                                        )
                                        .fit_content()
                                        .height(Size::Fixed(16.0)),
                                    ),
                            ),
                    ),
                move |s: &mut State| s.dashboard_select(Some(path.clone())),
            ),
        );
    let card_col = match agent_rows::section(state, index, card, width - 16.0) {
        Some(rows) => card_col.child(rows),
        None => card_col,
    };
    card_col.child(
        row()
            .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(2.0)
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowLeft,
                    &format!("dashboard.move.left.{index}"),
                    &tr_args(
                        "dashboard.move_left_aria",
                        &[("name", Arg::Str(&card.name))],
                    ),
                    12.0,
                    muted(),
                )
                .on_press(move |s: &mut State| {
                    s.dashboard_select(Some(left_path.clone()));
                    s.dashboard_move(&left_path, -1);
                }),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowRight,
                    &format!("dashboard.move.right.{index}"),
                    &tr_args(
                        "dashboard.move_right_aria",
                        &[("name", Arg::Str(&card.name))],
                    ),
                    12.0,
                    muted(),
                )
                .on_press(move |s: &mut State| {
                    s.dashboard_select(Some(right_path.clone()));
                    s.dashboard_move(&right_path, 1);
                }),
            )
            .then_if(card.moved, |el| {
                el.child(
                    crate::view::widgets::press::Pressable::new(
                        format!("dashboard.reset.{index}"),
                        tr_args("dashboard.reset_aria", &[("name", Arg::Str(&card.name))]),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(44.0), Size::Fixed(24.0))
                            .center()
                            .child(fixed_label_medium(
                                &tr("dashboard.reset"),
                                FS_TINY,
                                muted(),
                                16.0,
                            )),
                        move |s: &mut State| {
                            s.dashboard_reset_card(&reset_path);
                        },
                    ),
                )
            })
            .child(spacer())
            .child(
                crate::view::widgets::press::Pressable::new(
                    format!("dashboard.open.{index}"),
                    tr_args("dashboard.open_aria", &[("name", Arg::Str(&card.name))]),
                )
                .rest(t().accent)
                .build(
                    row()
                        .size(Size::Fixed(open_w), Size::Fixed(24.0))
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::icon(icons::svg(AppIcon::FolderOpen), ICON_SM, fg_text())
                                .size(Size::Fixed(11.0), Size::Fixed(11.0)),
                        ),
                    move |s: &mut State| {
                        s.dashboard_open(&open_path);
                    },
                ),
            ),
    )
}
