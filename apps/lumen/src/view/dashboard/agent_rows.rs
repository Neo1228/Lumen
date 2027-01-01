//! Per-agent rows inside a dashboard card: state, name, model, preview and age. The row opens
//! the agent; a running agent has a stop button.

use super::{DashboardCard, lane_color};
use crate::icons::AppIcon;
use crate::state::{
    AgentMarkState, DASHBOARD_AGENT_ROWS_SHOWN, DashboardAgentRow, DashboardLane, State,
};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ICON_SM;
use crate::view::theme::{ALPHA_HOVER, FS_CAPTION, RADIUS_XS, SPACE_XS, dim, fg_text, muted};
use crate::view::widgets::{fixed_label, icon_button, is_hovered, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{SPACE_2XS};
use crate::view::theme::{CONTROL_COMPACT, LINE_H_SMALL};

/// Text line with name, model and age.
const TITLE_H: f32 = 16.0;
/// Line with the preview.
const ACTION_H: f32 = CONTROL_COMPACT;
const ROW_H: f32 = TITLE_H + ACTION_H;
const MORE_H: f32 = LINE_H_SMALL;
const GAP: f32 = SPACE_2XS;
const BUTTON_W: f32 = 24.0;

fn shown(card: &DashboardCard) -> usize {
    if card.agents_expanded {
        card.agent_rows.len()
    } else {
        card.agent_rows.len().min(DASHBOARD_AGENT_ROWS_SHOWN)
    }
}

/// Extra card height the agent rows take, including the card's gap before them.
pub(super) fn height(card: &DashboardCard) -> f32 {
    let rows = shown(card);
    if rows == 0 {
        return 0.0;
    }
    let more = if card.agent_rows.len() > DASHBOARD_AGENT_ROWS_SHOWN {
        MORE_H + GAP
    } else {
        0.0
    };
    rows as f32 * (ROW_H + GAP) + more
}

fn lane_of(state: AgentMarkState) -> DashboardLane {
    match state {
        AgentMarkState::Waiting => DashboardLane::NeedsYou,
        AgentMarkState::Working => DashboardLane::Working,
        AgentMarkState::Failed | AgentMarkState::Done => DashboardLane::Done,
    }
}

fn state_label(state: AgentMarkState) -> String {
    match state {
        AgentMarkState::Waiting => tr("dashboard.lane.needs_you"),
        AgentMarkState::Working => tr("dashboard.lane.working"),
        AgentMarkState::Failed => tr("automations.run.status.failed"),
        AgentMarkState::Done => tr("dashboard.lane.done"),
    }
}

fn dot_color(state: AgentMarkState) -> Color {
    if state == AgentMarkState::Failed {
        t().danger
    } else {
        lane_color(lane_of(state))
    }
}

fn title_line(row_data: &DashboardAgentRow, width: f32) -> El {
    let name = if row_data.count > 1 {
        format!("{} ×{}", row_data.name, row_data.count)
    } else {
        row_data.name.clone()
    };
    let since_w = if row_data.since.is_empty() {
        0.0
    } else {
        text_width_px(&row_data.since, FS_CAPTION, false) + 1.0
    };
    let free = (width - 6.0 - since_w - 16.0).max(16.0);
    let model_w = if row_data.model.is_empty() {
        0.0
    } else {
        free * 0.4
    };
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(TITLE_H))
        .align(Align::Center)
        .gap(SPACE_XS)
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(dot_color(row_data.state))
                .radius(RADIUS_XS),
        )
        .child(fixed_label(
            &fit_text(&name, FS_CAPTION, free - model_w, false),
            FS_CAPTION,
            fg_text(),
            TITLE_H,
        ));
    if !row_data.model.is_empty() {
        line = line.child(fixed_label(
            &fit_text(&row_data.model, FS_CAPTION, model_w - 4.0, false),
            FS_CAPTION,
            dim(),
            TITLE_H,
        ));
    }
    line = line.child(spacer());
    if !row_data.since.is_empty() {
        line = line.child(fixed_label(&row_data.since, FS_CAPTION, dim(), TITLE_H));
    }
    line
}

