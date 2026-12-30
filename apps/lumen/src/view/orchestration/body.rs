//! The page body: run summary and controls, what needs a person, the task graph and the mailbox.

use super::gates::{gate_line, gate_row};
use super::list::{needs_you, task_groups};
use super::permission::{newest_answers, permission_card};
use super::results::{apply_card, cost_text, interrupted_card};
use super::start::start_card;
use super::{button_width, decision_button, section_title};
use crate::icons::AppIcon;
use crate::state::i18n::format_datetime;
use crate::state::{
    OrchestrationRole, OrchestrationRun as Run, OrchestrationRunState as RunState,
    OrchestrationTask as Task, OrchestrationTaskState as TaskState,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::ICON_SM;
use crate::view::theme::{FS_BODY, FS_SMALL, FS_TINY, SPACE_MD, fg_text, muted, yellow};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    fixed_label, fixed_label_semibold, icon_button, segment_group, segment_group_height, spacer,
};
use lumen_i18n::Arg;
use lumen_i18n::current;

fn run_state_label(state: RunState) -> String {
    match state {
        RunState::Running => tr("orchestration.run.running"),
        RunState::Completed => tr("orchestration.run.completed"),
        RunState::Failed => tr("orchestration.run.failed"),
        RunState::Cancelled => tr("orchestration.run.cancelled"),
    }
}

/// The run picker (newest first) and Cancel for a run that is still going.
fn run_controls(state: &State, width: f32, runs: usize, running: bool) -> El {
    let at = state.orchestration_run_position();
    let mut controls = row()
        .key("orchestration.controls")
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .gap(SPACE_MD)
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
                    ICON_SM,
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
                    ICON_SM,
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
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(&name, FS_SMALL, label_w, false),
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
        .gap(SPACE_MD)
        .children(blocks);
    (block, height)
}

/// The blocks of the page from the top, and their height.
#[derive(Default)]
pub(super) struct Stack {
    pub(super) blocks: Vec<El>,
    pub(super) total: f32,
}

/// No run yet: how to start one.
fn empty_page(state: &State, width: f32) -> (El, f32) {
    if state.orchestration_start_form().is_some() {
        let mut stack = Stack::default();
        start_blocks(state, width, &mut stack);
        let body = col()
            .key("orchestration.body")
            .size(Size::Fixed(width), Size::Fixed(stack.total))
            .gap(SPACE_MD)
            .children(stack.blocks);
        return (body, stack.total);
    }
    let mut start = Stack::default();
    start_blocks(state, width, &mut start);
    let mut actions = row()
        .size(Size::Fixed(width.min(360.0)), Size::Fixed(24.0))
        .gap(SPACE_MD)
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
        .gap(SPACE_MD)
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
    (body, height)
}

/// The start form, or the button that opens it.
fn start_blocks(state: &State, width: f32, stack: &mut Stack) {
    if let Some((card, h)) = start_card(state, width) {
        stack.blocks.push(card);
        stack.total += h + 8.0;
        return;
    }
    let label = tr("orchestration.start.open");
    let button_w = button_width(&label, 96.0, width / 2.0);
    stack.blocks.push(
        row()
            .size(Size::Fixed(width), Size::Fixed(28.0))
            .align(Align::Center)
            .child(decision_button(
                state,
                "orchestration.start.open",
                &label,
                true,
                button_w,
                State::orchestration_open_start,
            )),
    );
    stack.total += 28.0 + 8.0;
}

