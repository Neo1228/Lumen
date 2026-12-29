//! Orchestration page: the task graph with each task's state, dispatches, gates and the mailbox.
//!
//! Tasks are laid out in dependency order (insertion order, which the scheduler preserves) with
//! their dependencies named on each card. A state pill marks pending/ready/running/verifying/
//! review/passed/failed/cancelled; the summary row gives run totals and active dispatches.

use crate::icons::AppIcon;
use crate::state::approval_reading::permission_subject;
use crate::state::attention_list::BY_PHONE;
use crate::state::i18n::format_datetime;
use crate::state::{
    OrchestrationDecider as Decider, OrchestrationPermission as Permission,
    OrchestrationPermissionStatus as PermissionStatus, OrchestrationRole, OrchestrationRun as Run,
    OrchestrationRunState as RunState, OrchestrationTask as Task,
    OrchestrationTaskState as TaskState, localized_error,
};
use crate::view::approval::{Excerpt, excerpt};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, text_width_px_weight, wrap_to_width};
use crate::view::theme::RADIUS_PILL;
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, cyan, dim, edges, fg_text, green, muted, over, red,
    wash, yellow,
};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    fixed_label, fixed_label_semibold, icon_button, segment_group, segment_group_height, spacer,
};
use lumen_framework::{AccessInfo, FontWeight, Live};
use lumen_i18n::Arg;
use lumen_i18n::current;

/// Height of a task waiting for a review, with its two answers.
const REVIEW_H: f32 = 40.0;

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
            Button::new(
                ButtonSpec::new("orchestration.cancel", &label)
                    .variant(ButtonVariant::DangerOutline)
                    .size(ButtonSize::Sm24)
                    .width(button_w),
            )
            .on_press(|s: &mut State| s.orchestration_cancel_run())
            .build(state),
        );
    }
    controls
}

/// A decision button: `primary` for the answer that unblocks the run.
fn decision_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(
        ButtonSpec::new(key, label)
            .variant(if primary {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Outline
            })
            .size(ButtonSize::Sm24)
            .width(width),
    )
    .on_press(press)
    .build(state)
}

/// One task whose tests are running: nothing for a person to answer.
fn gate_row(line: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(line, FS_SMALL, width - 8.0, false),
            FS_SMALL,
            cyan(),
            18.0,
        ))
}

/// One task that waits for a review, with Approve and Reject.
fn review_card(state: &State, task: &str, line: &str, width: f32) -> El {
    let approve = tr("fixup.orchestration.approve");
    let reject = tr("fixup.orchestration.reject");
    let approve_w = button_width(&approve, 72.0, width / 3.0);
    let reject_w = button_width(&reject, 72.0, width / 3.0);
    let text_w = (width - approve_w - reject_w - 24.0 - 24.0).max(60.0);
    let (yes, no) = (task.to_owned(), task.to_owned());
    row()
        .size(Size::Fixed(width), Size::Fixed(REVIEW_H))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_LG)
        .padding(edges(12.0, 8.0, 12.0, 8.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(line, FS_SMALL, text_w, false),
            FS_SMALL,
            fg_text(),
            18.0,
        ))
        .child(spacer())
        .child(decision_button(
            state,
            &format!("orchestration.gate.{task}.approve"),
            &approve,
            true,
            approve_w,
            move |s: &mut State| s.orchestration_decide_gate(&yes, true),
        ))
        .child(decision_button(
            state,
            &format!("orchestration.gate.{task}.reject"),
            &reject,
            false,
            reject_w,
            move |s: &mut State| s.orchestration_decide_gate(&no, false),
        ))
}

