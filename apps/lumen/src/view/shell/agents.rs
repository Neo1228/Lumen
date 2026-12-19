//! Agent cards, rows and detail panel of the sidebar, and the colours that mark run and tool status.

#![allow(dead_code)]

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{AgentRole, AgentRun, RoleKind, RunState};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{
    fit_text, fit_text_owned, format_duration, mono_width, shorten, text_width_px,
};
use crate::view::theme::{
    ALPHA_EDGE, ALPHA_HOVER_STRONG, ALPHA_SOFT, ALPHA_SUBTLE, FS_CAPTION, FS_LABEL, FS_MICRO,
    FS_SMALL, FS_TINY, LINE_H_MICRO, RADIUS_LG, RADIUS_MD, accent, blue, control_border, cyan, dim,
    fg_body, fg_text, green, muted, red, select_border, select_fill, yellow,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, sized_label, spacer,
};
use lumen_framework::FontWeight;

/// Main-agent card heights: title row only (2+20+2) vs title + status line.
pub(in crate::view) const AGENT_CARD_TITLE_H: f32 = 24.0;

pub(in crate::view) const AGENT_CARD_DETAIL_H: f32 = 44.0;

pub(in crate::view) fn agent_card_label(state: &State) -> (String, Color) {
    if !state.pending_approvals().is_empty() {
        (tr("shell.agents.waiting"), yellow())
    } else if state.busy() {
        (tr("shell.agents.thinking"), yellow())
    } else if state.active_agents() > 0 {
        (tr("shell.agents.running"), cyan())
    } else if state.is_active() {
        (tr("shell.agents.working"), yellow())
    } else {
        (tr("shell.agents.ready"), green())
    }
}

/// Status line under "Main agent" only renders when it adds information.
pub(in crate::view) fn agent_card_has_detail(state: &State) -> bool {
    let (label, _) = agent_card_label(state);
    let ready = tr("shell.agents.ready");
    let redundant = state.status_kind() == crate::state::StatusKind::Ready
        || state.status().eq_ignore_ascii_case(&ready)
        || state.status().eq_ignore_ascii_case(&label);
    !redundant || !state.inspector().diagnostics.is_empty()
}

pub(in crate::view) fn agent_card_height(state: &State) -> f32 {
    if agent_card_has_detail(state) {
        AGENT_CARD_DETAIL_H
    } else {
        AGENT_CARD_TITLE_H
    }
}

pub(in crate::view) fn agent_card(state: &State, width: f32) -> El {
    let (state_label, state_color) = agent_card_label(state);
    let diag_count = state.inspector().diagnostics.len();
    let inner_w = (width - 32.0).max(80.0);
    let main_label = tr("shell.agents.main");
    let title_w = text_width_px(&main_label, 14.0, true) + 1.0;
    let label_budget = (inner_w - title_w - 6.0).max(40.0);
    let state_label = fit_text(&state_label, FS_CAPTION, label_budget, false);
    let diag_label =
        (diag_count > 0).then(|| tr_args("shell.agents.diag", &[("n", Arg::Usize(diag_count))]));
    let diag_w = diag_label
        .as_deref()
        .map(|label| text_width_px(label, FS_TINY, false) + 1.0 + 6.0)
        .unwrap_or(0.0);
    let ready_label = tr("shell.agents.ready");
    let status_text = if state.status_kind() == crate::state::StatusKind::Ready
        || state.status().eq_ignore_ascii_case(&ready_label)
        || state.status().eq_ignore_ascii_case(&state_label)
    {
        String::new()
    } else {
        fit_text(
            state.status(),
            FS_SMALL,
            (inner_w - diag_w - 2.0).max(40.0),
            false,
        )
    };
    col()
        .key("agent.card")
        .size(Size::Grow(1.0), Size::Fixed(agent_card_height(state)))
        .padding(Edges::xy(8.0, 2.0))
        .gap(2.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(6.0)
                .child(sized_label(
                    &main_label,
                    14.0,
                    fg_text(),
                    19.0,
                    FontWeight::SemiBold,
                    true,
                ))
                .child(spacer())
                .child(fixed_label_medium(
                    &state_label,
                    FS_CAPTION,
                    state_color,
                    16.0,
                )),
        )
        .child(if status_text.is_empty() && diag_count == 0 {
            row().size(Size::Grow(1.0), Size::Fixed(0.0))
        } else {
            row()
                .size(Size::Grow(1.0), Size::Fixed(17.0))
                .align(Align::Center)
                .gap(6.0)
                .child(fixed_label(&status_text, FS_CAPTION, muted(), 16.0))
                .child(spacer())
                .child(if let Some(label) = diag_label {
                    fixed_label_medium(&label, FS_TINY, yellow(), 15.0)
                } else {
                    row().size(Size::Fixed(0.0), Size::Fixed(0.0))
                })
        })
}

