//! What a driver notes on a dispatch it has just recorded.

use crate::model::Run;

/// Set aside `amount` of the budget for a dispatch while it runs.
pub(crate) fn set_reserved(
    run: &mut Run,
    task_id: &str,
    dispatch_id: &str,
    amount: u64,
    uncapped: bool,
) {
    if let Some(dispatch) = run
        .task_mut(task_id)
        .and_then(|task| task.dispatches.iter_mut().find(|d| d.id == dispatch_id))
    {
        dispatch.reserved_microusd = amount;
        dispatch.uncapped = uncapped && amount > 0;
    }
}

/// Note that the dispatch's agent runs inside the driver's process, which has no pid.
pub(crate) fn set_in_process(run: &mut Run, task_id: &str, dispatch_id: &str, in_process: bool) {
    if let Some(dispatch) = run.task_mut(task_id).and_then(|task| {
        task.dispatches
            .iter_mut()
            .find(|dispatch| dispatch.id == dispatch_id)
    }) {
        dispatch.in_process = in_process;
        dispatch.driver = in_process.then(std::process::id);
    }
}