/// How an answered request reads: who answered it, or that nobody did in time.
fn decided_line(request: &Permission) -> String {
    let allowed = request.status == PermissionStatus::Allowed;
    let phone = request.decision_reason == BY_PHONE;
    let id = match request.decided_by {
        Some(Decider::Timeout) => return tr("surfaces.orchestration.timed_out"),
        Some(Decider::Coordinator) if allowed => "orchestration.allowed_by_coordinator",
        Some(Decider::Coordinator) => "orchestration.denied_by_coordinator",
        Some(Decider::User) if phone && allowed => "surfaces.orchestration.allowed_phone",
        Some(Decider::User) if phone => "surfaces.orchestration.denied_phone",
        Some(Decider::User) if allowed => "orchestration.allowed_by_user",
        Some(Decider::User) => "orchestration.denied_by_user",
        Some(Decider::Other) | None if allowed => "surfaces.orchestration.allowed",
        Some(Decider::Other) | None => "surfaces.orchestration.denied",
    };
    if phone || request.decision_reason.is_empty() {
        tr(id)
    } else {
        format!("{}: {}", tr(id), request.decision_reason)
    }
}

/// One permission request: what the worker asked and why, then Allow / Deny while it waits or
/// who answered it. Returns the card and its height.
fn permission_card(state: &State, request: &Permission, place: usize, width: f32) -> (El, f32) {
    let pending = request.status == PermissionStatus::Pending;
    let (allow, deny) = (tr("orchestration.allow"), tr("orchestration.deny"));
    let allow_w = button_width(&allow, 72.0, width / 3.0);
    let deny_w = button_width(&deny, 72.0, width / 3.0);
    let text_w = if pending {
        // The card's padding and its three gaps, so the buttons stay inside it.
        width - allow_w - deny_w - 24.0 - 24.0
    } else {
        width - 24.0
    }
    .max(120.0);
    let title = format!("{} · {}: {}", request.id, request.task_id, request.action);
    // The action is what Allow runs: when its one line cannot hold it, it gets rows of its own.
    let elided = pending
        && (request.action.contains('\n')
            || text_width_px_weight(&title, FS_BODY, FontWeight::SemiBold) > text_w
            || lumen_core::visible::reveal(&request.action) != request.action.as_str());
    let action = elided.then(|| excerpt(state, &request.action, FS_SMALL, text_w));
    // A card that moves up takes the last one's Allow: it stays off for a moment.
    let armed = !pending
        || state.place_answers(
            &format!("orchestration.{place}"),
            permission_subject(&request.run_id, &request.id),
        );
    let unread = pending && state.approval_text_unread(&request.action);
    let title = if elided {
        format!("{} · {}", request.id, request.task_id)
    } else {
        title
    };
    let height = 56.0 + action.as_ref().map_or(0.0, Excerpt::height);
    let detail = if pending {
        request.reason.clone()
    } else {
        decided_line(request)
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(height - 16.0))
        .gap(2.0)
        .child(fixed_label_semibold(
            &fit_text(&title, FS_BODY, text_w, true),
            FS_BODY,
            fg_text(),
            20.0,
        ));
    if let Some(action) = &action {
        let rows = col()
            .size(Size::Fixed(text_w), Size::Fixed(action.height()))
            .gap(0.0)
            .children(action.elements(state, FS_SMALL, fg_text(), 0.0));
        text = text.child(rows);
    }
    text = text.child(fixed_label(
        &fit_text(&detail, FS_SMALL, text_w, false),
        FS_SMALL,
        muted(),
        18.0,
    ));
    let mut card = row()
        .key(format!("orchestration.permission.{}", request.id))
        .size(Size::Fixed(width), Size::Fixed(height))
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
            .child(allow_button(
                state,
                &format!("orchestration.permission.{}.allow", request.id),
                &allow,
                allow_w,
                !unread && armed,
                move |s: &mut State| s.orchestration_answer_permission(&id, true),
            ))
            .child(decision_button(
                state,
                &format!("orchestration.permission.{}.deny", request.id),
                &deny,
                false,
                deny_w,
                move |s: &mut State| s.orchestration_answer_permission(&deny_id, false),
            ));
    }
    (card, height)
}

/// Allow of a permission request: off while part of the action has not been on screen.
fn allow_button(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(
        ButtonSpec::new(key, label)
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Sm24)
            .width(width)
            .enabled(enabled),
    )
    .on_press(press)
    .build(state)
}

/// Most answered permission requests the page keeps in view.
const ANSWERS_SHOWN: usize = 8;

