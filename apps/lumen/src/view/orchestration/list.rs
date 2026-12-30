//! The tasks of a run: what waits for a person first, then the rest in groups.

use super::body::Stack;
use super::cards::{spec_card, task_card};
use super::gates::{REVIEW_H, gate_line, review_card};
use super::permission::permission_card;
use super::results::{budget_card, conflict_card, group_title, held_card, result_card};
use super::rows::task_row;
use super::section_title;
use crate::state::i18n::format_datetime;
use crate::state::{
    OrchestrationPermission as Permission, OrchestrationPermissionStatus as PermissionStatus,
    OrchestrationRun as Run, OrchestrationTask as Task, OrchestrationTaskState as TaskState,
    orchestration_conflicted, orchestration_holds, orchestration_out_of_budget,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::theme::SPACE_MD;
use lumen_i18n::{Arg, current};

/// Where a task stands in the list. Order inside a group is the graph's.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    NeedsYou,
    Problem,
    Working,
    Waiting,
    Done,
}

fn group_of(run: &Run, task: &Task) -> Group {
    match task.state {
        TaskState::Review => Group::NeedsYou,
        TaskState::Passed if orchestration_holds(run, task) => Group::NeedsYou,
        TaskState::Passed => Group::Done,
        TaskState::Failed | TaskState::Cancelled => Group::Problem,
        TaskState::Running | TaskState::Verifying => Group::Working,
        TaskState::Pending | TaskState::Ready
            if orchestration_conflicted(task) || orchestration_out_of_budget(task) =>
        {
            Group::NeedsYou
        }
        TaskState::Pending | TaskState::Ready if task.blocked.is_some() => Group::Problem,
        TaskState::Pending | TaskState::Ready => Group::Waiting,
    }
}

/// Why a task that has not started waits, when the run can say.
fn reason(run: &Run, task: &Task) -> Option<String> {
    if !matches!(task.state, TaskState::Pending | TaskState::Ready) {
        return None;
    }
    if orchestration_out_of_budget(task) {
        return Some(tr("orchestration.reason.budget"));
    }
    if orchestration_conflicted(task) {
        return Some(tr("orchestration.reason.conflict"));
    }
    if let Some(blocked) = &task.blocked {
        return Some(blocked.reason.clone());
    }
    let with = |key: &str, ids: &[&str]| tr_args(key, &[("tasks", Arg::Str(&ids.join(", ")))]);
    let held: Vec<&str> = run
        .tasks
        .iter()
        .filter(|dep| task.deps.contains(&dep.id) && orchestration_holds(run, dep))
        .map(|dep| dep.id.as_str())
        .collect();
    if !held.is_empty() {
        return Some(with("orchestration.reason.held", &held));
    }
    let open: Vec<&str> = run
        .tasks
        .iter()
        .filter(|dep| task.deps.contains(&dep.id) && dep.state != TaskState::Passed)
        .map(|dep| dep.id.as_str())
        .collect();
    if !open.is_empty() {
        return Some(with("orchestration.reason.waits", &open));
    }
    if let Some(at) = task.not_before {
        let at = format_datetime(current(), i64::try_from(at).unwrap_or(i64::MAX));
        return Some(tr_args(
            "orchestration.reason.retry_at",
            &[("time", Arg::Str(&at))],
        ));
    }
    let active = run
        .tasks
        .iter()
        .filter(|other| other.state.is_active())
        .count();
    let slots = run.meta.config.max_concurrent as usize;
    (active >= slots).then(|| {
        tr_args(
            "orchestration.reason.no_slot",
            &[("n", Arg::Usize(active)), ("max", Arg::Usize(slots))],
        )
    })
}

/// What waits for a person in `run`, above everything else: permission requests first, then the
/// tasks to review. `None` when nothing does.
pub(super) fn needs_you(state: &State, run: &Run, width: f32) -> Option<(El, f32)> {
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
    let held: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| orchestration_holds(run, task))
        .collect();
    let conflicted: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| orchestration_conflicted(task))
        .collect();
    let budget = budget_card(state, run, width);
    let count = requests.len()
        + reviews.len()
        + held.len()
        + conflicted.len()
        + usize::from(budget.is_some());
    if count == 0 {
        return None;
    }
    let title = tr_args("surfaces.attention.needs_you", &[("n", Arg::Usize(count))]);
    let mut blocks = vec![section_title(&title, width)];
    let mut height = 26.0;
    if let Some((card, h)) = budget {
        blocks.push(card);
        height += h + 8.0;
    }
    for (place, request) in requests.into_iter().enumerate() {
        let (card, h) = permission_card(state, request, place, width);
        blocks.push(card);
        height += h + 8.0;
    }
    for task in reviews {
        blocks.push(review_card(state, &task.id, &gate_line(task), width));
        height += REVIEW_H + 8.0;
    }
    for task in held {
        let (card, h) = held_card(state, run, task, width);
        blocks.push(card);
        height += h + 8.0;
    }
    for task in conflicted {
        let (card, h) = conflict_card(state, task, width);
        blocks.push(card);
        height += h + 8.0;
    }
    let block = col()
        .key("orchestration.needs_you")
        .role("group")
        .label(title)
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_MD)
        .children(blocks);
    Some((block, height))
}

/// Each group with its title and the cards of its tasks. Tasks that wait for a person follow
/// the block above without a title of their own.
pub(super) fn task_groups(state: &State, run: &Run, width: f32, stack: &mut Stack) {
    for (group, key) in [
        (Group::NeedsYou, None),
        (Group::Problem, Some("orchestration.group.problem")),
        (Group::Working, Some("orchestration.group.working")),
        (Group::Waiting, Some("orchestration.group.waiting")),
        (Group::Done, Some("orchestration.group.done")),
    ] {
        let mut tasks: Vec<&Task> = run
            .tasks
            .iter()
            .filter(|task| group_of(run, task) == group)
            .collect();
        // A silent agent sorts to the top of its group; nothing else moves a row.
        tasks.sort_by_key(|task| state.orchestration_silent_minutes(task).is_none());
        if tasks.is_empty() {
            continue;
        }
        if let Some(key) = key {
            stack
                .blocks
                .push(section_title(&group_title(key, tasks.len()), width));
            stack.total += 26.0;
        }
        for task in tasks {
            let ended =
                |state: TaskState| matches!(state, TaskState::Failed | TaskState::Cancelled);
            // Offered where the engine will take it: nothing it waits for has ended without
            // passing.
            let retry = ended(task.state)
                && !run
                    .tasks
                    .iter()
                    .any(|dep| task.deps.contains(&dep.id) && ended(dep.state));
            let (row, h) = task_row(state, task, reason(run, task), retry, width);
            stack.blocks.push(row);
            stack.total += h + 8.0;
            // A task to review opens by itself: its criteria are what is judged.
            if state.orchestration_task_open(&task.id) || task.state == TaskState::Review {
                let card = task_card(task, reason(run, task), width);
                for (card, h) in [
                    Some(card),
                    spec_card(task, width),
                    result_card(state, run, task, width),
                ]
                .into_iter()
                .flatten()
                {
                    stack.blocks.push(card);
                    stack.total += h + 8.0;
                }
            }
        }
    }
}
