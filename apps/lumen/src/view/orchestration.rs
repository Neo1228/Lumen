//! Orchestration page: the task graph with each task's state, dispatches, gates and the mailbox.
//!
//! Tasks are laid out in dependency order (insertion order, which the scheduler preserves) with
//! their dependencies named on each card. A state pill marks pending/ready/running/verifying/
//! review/passed/failed/cancelled; the summary row gives run totals and active dispatches.

use crate::state::i18n::Arg;
use crate::state::{
    OrchestrationRunState as RunState, OrchestrationTask as Task,
    OrchestrationTaskState as TaskState,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, cyan, dim, edges, fg_text, green, muted, over, red,
    yellow,
};
use crate::view::widgets::{fixed_label, fixed_label_semibold, spacer};

fn state_color(state: TaskState) -> Color {
    match state {
        TaskState::Passed => green(),
        TaskState::Failed => red(),
        TaskState::Running | TaskState::Verifying | TaskState::Review => cyan(),
        TaskState::Ready => yellow(),
        TaskState::Pending | TaskState::Cancelled => muted(),
    }
}

fn state_label(state: TaskState) -> String {
    match state {
        TaskState::Pending => tr("orchestration.state.pending"),
        TaskState::Ready => tr("orchestration.state.ready"),
        TaskState::Running => tr("orchestration.state.running"),
        TaskState::Verifying => tr("orchestration.state.verifying"),
        TaskState::Review => tr("orchestration.state.review"),
        TaskState::Passed => tr("orchestration.state.passed"),
        TaskState::Failed => tr("orchestration.state.failed"),
        TaskState::Cancelled => tr("orchestration.state.cancelled"),
    }
}

fn run_state_label(state: RunState) -> String {
    match state {
        RunState::Running => tr("orchestration.run.running"),
        RunState::Completed => tr("orchestration.run.completed"),
        RunState::Failed => tr("orchestration.run.failed"),
        RunState::Cancelled => tr("orchestration.run.cancelled"),
    }
}

fn pill(text: &str, color: Color, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(20.0))
        .radius(999.0)
        .border(over(color, t().card), 1.0)
        .fill(Color::rgba(color.r, color.g, color.b, 24))
        .center()
        .child(El::text(
            fit_text(text, FS_TINY, (width - 16.0).max(24.0), false),
            FS_TINY,
            color,
        ))
}

fn task_card(task: &Task, width: f32) -> (El, f32) {
    let pill_w = 92.0;
    let inner_w = (width - 28.0 - pill_w - 12.0).max(120.0);
    let deps = if task.deps.is_empty() {
        tr("orchestration.no_dependencies")
    } else {
        tr_args(
            "orchestration.depends_on",
            &[("deps", Arg::Str(&task.deps.join(", ")))],
        )
    };
    let meta = format!(
        "{} · {} · {}",
        deps,
        tr_args(
            "orchestration.attempts",
            &[("n", Arg::Usize(task.attempts as usize))]
        ),
        if task.agent.is_empty() {
            tr("orchestration.configured_agent")
        } else {
            task.agent.clone()
        }
    );
    let detail = task
        .error
        .clone()
        .or_else(|| task.summary.clone())
        .or_else(|| task.gate_output.clone())
        .unwrap_or_default();
    let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    let detail_text = fit_text(&detail, FS_TINY, inner_w, false).to_owned();
    let title = fit_text(&task.title, FS_BODY, inner_w, false).to_owned();
    let meta_text = fit_text(&meta, FS_SMALL, inner_w, false).to_owned();
    let gates = if task.gates.is_empty() {
        String::new()
    } else {
        task.gates
            .iter()
            .map(|gate| match gate {
                crate::state::OrchestrationGate::Tests { .. } => tr("orchestration.gate.tests"),
                crate::state::OrchestrationGate::Review { .. } => tr("orchestration.gate.review"),
            })
            .collect::<Vec<_>>()
            .join(" → ")
    };
    let mut col = col()
        .size(
            Size::Fixed(width),
            Size::Fixed(if detail.is_empty() { 66.0 } else { 84.0 }),
        )
        .padding(edges(14.0, 10.0, 14.0, 10.0))
        .gap(3.0)
        .fill(t().card)
        .border(over(state_color(task.state), t().border), 1.0)
        .radius(RADIUS_LG);
    let id_w =
        (crate::view::text::text_width_px(&task.id, FS_BODY, true) + 4.0).min(inner_w * 0.35);
    let gates_w = if gates.is_empty() {
        0.0
    } else {
        (crate::view::text::text_width_px(&gates, FS_TINY, false) + 12.0).min(inner_w * 0.3)
    };
    let title_w = (inner_w - id_w - gates_w - if gates.is_empty() { 8.0 } else { 16.0 }).max(40.0);
    let mut header_children = vec![
        fixed_label_semibold(
            &fit_text(&task.id, FS_BODY, id_w, true),
            FS_BODY,
            fg_text(),
            20.0,
        ),
        fixed_label(
            &fit_text(&title, FS_BODY, title_w, false),
            FS_BODY,
            fg_text(),
            20.0,
        ),
    ];
    if !gates.is_empty() {
        header_children.push(fixed_label(
            &fit_text(&gates, FS_TINY, gates_w, false),
            FS_TINY,
            dim(),
            18.0,
        ));
    }
    col = col.child(
        row()
            .size(Size::Fixed(width - 28.0), Size::Fixed(22.0))
            .gap(8.0)
            .align(Align::Center)
            .children(header_children)
            .child(spacer())
            .child(pill(
                &state_label(task.state),
                state_color(task.state),
                pill_w,
            )),
    );
    col = col.child(fixed_label(&meta_text, FS_SMALL, muted(), 18.0));
    if !detail.is_empty() {
        col = col.child(fixed_label(&detail_text, FS_TINY, muted(), 16.0));
    }
    (col, if detail.is_empty() { 66.0 } else { 84.0 })
}