/// The newest answers, a time-out among them; the run lists requests in the order asked.
fn newest_answers(permissions: &[Permission]) -> Vec<&Permission> {
    let mut answered: Vec<&Permission> = permissions
        .iter()
        .filter(|request| request.status != PermissionStatus::Pending)
        .collect();
    answered.sort_by_key(|request| std::cmp::Reverse(request.decided_at));
    answered.truncate(ANSWERS_SHOWN);
    answered
}

/// What waits for a person in `run`, above everything else: permission requests first, then the
/// tasks to review. `None` when nothing does.
fn needs_you(state: &State, run: &Run, width: f32) -> Option<(El, f32)> {
    let requests: Vec<&Permission> = run
        .permissions
        .iter()
        .filter(|request| request.status == PermissionStatus::Pending)
        .collect();
    let reviews: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Review)
        .collect();
    let count = requests.len() + reviews.len();
    if count == 0 {
        return None;
    }
    let title = tr_args("surfaces.attention.needs_you", &[("n", Arg::Usize(count))]);
    let mut blocks = vec![section_title(&title, width)];
    let mut height = 26.0;
    for (place, request) in requests.into_iter().enumerate() {
        let (card, h) = permission_card(state, request, place, width);
        blocks.push(card);
        height += h + 8.0;
    }
    for task in reviews {
        blocks.push(review_card(state, &task.id, &gate_line(task), width));
        height += REVIEW_H + 8.0;
    }
    let block = col()
        .key("orchestration.needs_you")
        .role("group")
        .label(title)
        .access(AccessInfo::default().with_live(Live::Polite))
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(8.0)
        .children(blocks);
    Some((block, height))
}

