//! The page body: run summary and controls, what needs a person, the task graph and the mailbox.

use super::gates::{gate_line, gate_row};
use super::list::{needs_you, task_groups, waiting_rows};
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
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_EMPHASIS, FS_SMALL, ICON_SM,
    LINE_H_BODY, LINE_H_SMALL, SPACE_MD, fg_text, muted, yellow,
};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    fixed_label, fixed_label_semibold, icon_button, paragraph, segment_group, segment_group_height,
    spacer,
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

/// Which stored run is shown, when there is more than one.
fn run_picker(state: &State, runs: usize) -> Vec<El> {
    let at = state.orchestration_run_position();
    let label = tr_args(
        "fixup.orchestration.run_of",
        &[("n", Arg::Usize(at + 1)), ("total", Arg::Usize(runs))],
    );
    let step = |icon, key: &str, name: &str, delta: i32| {
        icon_button(state, icon, key, &tr(name), ICON_SM, muted())
            .on_press(move |s: &mut State| s.orchestration_show_run(delta))
    };
    vec![
        step(
            AppIcon::ChevronLeft,
            "orchestration.run.newer",
            "fixup.orchestration.newer",
            -1,
        ),
        fixed_label(&label, FS_SMALL, muted(), LINE_H_SMALL),
        step(
            AppIcon::ChevronRight,
            "orchestration.run.older",
            "fixup.orchestration.older",
            1,
        ),
    ]
}

/// "New run" and, for a run still going, "Cancel run": both quiet.
fn run_actions(state: &State, running: bool, width: f32) -> Vec<(El, f32)> {
    let mut actions = Vec::new();
    if state.orchestration_start_form().is_none() {
        let label = tr("orchestration.start.open");
        let w = button_width(&label, 96.0, width / 2.0);
        let button = decision_button(
            state,
            "orchestration.start.open",
            &label,
            false,
            w,
            State::orchestration_open_start,
        );
        actions.push((button, w));
    }
    if running {
        let label = tr(if state.orchestration_cancel_armed() {
            "fixup.orchestration.cancel_confirm"
        } else {
            "fixup.orchestration.cancel_run"
        });
        let w = button_width(&label, 96.0, width / 2.0);
        let button = Button::new(
            ButtonSpec::new("orchestration.cancel", &label)
                .variant(ButtonVariant::DangerOutline)
                .size(ButtonSize::Sm24)
                .width(w),
        )
        .on_press(|s: &mut State| s.orchestration_cancel_run())
        .build(state);
        actions.push((button, w));
    }
    actions
}

/// The worker's and the reviewer's kind: a command of their own, which nothing screens, or a
/// provider turn behind Lumen's checks.
fn agent_kinds(state: &State, width: f32) -> (El, f32) {
    let command = tr("surfaces.kind.command");
    let provider = tr("surfaces.kind.provider");
    let mut blocks = vec![section_title(&tr("surfaces.kind.title"), width)];
    let mut height = CONTROL_COMPACT;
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
                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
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
        blocks.push(fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL));
        height += LINE_H_SMALL + SPACE_MD;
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
    let open = tr("orchestration.start.open");
    let open_w = button_width(&open, 96.0, width / 2.0);
    let mut actions = row()
        .size(Size::Fixed(width.min(480.0)), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD)
        .justify(Justify::Center)
        .child(decision_button(
            state,
            "orchestration.start.open",
            &open,
            true,
            open_w,
            State::orchestration_open_start,
        ))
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

/// The start form, while it is open.
fn start_blocks(state: &State, width: f32, stack: &mut Stack) {
    if let Some((card, h)) = start_card(state, width) {
        stack.blocks.push(card);
        stack.total += h + 8.0;
    }
}

