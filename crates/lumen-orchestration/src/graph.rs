//! Pure task-graph rules: validation, ready selection, retries, gates and restart recovery.
//!
//! Every function takes a [`Run`] and mutates only memory; the caller persists the touched tasks
//! to the JSONL store. Scheduling order is insertion order, so golden tests are deterministic.

use std::collections::{HashMap, HashSet};

use crate::model::{
    Criterion, Dispatch, DispatchKind, DispatchStatus, GateSpec, Run, RunState, Task, TaskResult,
    TaskSpec, TaskState, clip,
};

mod marks;
mod owed;
pub(crate) use self::marks::{set_in_process, set_reserved};
pub use self::owed::{
    FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS, MAX_DELAY_SECS, MAX_INFRA_FAILURES,
    MAX_INTERRUPTIONS, WAITING_FOR_ANSWER, fail_task, hold_task, interrupt_task, may_start,
    retry_delay_secs, waits,
};
pub(crate) use self::owed::{clear_holds, park_task};

/// Why an attempt ended and what should happen next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The task passed (or failed terminally).
    Passed,
    Failed,
    /// The task went back to Ready for another attempt.
    Retry,
    /// A gate must run; the driver executes it and reports the result.
    Gate {
        index: usize,
        gate: GateSpec,
    },
    /// Nothing changed.
    Idle,
}

/// Validate task specs before they enter a run: non-empty unique ids, known deps, no cycles.
pub fn validate_specs(specs: &[TaskSpec]) -> Result<(), String> {
    if specs.is_empty() {
        return Err("plan has no tasks".to_owned());
    }
    if specs.len() > crate::model::MAX_TASKS {
        return Err(format!(
            "plan has {} tasks; the limit is {}",
            specs.len(),
            crate::model::MAX_TASKS
        ));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for spec in specs {
        let id = spec.id.trim();
        if id.is_empty() || id.len() > 64 {
            return Err("task id must be 1..=64 characters".to_owned());
        }
        if !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            return Err(format!(
                "task id '{id}' may only contain letters, digits, '-', '_' and '.'"
            ));
        }
        if !seen.insert(id) {
            return Err(format!("duplicate task id '{id}'"));
        }
    }
    let ids: HashSet<&str> = specs.iter().map(|spec| spec.id.trim()).collect();
    for spec in specs {
        for dep in &spec.deps {
            let dep = dep.trim();
            if dep == spec.id.trim() {
                return Err(format!("task '{}' depends on itself", spec.id));
            }
            if !ids.contains(dep) {
                return Err(format!(
                    "task '{}' depends on unknown task '{dep}'",
                    spec.id
                ));
            }
        }
    }
    for spec in specs {
        for gate in &spec.gates {
            if let GateSpec::Spec(acceptance) = gate {
                validate_criteria(spec.id.trim(), &acceptance.criteria)?;
            }
        }
    }
    detect_cycle(specs)
}

fn validate_criteria(task: &str, criteria: &[Criterion]) -> Result<(), String> {
    if criteria.is_empty() || criteria.len() > crate::model::MAX_CRITERIA {
        return Err(format!(
            "task '{task}': a spec gate needs 1 to {} acceptance criteria",
            crate::model::MAX_CRITERIA
        ));
    }
    for (number, criterion) in (1..).zip(criteria) {
        let number: u32 = number;
        if criterion.text.trim().is_empty() {
            return Err(format!("task '{task}': criterion {number} has no text"));
        }
        if criterion
            .check
            .first()
            .is_some_and(|program| program.trim().is_empty())
        {
            return Err(format!(
                "task '{task}': criterion {number} has an empty check command"
            ));
        }
    }
    Ok(())
}