/// The worker's and the reviewer's kind: a command of their own, which nothing screens, or a
/// provider turn behind Lumen's checks.
fn agent_kinds(state: &State, width: f32) -> (El, f32) {
    let command = tr("surfaces.kind.command");
    let provider = tr("surfaces.kind.provider");
    let mut blocks = vec![section_title(&tr("surfaces.kind.title"), width)];
    let mut height = 26.0;
    for (role, key, name) in [
        (
            OrchestrationRole::Worker,
            "orchestration.kind.worker.",
            tr("settings.orchestration_role_worker"),
        ),
        (
            OrchestrationRole::Reviewer,
            "orchestration.kind.reviewer.",
            tr("settings.orchestration_role_reviewer"),
        ),
    ] {
        let gated = state.orchestration_gated(role);
        let options = [
            (command.as_str(), "command", !gated, (role, false)),
            (provider.as_str(), "provider", gated, (role, true)),
        ];
        let label_w = 96.0_f32.min(width * 0.3);
        let group_w = (width - label_w - 8.0).max(60.0);
        let row_h = segment_group_height(&options, group_w, true).max(24.0);
        blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(row_h))
                .gap(8.0)
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(&name, FS_SMALL, label_w, false).to_owned(),
                        FS_SMALL,
                        fg_text(),
                    )
                    .size(Size::Fixed(label_w), Size::Fixed(18.0)),
                )
                .child(segment_group(
                    state,
                    &name,
                    &options,
                    group_w,
                    key,
                    true,
                    |s: &mut State, (role, gated)| s.orchestration_set_gated(role, gated),
                )),
        );
        height += row_h + 8.0;
    }
    for line in wrap_to_width(&tr("surfaces.kind.note"), FS_SMALL, width - 8.0, false) {
        blocks.push(fixed_label(&line, FS_SMALL, muted(), 18.0));
        height += 18.0 + 8.0;
    }
    let block = col()
        .key("orchestration.kinds")
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(8.0)
        .children(blocks);
    (block, height)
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
        let (kinds, kinds_h) = agent_kinds(state, width);
        let height = 200.0 + kinds_h;
        let body = col()
            .size(Size::Fixed(width), Size::Fixed(height))
            .child(body)
            .child(kinds);
        return (body, height);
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

    if let Some((block, h)) = needs_you(state, run, width) {
        blocks.push(block);
        total += h + 8.0;
    }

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

    // Gates still running their checks; the ones to review are at the top.
    let gates: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Verifying)
        .collect();
    if !gates.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.gates_waiting"), width));
        total += 26.0;
        for task in gates {
            blocks.push(gate_row(&gate_line(task), width));
            total += 28.0 + 4.0;
        }
    }

    // Answered worker permission requests, as history; waiting ones are at the top.
    let answered = newest_answers(&run.permissions);
    if !answered.is_empty() {
        total += 12.0;
        blocks.push(section_title(&tr("orchestration.permissions"), width));
        total += 26.0;
        for request in answered {
            let (card, h) = permission_card(state, request, 0, width);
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

    total += 12.0;
    let (kinds, kinds_h) = agent_kinds(state, width);
    blocks.push(kinds);
    total += kinds_h + 8.0;

    let body = col()
        .key("orchestration.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(8.0)
        .children(blocks);
    (body, total)
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_framework::{Env, Runtime};

    use super::*;
    use crate::view::view;

    fn answered(by: Option<Decider>, status: PermissionStatus, reason: &str) -> Permission {
        Permission {
            id: "p1".into(),
            run_id: "r".into(),
            task_id: "t".into(),
            action: "ls".into(),
            reason: String::new(),
            status,
            decided_by: by,
            decision_reason: reason.into(),
            created_at: 0,
            decided_at: Some(1),
        }
    }

    #[test]
    fn an_answer_nobody_gave_is_not_put_down_to_the_user() {
        let denied = PermissionStatus::Denied;
        let timed_out = decided_line(&answered(Some(Decider::Timeout), denied, "no answer"));
        assert_eq!(timed_out, tr("surfaces.orchestration.timed_out"));
        for by in [Some(Decider::Other), None] {
            let line = decided_line(&answered(by, denied, ""));
            assert_eq!(line, tr("surfaces.orchestration.denied"), "{by:?}");
        }
        let phone = decided_line(&answered(
            Some(Decider::User),
            PermissionStatus::Allowed,
            BY_PHONE,
        ));
        assert_eq!(phone, tr("surfaces.orchestration.allowed_phone"));
    }

    #[test]
    fn the_history_shows_the_newest_answers_not_the_first_eight() {
        let permissions: Vec<Permission> = (1..=10)
            .map(|n| {
                let mut request = answered(Some(Decider::User), PermissionStatus::Allowed, "");
                request.id = format!("p{n}");
                request.decided_at = Some(n);
                request
            })
            .collect();
        let shown: Vec<&str> = newest_answers(&permissions)
            .iter()
            .map(|request| request.id.as_str())
            .collect();
        assert_eq!(shown, ["p10", "p9", "p8", "p7", "p6", "p5", "p4", "p3"]);
    }

    #[test]
    fn what_waits_for_a_person_comes_before_the_task_graph() {
        let dir = TestDir::with_prefix("lumen-view-orchestration", "needs-you");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene("orchestration"));
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, (1568.0, 1005.0), Env::default());
        runtime.frame(0.0);
        let drawn = runtime.tree_text();
        let at = |needle: &str| {
            drawn
                .find(needle)
                .unwrap_or_else(|| panic!("missing {needle}: {drawn}"))
        };
        let needs = at("key=orchestration.needs_you ");
        assert!(needs < at("key=orchestration.permission.p1.allow "));
        assert!(at("key=orchestration.permission.p1.allow ") < at(&tr("orchestration.task_graph")));
    }

    #[test]
    fn the_agent_kind_control_turns_checks_on_and_off() {
        let dir = TestDir::with_prefix("lumen-view-orchestration", "kind");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(!state.orchestration_gated(OrchestrationRole::Worker));
        state.orchestration_set_gated(OrchestrationRole::Worker, true);
        assert!(state.orchestration_gated(OrchestrationRole::Worker));
        assert!(!state.orchestration_gated(OrchestrationRole::Reviewer));
        state.orchestration_set_gated(OrchestrationRole::Worker, false);
        assert!(!state.orchestration_gated(OrchestrationRole::Worker));
    }
}