/// The goal as the page's heading with the run's actions, then one quiet line about the run
/// and what the last recovery requeued.
fn header(state: &State, run: &Run, width: f32, stack: &mut Stack) {
    let running = run.state == RunState::Running;
    let actions = run_actions(state, running, width);
    let actions_w: f32 = actions.iter().map(|(_, w)| w + SPACE_MD).sum();
    let beside = width - actions_w;
    let below = beside < width * 0.55;
    let heading_w = if below { width } else { beside - SPACE_MD };
    let goal = fit_text(&run.meta.goal, FS_EMPHASIS, heading_w, true);
    let mut heading = row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_semibold(
            &goal,
            FS_EMPHASIS,
            fg_text(),
            LINE_H_BODY,
        ))
        .child(spacer());
    let buttons: Vec<El> = actions.into_iter().map(|(button, _)| button).collect();
    if below {
        stack.blocks.push(heading);
        stack.blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
                .gap(SPACE_MD)
                .children(buttons),
        );
        stack.total += 2.0 * (28.0 + 8.0);
    } else {
        heading = heading.children(buttons);
        stack.blocks.push(heading);
        stack.total += 28.0 + 8.0;
    }
    let passed = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Passed)
        .count();
    let mut about = tr_args(
        "orchestration.summary.line",
        &[
            ("run", Arg::Str(&run.meta.id)),
            (
                "state",
                Arg::Str(&if state.orchestration_interrupted() {
                    tr("orchestration.run.stopped")
                } else {
                    run_state_label(run.state)
                }),
            ),
            ("passed", Arg::Usize(passed)),
            ("total", Arg::Usize(run.tasks.len())),
        ],
    );
    if let Some(cost) = cost_text(run.spend()) {
        about = format!("{about} \u{b7} {cost}");
    }
    let runs = state.orchestration_runs().len();
    let picker = if runs > 1 {
        run_picker(state, runs)
    } else {
        Vec::new()
    };
    let (text, text_h) = paragraph(&about, FS_SMALL, muted(), width, LINE_H_SMALL);
    stack.blocks.push(
        row()
            .key("orchestration.summary")
            .size(Size::Fixed(width), Size::Fixed(text_h))
            .child(text),
    );
    stack.total += text_h + 8.0;
    if !picker.is_empty() {
        stack.blocks.push(
            row()
                .key("orchestration.controls")
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
                .gap(SPACE_MD)
                .align(Align::Center)
                .children(picker),
        );
        stack.total += 28.0 + 8.0;
    }
    let recovered = state.orchestration_recovered();
    if !recovered.is_empty() {
        let line = tr_args(
            "orchestration.recovered",
            &[("tasks", Arg::Str(&recovered.join(", ")))],
        );
        stack.blocks.push(fixed_label(
            &fit_text(&line, FS_SMALL, width - 8.0, false),
            FS_SMALL,
            yellow(),
            LINE_H_SMALL,
        ));
        stack.total += LINE_H_SMALL + SPACE_MD;
    }
}

/// The ledger button and the tasks in their groups.
fn task_graph(state: &State, run: &Run, width: f32, stack: &mut Stack) {
    let judged = run.tasks.iter().any(|task| !task.criteria.is_empty());
    if judged {
        let label = tr("chat_agents.spec.ledger");
        let button_w = button_width(&label, 96.0, width / 2.0);
        stack.blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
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
    if run.tasks.is_empty() {
        stack.blocks.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                .align(Align::Center)
                .child(fixed_label(
                    &tr("orchestration.no_tasks"),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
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
        stack.total += CONTROL_COMPACT;
        for task in gates {
            stack.blocks.push(gate_row(&gate_line(task), width));
            stack.total += CONTROL + SPACE_MD;
        }
    }

    // Answered worker permission requests, as history; waiting ones are at the top.
    let answered = newest_answers(&run.permissions);
    if !answered.is_empty() {
        stack.total += 12.0;
        stack
            .blocks
            .push(section_title(&tr("orchestration.permissions"), width));
        stack.total += CONTROL_COMPACT;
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
        stack.total += CONTROL_COMPACT;
        for message in run.messages.iter().rev().take(8) {
            let line = format!("{} → {}: {}", message.from, message.to, message.subject);
            let text = fit_text(&line, FS_SMALL, width - 170.0, false);
            stack.blocks.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(fixed_label(
                        &if message.read {
                            format_datetime(current(), message.created_at as i64)
                        } else {
                            tr("orchestration.unread")
                        },
                        FS_CAPTION,
                        if message.read { muted() } else { yellow() },
                        LINE_H_SMALL,
                    ))
                    .child(fixed_label(&text, FS_SMALL, muted(), LINE_H_SMALL)),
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
    for (card, h) in [interrupted_card(state, width), apply_card(state, width)]
        .into_iter()
        .flatten()
    {
        stack.blocks.push(card);
        stack.total += h + 8.0;
    }
    if let Some((block, h)) = needs_you(state, run, width) {
        stack.blocks.push(block);
        stack.total += h + 8.0;
    }
    waiting_rows(state, run, width, &mut stack);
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