/// Kahn's algorithm over the specs; also used to prove the graph is acyclic.
fn detect_cycle(specs: &[TaskSpec]) -> Result<(), String> {
    let index: HashMap<&str, usize> = specs
        .iter()
        .enumerate()
        .map(|(i, spec)| (spec.id.trim(), i))
        .collect();
    let mut indegree = vec![0_usize; specs.len()];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); specs.len()];
    for (i, spec) in specs.iter().enumerate() {
        for dep in &spec.deps {
            if let Some(&from) = index.get(dep.trim()) {
                children[from].push(i);
                indegree[i] += 1;
            }
        }
    }
    let mut queue: Vec<usize> = (0..specs.len()).filter(|i| indegree[*i] == 0).collect();
    let mut visited = 0_usize;
    while let Some(node) = queue.pop() {
        visited += 1;
        for &next in &children[node] {
            indegree[next] -= 1;
            if indegree[next] == 0 {
                queue.push(next);
            }
        }
    }
    if visited == specs.len() {
        Ok(())
    } else {
        Err("task dependencies contain a cycle".to_owned())
    }
}

/// Turn a spec into a Pending task with the run's default retry and timeout bounds.
pub fn task_from_spec(
    spec: &TaskSpec,
    order: u64,
    run_default_retries: u32,
    run_timeout: u64,
) -> Task {
    let id = spec.id.trim().to_owned();
    let title = if spec.title.trim().is_empty() {
        id.clone()
    } else {
        crate::model::truncate(spec.title.trim(), 200)
    };
    let prompt = if spec.prompt.trim().is_empty() {
        title.clone()
    } else {
        crate::model::truncate(spec.prompt.trim(), crate::model::MAX_TEXT_CHARS)
    };
    Task {
        id,
        title,
        prompt,
        deps: spec.deps.iter().map(|dep| dep.trim().to_owned()).collect(),
        agent: spec.agent.trim().to_owned(),
        gates: spec.gates.clone(),
        command_origin: crate::model::CommandOrigin::default(),
        gate_index: 0,
        max_retries: spec
            .max_retries
            .unwrap_or(run_default_retries)
            .min(crate::model::MAX_RETRIES),
        timeout_secs: spec.timeout_secs.unwrap_or(run_timeout),
        state: TaskState::Pending,
        attempts: 0,
        worktree: String::new(),
        branch: String::new(),
        summary: None,
        error: None,
        gate_output: None,
        criteria: Vec::new(),
        dispatches: Vec::new(),
        order,
        retried: false,
        gate_run: None,
        blocked: None,
        flaky: false,
        start_commit: None,
        result: None,
        conflicts: Vec::new(),
        resolve_conflicts: false,
        mail_relaunches: 0,
        cap_stops: 0,
        feedback: None,
        not_before: None,
        infra_failures: 0,
        interruptions: 0,
    }
}

/// Why a task that never ran was cancelled.
const DEPENDENCY_FAILED: &str = "dependency failed";

/// Move Pending tasks whose dependencies are all Passed to Ready; cancel tasks with a failed or
/// cancelled dependency. Returns the ids that changed.
pub fn refresh_ready(run: &mut Run) -> Vec<String> {
    let mut states: HashMap<String, (TaskState, Option<String>)> = HashMap::new();
    for task in &run.tasks {
        let held = task.result.as_ref().and_then(TaskResult::holds);
        states.insert(task.id.clone(), (task.state, held));
    }
    let mut changed = Vec::new();
    for task in &mut run.tasks {
        if task.state != TaskState::Pending {
            continue;
        }
        let mut blocked = false;
        let mut waiting = false;
        let mut held = None;
        for dep in &task.deps {
            match states.get(dep) {
                Some((TaskState::Passed, None)) => {}
                Some((TaskState::Passed, Some(why))) => {
                    waiting = true;
                    held = Some(format!(
                        "waits for you to accept the result of {dep} ({why}): \
                         gate --task {dep} --approve"
                    ));
                }
                None | Some((TaskState::Failed | TaskState::Cancelled, _)) => blocked = true,
                Some(_) => waiting = true,
            }
        }
        if blocked {
            task.state = TaskState::Cancelled;
            task.error = Some(DEPENDENCY_FAILED.to_owned());
            changed.push(task.id.clone());
        } else if !waiting {
            task.state = TaskState::Ready;
            task.error = None;
            changed.push(task.id.clone());
        } else if held.is_some() && task.error != held {
            task.error = held;
            changed.push(task.id.clone());
        }
    }
    changed
}

