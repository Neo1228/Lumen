//! Orchestration page: the task graph with each task's state, dispatches, gates and the mailbox.
//!
//! Tasks are laid out in dependency order (insertion order, which the scheduler preserves) with
//! their dependencies named on each card. A state pill marks pending/ready/running/verifying/
//! review/passed/failed/cancelled; the summary row gives run totals and active dispatches.

use crate::icons::AppIcon;
use crate::state::i18n::Arg;
use crate::state::i18n::{current, format_datetime};
use crate::state::{
    OrchestrationDecider as Decider, OrchestrationPermission as Permission,
    OrchestrationPermissionStatus as PermissionStatus, OrchestrationRunState as RunState,
    OrchestrationTask as Task, OrchestrationTaskState as TaskState, localized_error,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_PILL;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, cyan, dim, edges, fg_text, green, muted, over, red,
    wash, yellow,
};
use crate::view::widgets::{fixed_label, fixed_label_semibold, icon_button, spacer};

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
        .radius(RADIUS_PILL)
        .border(over(color, t().card), 1.0)
        .fill(wash(color, 24))
        .center()
        .child(fixed_label(
            &fit_text(text, FS_TINY, (width - 16.0).max(24.0), false),
            FS_TINY,
            color,
            16.0,
        ))
}

fn task_card(state: &State, task: &Task, retry: bool, width: f32) -> (El, f32) {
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
        .as_deref()
        .map(localized_error)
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
                crate::state::OrchestrationGate::Spec(_) => tr("chat_agents.spec.gate"),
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
    let id_w = (text_width_px(&task.id, FS_BODY, true) + 4.0).min(inner_w * 0.35);
    let gates_w = if gates.is_empty() {
        0.0
    } else {
        (text_width_px(&gates, FS_TINY, false) + 12.0).min(inner_w * 0.3)
    };
    let retry_label = tr("fixup.orchestration.retry");
    let retry_w = if retry {
        button_width(&retry_label, 64.0, width / 3.0)
    } else {
        0.0
    };
    let taken = id_w + gates_w + retry_w + if retry { 8.0 } else { 0.0 };
    let title_w = (inner_w - taken - if gates.is_empty() { 8.0 } else { 16.0 }).max(40.0);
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
            // The Retry button needs the full 24px target.
            .size(
                Size::Fixed(width - 28.0),
                Size::Fixed(if retry { 24.0 } else { 22.0 }),
            )
            .gap(8.0)
            .align(Align::Center)
            .children(header_children)
            .child(spacer())
            .child(pill(
                &state_label(task.state),
                state_color(task.state),
                pill_w,
            ))
            .children(retry.then(|| {
                let id = task.id.clone();
                crate::view::widgets::small_button(
                    state,
                    &retry_label,
                    &format!("orchestration.task.{}.retry", task.id),
                    retry_w,
                )
                .size(Size::Fixed(retry_w), Size::Fixed(24.0))
                .on_press(move |s: &mut State| s.orchestration_retry_task(&id))
            })),
    );
    col = col.child(fixed_label(&meta_text, FS_SMALL, muted(), 18.0));
    if !detail.is_empty() {
        col = col.child(fixed_label(&detail_text, FS_TINY, muted(), 16.0));
    }
    (col, if detail.is_empty() { 66.0 } else { 84.0 })
}