/// Run totals, cost, goal, the run picker and what the last recovery requeued.
fn header(state: &State, run: &Run, width: f32, stack: &mut Stack) {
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
    stack.blocks.push(
        row()
            .key("orchestration.summary")
            .size(Size::Fixed(width), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(fixed_label(&summary, FS_SMALL, muted(), 17.0)),
    );
    stack.total += 28.0;
    if let Some(line) = cost_text(run.spend()) {
        stack
            .blocks
            .push(fixed_label(&line, FS_SMALL, muted(), 18.0));
        stack.total += 18.0 + 8.0;
    }
    let goal = fit_text(&run.meta.goal, FS_BODY, width - 8.0, false);
    stack.blocks.push(
        row()
            .size(Size::Fixed(width), Size::Fixed(26.0))
            .align(Align::Center)
            .child(fixed_label_semibold(&goal, FS_BODY, fg_text(), 20.0)),
    );
    stack.total += 26.0 + 8.0;

    if runs > 1 || running {
        stack.blocks.push(run_controls(state, width, runs, running));
        stack.total += 28.0 + 8.0;
    }
    let recovered = state.orchestration_recovered();
    if !recovered.is_empty() {
        let line = tr_args(
            "orchestration.recovered",
            &[("tasks", Arg::Str(&recovered.join(", ")))],
        );
        stack.blocks.push(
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
        stack.total += 24.0;
    }
    stack.total += 6.0;
}

/// The ledger button and the tasks in their groups.
fn task_graph(state: &State, run: &Run, width: f32, stack: &mut Stack) {
    let judged = run.tasks.iter().any(|task| !task.criteria.is_empty());
    if judged {
        let label = tr("chat_agents.spec.ledger");
        let button_w = button_width(&label, 96.0, width / 2.0);
        stack.blocks.push(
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
        stack.total += 28.0 + 8.0;
    }

    stack
        .blocks
        .push(section_title(&tr("orchestration.task_graph"), width));
    stack.total += 26.0;
    if run.tasks.is_empty() {
        stack.blocks.push(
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
        stack.total += 32.0;
    }
    task_groups(state, run, width, stack);
}

/// Gates still running, answered permission requests and the mailbox.
fn history(state: &State, run: &Run, width: f32, stack: &mut Stack) {
    // Gates still running their checks; the ones to review are at the top.
    let gates: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Verifying)
        .collect();
    if !gates.is_empty() {
        stack.total += 12.0;
        stack
            .blocks
            .push(section_title(&tr("orchestration.gates_waiting"), width));
        stack.total += 26.0;
        for task in gates {
            stack.blocks.push(gate_row(&gate_line(task), width));
            stack.total += 28.0 + 4.0;
        }
    }

    // Answered worker permission requests, as history; waiting ones are at the top.
    let answered = newest_answers(&run.permissions);
    if !answered.is_empty() {
        stack.total += 12.0;
        stack
            .blocks
            .push(section_title(&tr("orchestration.permissions"), width));
        stack.total += 26.0;
        for request in answered {
            let (card, h) = permission_card(state, request, 0, width);
            stack.blocks.push(card);
            stack.total += h + 8.0;
        }
    }

    // Mailbox.
    if !run.messages.is_empty() {
        stack.total += 12.0;
        stack
            .blocks
            .push(section_title(&tr("orchestration.messages"), width));
        stack.total += 26.0;
        for message in run.messages.iter().rev().take(8) {
            let line = format!("{} → {}: {}", message.from, message.to, message.subject);
            let text = fit_text(&line, FS_SMALL, width - 170.0, false);
            stack.blocks.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(24.0))
                    .gap(SPACE_MD)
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
            stack.total += 24.0 + 2.0;
        }
    }
}

pub(in crate::view) fn orchestration_body(state: &State, width: f32) -> (El, f32) {
    let Some(run) = state.orchestration_view_run() else {
        return empty_page(state, width);
    };
    let mut stack = Stack::default();
    header(state, run, width, &mut stack);
    start_blocks(state, width, &mut stack);
    if let Some((block, h)) = needs_you(state, run, width) {
        stack.blocks.push(block);
        stack.total += h + 8.0;
    }
    for (card, h) in [interrupted_card(state, width), apply_card(state, width)]
        .into_iter()
        .flatten()
    {
        stack.blocks.push(card);
        stack.total += h + 8.0;
    }
    task_graph(state, run, width, &mut stack);
    history(state, run, width, &mut stack);
    stack.total += 12.0;
    let (kinds, kinds_h) = agent_kinds(state, width);
    stack.blocks.push(kinds);
    stack.total += kinds_h + 8.0;
    let body = col()
        .key("orchestration.body")
        .size(Size::Fixed(width), Size::Fixed(stack.total))
        .gap(SPACE_MD)
        .children(stack.blocks);
    (body, stack.total)
}