/// Ready task ids in insertion order, at most `free_slots`.
pub fn next_ready(run: &Run, free_slots: usize) -> Vec<String> {
    if free_slots == 0 {
        return Vec::new();
    }
    let now = crate::store::now_secs();
    let mut ready: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Ready && may_start(run, task, now))
        .collect();
    ready.sort_by_key(|task| (task.order, task.id.as_str()));
    ready
        .into_iter()
        .take(free_slots)
        .map(|task| task.id.clone())
        .collect()
}

/// Free concurrency slots: `max_concurrent` minus the tasks that are at work.
pub fn free_slots(run: &Run, max_concurrent: u32) -> usize {
    let now = crate::store::now_secs();
    let active = run
        .tasks
        .iter()
        .filter(|task| task.state.is_active() && !task.waits_for_person() && !waits(task, now))
        .count();
    usize::try_from(max_concurrent)
        .unwrap_or(usize::MAX)
        .saturating_sub(active)
}

/// Start a task attempt: mark it Running, increment attempts and push a dispatch record.
#[allow(
    clippy::too_many_arguments,
    reason = "one call carries the dispatch facts"
)]
pub fn start_dispatch(
    run: &mut Run,
    task_id: &str,
    kind: DispatchKind,
    worktree: &str,
    branch: &str,
    agent: &str,
    dispatch_id: &str,
    now: u64,
) -> Option<Dispatch> {
    let task = run.task_mut(task_id)?;
    task.blocked = None;
    task.not_before = None;
    if kind == DispatchKind::Worker {
        task.state = TaskState::Running;
        task.attempts = task.attempts.saturating_add(1);
        task.error = None;
        if !worktree.is_empty() {
            task.worktree = worktree.to_owned();
        }
        if !branch.is_empty() {
            task.branch = branch.to_owned();
        }
    } else {
        task.state = TaskState::Review;
    }
    let dispatch = Dispatch {
        id: dispatch_id.to_owned(),
        task_id: task_id.to_owned(),
        kind,
        agent: agent.to_owned(),
        worktree: task.worktree.clone(),
        attempt: task.attempts,
        status: DispatchStatus::Running,
        started_at: now,
        finished_at: None,
        exit_code: None,
        pid: None,
        pid_started: None,
        key_hash: None,
        in_process: false,
        asked: None,
        quit: false,
        usage: None,
        reserved_microusd: 0,
        mail: Vec::new(),
        session: None,
        uncapped: false,
        heard_at: None,
        driver: None,
        host: lumen_common::proc::machine_id().to_owned(),
        result: None,
    };
    task.dispatches.push(dispatch.clone());
    Some(dispatch)
}

/// Start another process for the attempt of `dispatch_id`, which ends as exited: every process
/// is its own dispatch.
pub(crate) fn relaunch_dispatch(run: &mut Run, task_id: &str, next_id: &str, now: u64) -> bool {
    let Some(task) = run.task_mut(task_id) else {
        return false;
    };
    let Some(dispatch) = task.active_dispatch_mut() else {
        return false;
    };
    let mut next = dispatch.clone();
    dispatch.status = DispatchStatus::Exited;
    dispatch.finished_at = Some(now);
    next_id.clone_into(&mut next.id);
    next.started_at = now;
    next.pid = None;
    next.pid_started = None;
    next.key_hash = None;
    next.in_process = false;
    next.asked = None;
    next.driver = None;
    next.quit = false;
    lumen_common::proc::machine_id().clone_into(&mut next.host);
    task.dispatches.push(next);
    true
}

/// Record that a dispatch finished with an exit outcome (called by the driver before the task
/// result is applied, or by a timeout check).
pub(crate) fn finish_dispatch(
    run: &mut Run,
    dispatch_id: &str,
    status: DispatchStatus,
    exit_code: Option<i32>,
    result: Option<String>,
    now: u64,
) -> Option<String> {
    for task in &mut run.tasks {
        if let Some(dispatch) = task
            .dispatches
            .iter_mut()
            .find(|dispatch| dispatch.id == dispatch_id)
        {
            dispatch.status = status;
            dispatch.exit_code = exit_code;
            dispatch.result = result;
            if dispatch.finished_at.is_none() {
                dispatch.finished_at = Some(now);
            }
            return Some(task.id.clone());
        }
    }
    None
}

