//! Per-agent rows inside a dashboard card: state, name, model, preview, age, open and stop.

use super::{DashboardCard, lane_color};
use crate::icons::AppIcon;
use crate::state::i18n::Arg;
use crate::state::{
    AgentMarkState, DASHBOARD_AGENT_ROWS_SHOWN, DashboardAgentRow, DashboardLane, State,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_CHIP;
use crate::view::theme::{FS_TINY, dim, fg_text, muted};
use crate::view::widgets::{fixed_label, icon_button, spacer};

/// Text line with name, model and age.
const TITLE_H: f32 = 16.0;
/// Line with the preview and the row's buttons.
const ACTION_H: f32 = 24.0;
const ROW_H: f32 = TITLE_H + ACTION_H;
const MORE_H: f32 = 16.0;
const GAP: f32 = 2.0;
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
        t().destructive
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
        text_width_px(&row_data.since, FS_TINY, false) + 1.0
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
        .gap(4.0)
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(dot_color(row_data.state))
                .radius(RADIUS_CHIP),
        )
        .child(fixed_label(
            &fit_text(&name, FS_TINY, free - model_w, false),
            FS_TINY,
            fg_text(),
            TITLE_H,
        ));
    if !row_data.model.is_empty() {
        line = line.child(fixed_label(
            &fit_text(&row_data.model, FS_TINY, model_w - 4.0, false),
            FS_TINY,
            dim(),
            TITLE_H,
        ));
    }
    line = line.child(spacer());
    if !row_data.since.is_empty() {
        line = line.child(fixed_label(&row_data.since, FS_TINY, dim(), TITLE_H));
    }
    line
}

fn action_line(state: &State, row_data: &DashboardAgentRow, key: &str, width: f32) -> El {
    let stop_id = row_data
        .run_id
        .filter(|_| row_data.state == AgentMarkState::Working);
    let interrupt = row_data.pane_key.clone().filter(|_| {
        matches!(
            row_data.state,
            AgentMarkState::Working | AgentMarkState::Waiting
        )
    });
    let buttons = if stop_id.is_some() || interrupt.is_some() {
        2.0
    } else {
        1.0
    };
    let preview_w = (width - buttons * (BUTTON_W + GAP) - 4.0).max(8.0);
    let path = row_data.workspace.clone();
    let target = row_data.clone();
    let open_label = format!("{} {}", tr("automations.run.open"), row_data.name);
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(ACTION_H))
        .align(Align::Center)
        .gap(GAP)
        .child(fixed_label(
            &fit_text(&row_data.preview, FS_TINY, preview_w, false),
            FS_TINY,
            muted(),
            TITLE_H,
        ))
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::MessageSquare,
                &format!("dashboard.agent.open.{key}"),
                &open_label,
                11.0,
                muted(),
            )
            .on_press(move |s: &mut State| {
                s.dashboard_open_agent(&path, &target);
            }),
        );
    if let Some(id) = stop_id {
        let stop_label = format!("{} {}", tr("chat.worker.stop"), row_data.name);
        line = line.child(
            icon_button(
                state,
                AppIcon::Stop,
                &format!("dashboard.agent.stop.{key}"),
                &stop_label,
                11.0,
                muted(),
            )
            .on_press(move |s: &mut State| {
                s.dashboard_stop_agent(id);
            }),
        );
    }
    if let Some(pane_key) = interrupt {
        let path = row_data.workspace.clone();
        let label = format!("{} {}", tr("nav_flows.agents.interrupt"), row_data.name);
        line = line.child(
            icon_button(
                state,
                AppIcon::Stop,
                &format!("dashboard.agent.interrupt.{key}"),
                &label,
                11.0,
                muted(),
            )
            .on_press(move |s: &mut State| {
                s.dashboard_interrupt_agent(&path, &pane_key);
            }),
        );
    }
    line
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
                .child(title_line(agent, width))
                .child(action_line(state, agent, &key, width)),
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
                    &fit_text(&label, FS_TINY, width, false),
                    FS_TINY,
                    dim(),
                    MORE_H,
                )),
        );
    }
    Some(list)
}