/// Stop for a built-in run, interrupt for a pane agent: not navigation, so beside the row.
fn stop_buttons(state: &State, row_data: &DashboardAgentRow, key: &str) -> Vec<El> {
    let mut buttons = Vec::new();
    if let Some(id) = row_data
        .run_id
        .filter(|_| row_data.state == AgentMarkState::Working)
    {
        let label = format!("{} {}", tr("chat.worker.stop"), row_data.name);
        buttons.push(
            icon_button(
                state,
                AppIcon::Stop,
                &format!("dashboard.agent.stop.{key}"),
                &label,
                ICON_SM,
                muted(),
            )
            .on_press(move |s: &mut State| {
                s.dashboard_stop_agent(id);
            }),
        );
    }
    if let Some(pane_key) = row_data.pane_key.clone().filter(|_| {
        matches!(
            row_data.state,
            AgentMarkState::Working | AgentMarkState::Waiting
        )
    }) {
        let path = row_data.workspace.clone();
        let label = format!("{} {}", tr("nav_flows.agents.interrupt"), row_data.name);
        buttons.push(
            icon_button(
                state,
                AppIcon::Stop,
                &format!("dashboard.agent.interrupt.{key}"),
                &label,
                ICON_SM,
                muted(),
            )
            .on_press(move |s: &mut State| {
                s.dashboard_interrupt_agent(&path, &pane_key);
            }),
        );
    }
    buttons
}

/// One agent: the row is the press target that opens it; stop sits beside it.
fn agent_line(state: &State, row_data: &DashboardAgentRow, key: &str, width: f32) -> El {
    let buttons = stop_buttons(state, row_data, key);
    let press_w = (width - buttons.len() as f32 * (BUTTON_W + GAP)).max(24.0);
    let open_key = format!("dashboard.agent.open.{key}");
    let open_label = format!("{} {}", tr("automations.run.open"), row_data.name);
    let hovered = is_hovered(state, &open_key);
    let path = row_data.workspace.clone();
    let target = row_data.clone();
    let open = crate::view::widgets::press::Pressable::new(open_key, open_label)
        .rest(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            col()
                .size(Size::Fixed(press_w), Size::Fixed(ROW_H))
                .radius(RADIUS_XS)
                .child(title_line(row_data, press_w))
                .child(
                    row()
                        .size(Size::Fixed(press_w), Size::Fixed(ACTION_H))
                        .align(Align::Center)
                        .child(fixed_label(
                            &fit_text(
                                &lumen_i18n::tr_source(&row_data.preview),
                                FS_CAPTION,
                                press_w - 4.0,
                                false,
                            ),
                            FS_CAPTION,
                            muted(),
                            TITLE_H,
                        )),
                ),
            move |s: &mut State| {
                s.dashboard_open_agent(&path, &target);
            },
        );
    row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .align(Align::End)
        .gap(GAP)
        .child(open)
        .children(buttons)
}

/// The agent rows of `card`, or `None` when it has no agent.
pub(super) fn section(state: &State, index: usize, card: &DashboardCard, width: f32) -> Option<El> {
    let rows = shown(card);
    if rows == 0 {
        return None;
    }
    let mut list = col()
        .size(Size::Fixed(width), Size::Fixed(height(card) - GAP))
        .gap(GAP);
    for (position, agent) in card.agent_rows.iter().take(rows).enumerate() {
        let key = format!("{index}.{position}");
        list = list.child(
            col()
                .key(format!("dashboard.agent.{key}"))
                .role("listitem")
                .label(tr_args(
                    "dashboard.card_aria",
                    &[
                        ("name", Arg::Str(&agent.name)),
                        ("status", Arg::Str(&state_label(agent.state))),
                    ],
                ))
                .size(Size::Fixed(width), Size::Fixed(ROW_H))
                .child(agent_line(state, agent, &key, width)),
        );
    }
    if card.agent_rows.len() > DASHBOARD_AGENT_ROWS_SHOWN {
        let hidden = card.agent_rows.len() - rows;
        let label = if card.agents_expanded {
            tr("chat_agents.tool.show_less")
        } else {
            tr_args("automation_dash.agents.more", &[("n", Arg::Usize(hidden))])
        };
        let path = card.path.clone();
        list = list.child(
            row()
                .key(format!("dashboard.agent.more.{index}"))
                .role("button")
                .label(label.clone())
                .size(Size::Fixed(width), Size::Fixed(MORE_H))
                .on_press(move |s: &mut State| s.dashboard_toggle_agents(&path))
                .child(fixed_label(
                    &fit_text(&label, FS_CAPTION, width, false),
                    FS_CAPTION,
                    dim(),
                    MORE_H,
                )),
        );
    }
    Some(list)
}