/// A task's acceptance criteria, numbered, each with what judges it and how it stands. `None`
/// for a task without a spec gate.
fn spec_card(task: &Task, width: f32) -> Option<(El, f32)> {
    let spec = task.gates.iter().find_map(|gate| match gate {
        crate::state::OrchestrationGate::Spec(spec) => Some(spec),
        _ => None,
    })?;
    let inner = width - 28.0;
    let line = |text: &str, color: Color| {
        row()
            .size(Size::Fixed(inner), Size::Fixed(20.0))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(text, FS_SMALL, inner, false),
                FS_SMALL,
                color,
                18.0,
            ))
    };
    let title = tr_args("chat_agents.spec.title", &[("task", Arg::Str(&task.id))]);
    let mut rows = vec![
        row()
            .size(Size::Fixed(inner), Size::Fixed(20.0))
            .align(Align::Center)
            .child(fixed_label_semibold(
                &fit_text(&title, FS_SMALL, inner, true),
                FS_SMALL,
                fg_text(),
                18.0,
            )),
    ];
    let mut height = 20.0;
    let goals = std::iter::once((&spec.goal, "chat_agents.spec.goal")).chain(
        spec.non_goals
            .iter()
            .map(|text| (text, "chat_agents.spec.non_goal")),
    );
    for (text, id) in goals {
        if !text.trim().is_empty() {
            rows.push(line(&tr_args(id, &[("text", Arg::Str(text))]), muted()));
            height += 20.0;
        }
    }
    for (number, criterion) in spec.numbered() {
        let judged = task.judgement(number);
        let (verdict, color) = match judged.map(|result| result.passed) {
            Some(true) => (tr("chat_agents.evidence.passed"), green()),
            Some(false) => (tr("chat_agents.spec.failed"), red()),
            None => (tr("chat_agents.spec.waiting"), dim()),
        };
        let how = if criterion.check.is_empty() {
            tr(match judged.map(|result| result.by.label()) {
                Some("person") => "chat_agents.evidence.by_person",
                Some(_) => "chat_agents.evidence.by_session",
                None => "chat_agents.spec.approval",
            })
        } else {
            criterion.check.join(" ")
        };
        let pill_w = button_width(&verdict, 64.0, inner * 0.25);
        let how_w = (text_width_px(&how, FS_TINY, false) + 8.0).min(inner * 0.35);
        let text_w = (inner - pill_w - how_w - 16.0).max(60.0);
        let text = format!("{number}. {}", criterion.text);
        rows.push(
            row()
                .size(Size::Fixed(inner), Size::Fixed(24.0))
                .gap(8.0)
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&text, FS_SMALL, text_w, false),
                    FS_SMALL,
                    fg_text(),
                    18.0,
                ))
                .child(spacer())
                .child(fixed_label(
                    &fit_text(&how, FS_TINY, how_w, false),
                    FS_TINY,
                    muted(),
                    16.0,
                ))
                .child(pill(&verdict, color, pill_w)),
        );
        height += 24.0;
    }
    height += 20.0;
    let card = col()
        .key(format!("orchestration.spec.{}", task.id))
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(14.0, 10.0, 14.0, 10.0))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_LG)
        .children(rows);
    Some((card, height))
}

/// What a task waiting on a gate is waiting for.
fn gate_line(task: &Task) -> String {
    let review = task.state == TaskState::Review;
    let id = ("task", Arg::Str(&task.id));
    let Some(spec) = task.current_spec() else {
        let key = if review {
            "orchestration.gate_review_line"
        } else {
            "orchestration.gate_tests_line"
        };
        return tr_args(key, &[id]);
    };
    if !review {
        return tr_args("chat_agents.spec.line_checks", &[id]);
    }
    if !task.waits_for_person() {
        return tr_args("chat_agents.spec.line_session", &[id]);
    }
    let numbers: Vec<String> = spec.unbound().iter().map(u32::to_string).collect();
    tr_args(
        "chat_agents.spec.line_person",
        &[id, ("numbers", Arg::Str(&numbers.join(", ")))],
    )
}

fn section_title(text: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(26.0))
        .align(Align::Center)
        .child(fixed_label_semibold(text, FS_SMALL, fg_text(), 20.0))
}

/// The width a button label asks for, never under `min` and never past `max`.
fn button_width(label: &str, min: f32, max: f32) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0)
        .max(min)
        .min(max)
}