fn section_title(text: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(26.0))
        .align(Align::Center)
        .child(fixed_label_semibold(text, FS_SMALL, fg_text(), 20.0))
}

pub(super) fn orchestration_body(state: &State, width: f32) -> (El, f32) {
    let run = state.orchestration_view_run();
    let Some(run) = run else {
        let body = col()
            .size(Size::Fixed(width), Size::Fixed(200.0))
            .center()
            .gap(8.0)
            .child(El::text(
                tr("orchestration.empty_title"),
                FS_BODY,
                fg_text(),
            ))
            .child(El::text(tr("orchestration.empty_hint"), FS_SMALL, muted()));
        return (body, 200.0);
    };
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;
    let passed = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Passed)
        .count();
    let active = run
        .tasks
        .iter()
        .filter(|task| task.state.is_active())
        .count();
    let failed = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Failed)
        .count();
    let summary = tr_args(
        "orchestration.summary",
        &[
            ("run", Arg::Str(&run.meta.id)),
            ("state", Arg::Str(&run_state_label(run.state))),
            ("passed", Arg::Usize(passed)),
            ("total", Arg::Usize(run.tasks.len())),
            ("active", Arg::Usize(active)),
            ("failed", Arg::Usize(failed)),
        ],
    );
    blocks.push(
        row()
            .key("orchestration.summary")
            .size(Size::Fixed(width), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(fixed_label(&summary, FS_SMALL, muted(), 17.0)),
    );
    total += 28.0;
    let goal = fit_text(&run.meta.goal, FS_BODY, width - 8.0, false).to_owned();
    blocks.push(
        row()
            .size(Size::Fixed(width), Size::Fixed(26.0))
            .align(Align::Center)
            .child(fixed_label_semibold(&goal, FS_BODY, fg_text(), 20.0)),
    );
    total += 26.0 + 8.0;

    let recovered = state.orchestration_recovered();
    if !recovered.is_empty() {
        let line = tr_args(
            "orchestration.recovered",
            &[("tasks", Arg::Str(&recovered.join(", ")))],
        );
        blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(24.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&line, FS_SMALL, width - 8.0, false),
                    FS_SMALL,
                    yellow(),
                    18.0,
                )),
        );
        total += 24.0;
    }
    total += 6.0;

    blocks.push(section_title(&tr("orchestration.task_graph"), width));
    total += 26.0;
    if run.tasks.is_empty() {
        blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(32.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("orchestration.no_tasks"),
                    FS_SMALL,
                    muted(),
                    18.0,
                )),
        );
        total += 32.0;
    }
    for task in &run.tasks {
        let (card, h) = task_card(task, width);
        blocks.push(card);
        total += h + 8.0;
    }

    // Gate queue: tasks waiting on review or verification.
    let gates: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| matches!(task.state, TaskState::Review | TaskState::Verifying))
        .collect();
    if !gates.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.gates_waiting"), width));
        total += 26.0;
        for task in gates {
            let line = match task.state {
                TaskState::Review => tr_args(
                    "orchestration.gate_review_line",
                    &[("task", Arg::Str(&task.id))],
                ),
                _ => tr_args(
                    "orchestration.gate_tests_line",
                    &[("task", Arg::Str(&task.id))],
                ),
            };
            blocks.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(26.0))
                    .align(Align::Center)
                    .child(fixed_label(
                        &fit_text(&line, FS_SMALL, width - 8.0, false),
                        FS_SMALL,
                        cyan(),
                        18.0,
                    )),
            );
            total += 26.0 + 4.0;
        }
    }

    // Mailbox.
    if !run.messages.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.messages"), width));
        total += 26.0;
        for message in run.messages.iter().rev().take(8) {
            let line = format!("{} → {}: {}", message.from, message.to, message.subject);
            let text = fit_text(&line, FS_SMALL, width - 80.0, false).to_owned();
            blocks.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(24.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(fixed_label(
                        &if message.read {
                            message.created_at.to_string()
                        } else {
                            tr("orchestration.unread")
                        },
                        FS_TINY,
                        if message.read { muted() } else { yellow() },
                        16.0,
                    ))
                    .child(fixed_label(&text, FS_SMALL, muted(), 18.0)),
            );
            total += 24.0 + 2.0;
        }
    }

    let body = col()
        .key("orchestration.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(8.0)
        .children(blocks);
    (body, total)
}