/// Mark the task's active dispatch with `status` (timeout, interrupted, cancelled).
pub(crate) fn close_active_dispatch(
    run: &mut Run,
    task_id: &str,
    status: DispatchStatus,
    now: u64,
) {
    if let Some(task) = run.task_mut(task_id)
        && let Some(dispatch) = task.active_dispatch_mut()
    {
        dispatch.status = status;
        dispatch.finished_at = Some(now);
    }
}

/// Apply the worker's result. On failure this retries or fails the task; on success it starts the
/// gate chain (or passes the task).
pub fn complete_worker(
    run: &mut Run,
    task_id: &str,
    ok: bool,
    summary: Option<String>,
    now: u64,
) -> Outcome {
    let Some(task) = run.task_mut(task_id) else {
        return Outcome::Idle;
    };
    if task.state == TaskState::Ready {
        // An external agent (or the loopback API) may complete a ready task without a driver
        // dispatch; count the attempt so retry limits still apply to failures.
        task.attempts = task.attempts.saturating_add(1);
    } else if task.state != TaskState::Running && task.state != TaskState::Review {
        // A duplicate report for a task that already finished is ignored.
        return Outcome::Idle;
    }
    // The agent answered: whatever failed before was not lasting.
    task.infra_failures = 0;
    task.not_before = None;
    task.blocked = None;
    let final_status = if ok {
        DispatchStatus::Done
    } else {
        DispatchStatus::Failed
    };
    if let Some(dispatch) = task.active_dispatch_mut() {
        dispatch.status = final_status;
        dispatch.result = summary.clone();
        if dispatch.finished_at.is_none() {
            dispatch.finished_at = Some(now);
        }
    } else if let Some(dispatch) = task.dispatches.last_mut()
        && dispatch.status == DispatchStatus::Exited
    {
        dispatch.status = final_status;
        dispatch.result = summary.clone();
    }
    if !ok {
        let reason = summary
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "worker reported failure".to_owned());
        task.error = Some(crate::model::truncate(&reason, 400));
        task.feedback = Some(clip(&reason, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS));
        return fail_attempt(task);
    }
    if let Some(text) = summary {
        task.summary = Some(crate::model::truncate(&text, 2_000));
    }
    task.error = None;
    advance_gates(task)
}

/// Apply a gate result (tests command exit or reviewer decision).
pub fn complete_gate(
    run: &mut Run,
    task_id: &str,
    passed: bool,
    output: Option<String>,
    now: u64,
) -> Outcome {
    let Some(task) = run.task_mut(task_id) else {
        return Outcome::Idle;
    };
    if !matches!(task.state, TaskState::Verifying | TaskState::Review) {
        return Outcome::Idle;
    }
    if let Some(dispatch) = task.active_dispatch_mut() {
        dispatch.status = if passed {
            DispatchStatus::Done
        } else {
            DispatchStatus::Failed
        };
        dispatch.finished_at.get_or_insert(now);
    }
    task.infra_failures = 0;
    task.not_before = None;
    task.blocked = None;
    if let Some(text) = &output {
        task.gate_output = Some(clip(text, 1_000, 3_000));
    }
    if !passed {
        let label = task
            .gates
            .get(task.gate_index as usize)
            .map_or("gate", GateSpec::label);
        let why = format!("{label} gate failed");
        task.feedback = Some(format!(
            "{why}\n{}",
            clip(
                output.as_deref().unwrap_or_default(),
                FEEDBACK_HEAD_CHARS,
                FEEDBACK_TAIL_CHARS
            )
        ));
        task.error = Some(why);
        return fail_attempt(task);
    }
    task.gate_index = task.gate_index.saturating_add(1);
    task.error = None;
    advance_gates(task)
}