/// The run picker (newest first) and Cancel for a run that is still going.
fn run_controls(state: &State, width: f32, runs: usize, running: bool) -> El {
    let at = state.orchestration_run_position();
    let mut controls = row()
        .key("orchestration.controls")
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .gap(8.0)
        .align(Align::Center);
    if runs > 1 {
        let label = tr_args(
            "fixup.orchestration.run_of",
            &[("n", Arg::Usize(at + 1)), ("total", Arg::Usize(runs))],
        );
        controls = controls
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronLeft,
                    "orchestration.run.newer",
                    &tr("fixup.orchestration.newer"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.orchestration_show_run(-1)),
            )
            .child(fixed_label(&label, FS_SMALL, muted(), 18.0))
            .child(
                icon_button(
                    state,
                    AppIcon::ChevronRight,
                    "orchestration.run.older",
                    &tr("fixup.orchestration.older"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.orchestration_show_run(1)),
            );
    }
    if running {
        let label = tr(if state.orchestration_cancel_armed() {
            "fixup.orchestration.cancel_confirm"
        } else {
            "fixup.orchestration.cancel_run"
        });
        let button_w = button_width(&label, 96.0, width / 2.0);
        controls = controls.child(spacer()).child(
            crate::view::widgets::small_button(state, &label, "orchestration.cancel", button_w)
                .on_press(|s: &mut State| s.orchestration_cancel_run()),
        );
    }
    controls
}

/// One task waiting on a gate; a review gate carries Approve and Reject.
fn gate_row(state: &State, task: &str, line: &str, review: bool, width: f32) -> El {
    let approve = tr("fixup.orchestration.approve");
    let reject = tr("fixup.orchestration.reject");
    let approve_w = button_width(&approve, 72.0, width / 3.0);
    let reject_w = button_width(&reject, 72.0, width / 3.0);
    let text_w = if review {
        width - approve_w - reject_w - 24.0
    } else {
        width - 8.0
    };
    let mut out = row()
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(line, FS_SMALL, text_w, false),
            FS_SMALL,
            cyan(),
            18.0,
        ));
    if review {
        let (yes, no) = (task.to_owned(), task.to_owned());
        out = out
            .child(spacer())
            .child(
                crate::view::widgets::small_button(
                    state,
                    &approve,
                    &format!("orchestration.gate.{task}.approve"),
                    approve_w,
                )
                .on_press(move |s: &mut State| s.orchestration_decide_gate(&yes, true)),
            )
            .child(
                crate::view::widgets::small_button(
                    state,
                    &reject,
                    &format!("orchestration.gate.{task}.reject"),
                    reject_w,
                )
                .on_press(move |s: &mut State| s.orchestration_decide_gate(&no, false)),
            );
    }
    out
}

/// One permission request: what the worker asked and why, then Allow / Deny while it waits or
/// who answered it. Returns the card and its height.
fn permission_card(state: &State, request: &Permission, width: f32) -> (El, f32) {
    let pending = request.status == PermissionStatus::Pending;
    let button_w = 72.0;
    let text_w = if pending {
        width - 2.0 * button_w - 24.0 - 16.0
    } else {
        width - 24.0
    }
    .max(120.0);
    let title = format!("{} · {}: {}", request.id, request.task_id, request.action);
    let detail = if pending {
        request.reason.clone()
    } else {
        let who = match request.decided_by {
            Some(Decider::Coordinator) => "coordinator",
            _ => "user",
        };
        let status = match (request.status, who) {
            (PermissionStatus::Allowed, "coordinator") => "orchestration.allowed_by_coordinator",
            (PermissionStatus::Allowed, _) => "orchestration.allowed_by_user",
            (_, "coordinator") => "orchestration.denied_by_coordinator",
            _ => "orchestration.denied_by_user",
        };
        if request.decision_reason.is_empty() {
            tr(status)
        } else {
            format!("{}: {}", tr(status), request.decision_reason)
        }
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(40.0))
        .gap(2.0)
        .child(fixed_label_semibold(
            &fit_text(&title, FS_BODY, text_w, true),
            FS_BODY,
            fg_text(),
            20.0,
        ));
    text = text.child(fixed_label(
        &fit_text(&detail, FS_SMALL, text_w, false),
        FS_SMALL,
        muted(),
        18.0,
    ));
    let mut card = row()
        .key(format!("orchestration.permission.{}", request.id))
        .size(Size::Fixed(width), Size::Fixed(56.0))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_LG)
        .padding(edges(12.0, 8.0, 12.0, 8.0))
        .align(Align::Center)
        .gap(8.0)
        .child(text);
    if pending {
        let id = request.id.clone();
        let deny_id = request.id.clone();
        card = card
            .child(spacer())
            .child(
                crate::view::widgets::small_button(
                    state,
                    &tr("orchestration.allow"),
                    &format!("orchestration.permission.{}.allow", request.id),
                    button_w,
                )
                .on_press(move |s: &mut State| s.orchestration_answer_permission(&id, true)),
            )
            .child(
                crate::view::widgets::small_button(
                    state,
                    &tr("orchestration.deny"),
                    &format!("orchestration.permission.{}.deny", request.id),
                    button_w,
                )
                .on_press(move |s: &mut State| s.orchestration_answer_permission(&deny_id, false)),
            );
    }
    (card, 56.0)
}