pub(in crate::view) fn agent_row(state: &State, run: &AgentRun, selected: bool, width: f32) -> El {
    let color = agent_role_color(run.role);
    let active = run.status.is_active();
    let id = run.id;
    let right_w = if active { 26.0 } else { 42.0 };
    let col_w = (width - 32.0 - 24.0 - right_w - 16.0).max(60.0);
    let title = format!("{} #{}", run.role.label(), run.id);
    let title = fit_text_owned(title, FS_LABEL, col_w, false);
    let subtitle = fit_text(&run.title, FS_TINY, col_w, false);
    let agent_key = format!("agent.{}", run.id);
    let hovered = is_hovered(state, &agent_key);
    let mut el = row()
        .button(
            agent_key,
            format!("{} #{} {}", run.role.label(), run.id, run.title),
        )
        .role("listitem")
        .checked(selected)
        .size(
            Size::Grow(1.0),
            Size::Fixed(crate::theme_tokens::dense(46.0, 38.0)),
        )
        .radius(RADIUS_LG)
        .padding(Edges::xy(8.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| {
            s.open_worker_sheet(id);
        });
    if selected {
        el = el.fill(select_fill()).border(select_border(), 1.0);
    } else if hovered {
        el = el.fill(fg_u8(ALPHA_SUBTLE));
    }
    let status_color = run_state_color(run.status);
    let right = if active {
        let stop_key = format!("agent.stop.{}", run.id);
        let stop_hovered = is_hovered(state, &stop_key);
        row()
            .button(stop_key, tr("shell.agents.stop"))
            .size(Size::Fixed(26.0), Size::Fixed(26.0))
            .fill(if stop_hovered {
                fg_u8(34)
            } else {
                fg_u8(ALPHA_HOVER_STRONG)
            })
            .border(control_border(), 1.0)
            .radius(RADIUS_MD)
            .center()
            .on_press(move |s: &mut State| {
                s.cancel_agent(id);
            })
            .child(El::icon(icons::svg(AppIcon::Stop), 11.0, fg_text()))
    } else {
        row()
            .size(Size::Fixed(42.0), Size::Fixed(18.0))
            .align(Align::Center)
            .justify(Justify::End)
            .child(fixed_label_medium(
                run.status.label(),
                FS_CAPTION,
                status_color,
                16.0,
            ))
    };
    el.child(
        row()
            .size(Size::Fixed(24.0), Size::Fixed(24.0))
            .fill(fg_u8(ALPHA_SOFT))
            .border(fg_u8(ALPHA_EDGE), 1.0)
            .radius(7.0)
            .center()
            .child(fixed_label_semibold(
                run.role.badge(),
                FS_SMALL,
                color,
                16.0,
            )),
    )
    .child(
        col()
            .size(Size::Grow(1.0), Size::Fixed(36.0))
            .gap(2.0)
            .child(fixed_label_medium(
                &title,
                FS_LABEL,
                if selected { fg_text() } else { fg_body() },
                18.0,
            ))
            .child(fixed_label(
                &subtitle,
                FS_TINY,
                if selected { fg_body() } else { muted() },
                15.0,
            )),
    )
    .child(right)
}

pub(in crate::view) fn agent_detail(run: &AgentRun, width: f32) -> El {
    let empty_preview = tr("shell.agents.no_output");
    let preview = run
        .output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(if run.detail.is_empty() {
            empty_preview.as_str()
        } else {
            &run.detail
        });
    let inner_w = (width - 32.0).max(80.0);
    let duration = format_duration(u64::from(run.elapsed()));
    let meta = tr_args(
        "shell.agents.meta",
        &[
            ("duration", Arg::Str(&duration)),
            (
                "tokens",
                Arg::Usize(usize::try_from(run.tokens).unwrap_or(0)),
            ),
        ],
    );
    let meta_w = text_width_px(&meta, FS_TINY, false);
    let heading = fit_text(
        &format!("#{} {} · {}", run.id, run.role.label(), run.status.label()),
        FS_CAPTION,
        (inner_w - meta_w - 8.0).max(30.0),
        false,
    );
    let detail = fit_text(&run.detail, FS_CAPTION, (inner_w - 2.0).max(30.0), false);
    let preview = fit_text(preview, FS_CAPTION, (inner_w - 2.0).max(30.0), false);
    col()
        .key(format!("agent.detail.{}", run.id))
        .size(Size::Grow(1.0), Size::Fixed(84.0))
        .fill(fg_u8(ALPHA_SUBTLE))
        .border(fg_u8(28), 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::xy(8.0, 8.0))
        .gap(4.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .align(Align::Center)
                .gap(8.0)
                .child(fixed_label_medium(&heading, FS_CAPTION, fg_body(), 16.0))
                .child(spacer())
                .child(fixed_label(&meta, FS_TINY, dim(), 15.0)),
        )
        .child(fixed_label(&detail, FS_CAPTION, muted(), 17.0))
        .child(fixed_label(&preview, FS_CAPTION, dim(), 17.0))
}

pub(in crate::view) fn activity_row(tool: &crate::state::ToolNote, index: usize, width: f32) -> El {
    let color = tool_status_color(&tool.status);
    let name = shorten(&tool.name, 14);
    let name_w = mono_width(&name, FS_CAPTION);
    let status = fit_text(&tool.status, FS_MICRO, 46.0, false);
    let status_w = text_width_px(&status, FS_MICRO, false);
    let detail = fit_text(
        &tool.detail,
        FS_CAPTION,
        (width - 32.0 - 24.0 - name_w - status_w - 2.0).max(30.0),
        false,
    );
    row()
        .key(format!("activity.{index}"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(crate::theme_tokens::dense(26.0, 22.0)),
        )
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::mono(name, FS_CAPTION, color).size(Size::Fixed(name_w + 1.0), Size::Fixed(16.0)))
        .child(fixed_label(&detail, FS_CAPTION, dim(), 16.0))
        .child(spacer())
        .child(
            El::text(status, FS_MICRO, muted())
                .size(Size::Fixed(status_w + 1.0), Size::Fixed(LINE_H_MICRO + 1.0)),
        )
}

pub(in crate::view) fn recent_tools(state: &State) -> Vec<&crate::state::ToolNote> {
    let mut tools = Vec::with_capacity(8);
    if let Some(session) = state.active_session() {
        for msg in session.messages.iter().rev() {
            if msg.role != RoleKind::Assistant {
                continue;
            }
            for note in msg.tools.iter().rev() {
                tools.push(note);
                if tools.len() >= 8 {
                    return tools;
                }
            }
            if !msg.tools.is_empty() {
                break;
            }
        }
    }
    tools
}

pub(in crate::view) fn agent_role_color(role: AgentRole) -> Color {
    match role {
        AgentRole::Scout => blue(),
        AgentRole::Reviewer => accent(),
        AgentRole::Worker => green(),
        AgentRole::Tester => yellow(),
    }
}

pub(in crate::view) fn run_state_color(state: RunState) -> Color {
    match state {
        RunState::Running => cyan(),
        RunState::Done => green(),
        RunState::Failed => red(),
        RunState::Cancelled => dim(),
    }
}

pub(in crate::view) fn tool_status_color(status: &str) -> Color {
    let lower = status.to_lowercase();
    if lower.contains("error") || lower.contains("fail") || lower.contains("denied") {
        red()
    } else if lower.contains("run") || lower.contains("start") || lower.contains("…") {
        yellow()
    } else if lower.contains("done") || lower.contains("ok") || lower.contains("complete") {
        green()
    } else {
        cyan()
    }
}