/// Move to the next gate, or pass the task when all gates are done.
fn advance_gates(task: &mut Task) -> Outcome {
    if let Some(gate) = task.gates.get(task.gate_index as usize).cloned() {
        task.state = match gate {
            GateSpec::Tests { .. } => TaskState::Verifying,
            GateSpec::Review { .. } => TaskState::Review,
            // Its checks run first; approvals wait until they all passed.
            GateSpec::Spec(_) => {
                task.criteria.clear();
                TaskState::Verifying
            }
        };
        Outcome::Gate {
            index: usize::try_from(task.gate_index).unwrap_or(0),
            gate,
        }
    } else {
        task.state = TaskState::Passed;
        task.error = None;
        task.feedback = None;
        Outcome::Passed
    }
}

/// Retry when budget remains, otherwise fail terminally.
fn fail_attempt(task: &mut Task) -> Outcome {
    task.gate_index = 0;
    if task.attempts <= task.max_retries {
        task.state = TaskState::Ready;
        Outcome::Retry
    } else {
        task.state = TaskState::Failed;
        Outcome::Failed
    }
}

/// Recompute the run's final state from its tasks.
pub fn refresh_run_state(run: &mut Run) -> RunState {
    if run.cancelled {
        run.state = RunState::Cancelled;
        return run.state;
    }
    if run.tasks.is_empty() {
        run.state = RunState::Running;
        return run.state;
    }
    let reopened = run
        .tasks
        .iter()
        .any(|task| task.retried && !task.state.is_terminal());
    if !reopened && run.tasks.iter().any(|task| task.state == TaskState::Failed) {
        run.state = RunState::Failed;
    } else if run.tasks.iter().all(|task| task.state == TaskState::Passed) {
        run.state = RunState::Completed;
    } else if !reopened
        && run
            .tasks
            .iter()
            .any(|task| task.state == TaskState::Cancelled)
    {
        run.state = RunState::Cancelled;
    } else {
        run.state = RunState::Running;
    }
    run.state
}

/// Put a failed or cancelled task back into the run with a fresh retry budget, together with the
/// tasks that were cancelled only because it did not pass. Returns the ids that changed.
///
/// # Errors
///
/// The task is unknown, has not ended without passing, or depends on a task that still has not.
pub fn retry_task(run: &mut Run, task_id: &str) -> Result<Vec<String>, String> {
    let ended = |state: TaskState| matches!(state, TaskState::Failed | TaskState::Cancelled);
    if let Some(task) = run.task_mut(task_id)
        && !ended(task.state)
        && (task.blocked.is_some() || task.not_before.is_some())
    {
        // A person lifts what held it; what is done stays. Asking again for a task whose
        // dependencies conflict asks its agent to resolve them.
        task.resolve_conflicts |= !task.conflicts.is_empty();
        clear_holds(task);
        return Ok(vec![task_id.to_owned()]);
    }
    let task = run
        .task(task_id)
        .ok_or_else(|| format!("unknown task '{task_id}'"))?;
    if !ended(task.state) {
        return Err(format!("task '{task_id}' has not failed or been cancelled"));
    }
    if let Some(dep) = task
        .deps
        .iter()
        .find(|dep| run.task(dep).is_none_or(|dep| ended(dep.state)))
    {
        return Err(format!(
            "task '{task_id}' depends on '{dep}', which has not passed; retry that one first"
        ));
    }
    let mut changed = vec![task_id.to_owned()];
    if let Some(task) = run.task_mut(task_id) {
        reopen(task);
    }
    // Dependents that never ran wait again, level by level.
    loop {
        let blocked: Vec<String> = run
            .tasks
            .iter()
            .filter(|task| {
                task.state == TaskState::Cancelled
                    && task.error.as_deref() == Some(DEPENDENCY_FAILED)
                    && task
                        .deps
                        .iter()
                        .all(|dep| run.task(dep).is_some_and(|dep| !ended(dep.state)))
            })
            .map(|task| task.id.clone())
            .collect();
        if blocked.is_empty() {
            break;
        }
        for id in blocked {
            if let Some(task) = run.task_mut(&id) {
                reopen(task);
                changed.push(id);
            }
        }
    }
    run.cancelled = false;
    for id in refresh_ready(run) {
        if !changed.contains(&id) {
            changed.push(id);
        }
    }
    refresh_run_state(run);
    Ok(changed)
}