pub(super) fn orchestration_body(state: &State, width: f32) -> (El, f32) {
    let run = state.orchestration_view_run();
    let Some(run) = run else {
        let mut actions = row()
            .size(Size::Fixed(width.min(360.0)), Size::Fixed(24.0))
            .gap(8.0)
            .justify(Justify::Center)
            .child(
                crate::view::widgets::small_button(
                    state,
                    &tr("chat.tool.copy_command"),
                    "orchestration.empty.copy",
                    112.0,
                )
                .on_press(|s: &mut State| {
                    let command = s.orchestration_start_command();
                    s.copy_text(&command, "command");
                }),
            )
            .child(
                crate::view::widgets::small_button(
                    state,
                    &tr("fixup.palette.open_terminal"),
                    "orchestration.empty.terminal",
                    96.0,
                )
                .on_press(|s: &mut State| s.open_terminal()),
            );
        actions = actions.key("orchestration.empty.actions");
        let body = col()
            .size(Size::Fixed(width), Size::Fixed(200.0))
            .center()
            .gap(8.0)
            .child(El::text(
                tr("orchestration.empty_title"),
                FS_BODY,
                fg_text(),
            ))
            .child(El::text(tr("orchestration.empty_hint"), FS_SMALL, muted()))
            .child(actions);
        return (body, 200.0);
    };
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;
    let running = run.state == RunState::Running;
    let runs = state.orchestration_runs().len();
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

    if runs > 1 || running {
        blocks.push(run_controls(state, width, runs, running));
        total += 28.0 + 8.0;
    }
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

    let judged = run.tasks.iter().any(|task| !task.criteria.is_empty());
    if judged {
        let label = tr("chat_agents.spec.ledger");
        let button_w = button_width(&label, 96.0, width / 2.0);
        blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(28.0))
                .align(Align::Center)
                .child(
                    crate::view::widgets::small_button(
                        state,
                        &label,
                        "orchestration.ledger",
                        button_w,
                    )
                    .on_press(|s: &mut State| s.orchestration_open_ledger()),
                ),
        );
        total += 28.0 + 8.0;
    }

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
        let ended = |state: TaskState| matches!(state, TaskState::Failed | TaskState::Cancelled);
        // Offered where the engine will take it: nothing it waits for has ended without passing.
        let retry = ended(task.state)
            && !run
                .tasks
                .iter()
                .any(|dep| task.deps.contains(&dep.id) && ended(dep.state));
        let (card, h) = task_card(state, task, retry, width);
        blocks.push(card);
        total += h + 8.0;
        if let Some((card, h)) = spec_card(task, width) {
            blocks.push(card);
            total += h + 8.0;
        }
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
            let review = task.state == TaskState::Review;
            blocks.push(gate_row(state, &task.id, &gate_line(task), review, width));
            total += 28.0 + 4.0;
        }
    }

    // Worker permission requests: pending ones first, answered ones as history.
    if !run.permissions.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.permissions"), width));
        total += 26.0;
        let mut requests: Vec<&Permission> = run.permissions.iter().collect();
        requests.sort_by_key(|request| request.status != PermissionStatus::Pending);
        for request in requests.into_iter().take(8) {
            let (card, h) = permission_card(state, request, width);
            blocks.push(card);
            total += h + 8.0;
        }
    }

    // Mailbox.
    if !run.messages.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.messages"), width));
        total += 26.0;
        for message in run.messages.iter().rev().take(8) {
            let line = format!("{} → {}: {}", message.from, message.to, message.subject);
            let text = fit_text(&line, FS_SMALL, width - 170.0, false).to_owned();
            blocks.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(24.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(fixed_label(
                        &if message.read {
                            format_datetime(current(), message.created_at as i64)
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