fn reopen(task: &mut Task) {
    task.state = TaskState::Pending;
    task.retried = true;
    task.attempts = 0;
    task.gate_index = 0;
    task.error = None;
    task.summary = None;
    task.gate_output = None;
    task.criteria.clear();
    task.mail_relaunches = 0;
    clear_holds(task);
}

/// Active tasks whose dispatch exceeded the task timeout.
pub fn expired(run: &Run, now: u64) -> Vec<String> {
    let mut out = Vec::new();
    for task in &run.tasks {
        if !task.state.is_active() || task.timeout_secs == 0 {
            continue;
        }
        if let Some(dispatch) = task.active_dispatch()
            && now.saturating_sub(dispatch.started_at) >= task.timeout_secs
        {
            out.push(task.id.clone());
        }
    }
    out
}

/// A person resumes a run: what held a task is lifted, a worker whose process is gone is put
/// back to Ready with its attempt, and a lost reviewer is closed so that it is asked again. Work
/// that waits at a gate is never done again. Returns the ids that changed.
pub fn recover(run: &mut Run, now: u64) -> Vec<String> {
    recover_where(run, now, |_| true)
}

/// [`recover`] for the tasks `chosen` picks.
pub(crate) fn recover_where(
    run: &mut Run,
    now: u64,
    chosen: impl Fn(&Task) -> bool,
) -> Vec<String> {
    let mut changed = Vec::new();
    for task in &mut run.tasks {
        // A question stays open over a resume: its answer lifts the wait.
        let asking = task.active_dispatch().is_none()
            && task
                .blocked
                .as_ref()
                .is_some_and(|blocked| blocked.reason == WAITING_FOR_ANSWER);
        if task.state.is_terminal() || asking || !chosen(task) {
            continue;
        }
        let held = task.blocked.is_some() || task.not_before.is_some() || task.gate_run.is_some();
        clear_holds(task);
        let running = task.active_dispatch().is_some();
        if let Some(dispatch) = task.active_dispatch_mut() {
            dispatch.status = DispatchStatus::Interrupted;
            dispatch.finished_at = Some(now);
        }
        if task.state == TaskState::Running {
            task.state = TaskState::Ready;
            task.gate_index = 0;
            task.attempts = task.attempts.saturating_sub(1);
            task.error = Some("interrupted by restart".to_owned());
        }
        if held || running {
            changed.push(task.id.clone());
        }
    }
    if !changed.is_empty() {
        refresh_run_state(run);
    }
    changed
}

/// Cancel a whole run: every unfinished task becomes Cancelled.
pub fn cancel_run(run: &mut Run, now: u64) -> Vec<String> {
    let mut changed = Vec::new();
    for task in &mut run.tasks {
        if task.state.is_terminal() {
            continue;
        }
        if let Some(dispatch) = task.active_dispatch_mut() {
            dispatch.status = DispatchStatus::Cancelled;
            dispatch.finished_at = Some(now);
        }
        task.state = TaskState::Cancelled;
        task.error = Some("run cancelled".to_owned());
        changed.push(task.id.clone());
    }
    run.cancelled = true;
    run.state = RunState::Cancelled;
    changed
}

/// Cancel one unfinished task.
pub(crate) fn cancel_task(run: &mut Run, task_id: &str, now: u64) -> bool {
    let Some(task) = run.task_mut(task_id) else {
        return false;
    };
    if task.state.is_terminal() {
        return false;
    }
    if let Some(dispatch) = task.active_dispatch_mut() {
        dispatch.status = DispatchStatus::Cancelled;
        dispatch.finished_at = Some(now);
    }
    task.state = TaskState::Cancelled;
    task.error = Some("cancelled".to_owned());
    refresh_run_state(run);
    true
}
