//! One screen-reader announcement per change of the shown run: what now needs a person
//! (assertive), and what failed or finished (polite). Permission requests are announced with
//! the other requests that wait for an answer.

use std::cell::RefCell;

use lumen_framework::Announce;
use lumen_i18n::Arg;

use crate::state::{
    OrchestrationRun as Run, OrchestrationTaskState as TaskState, State, orchestration_conflicted,
    orchestration_holds, orchestration_out_of_budget,
};
use crate::view::i18n::tr_args;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Entered {
    NeedsYou,
    Failed,
    Finished,
}

/// The run last looked at, and what stood in each of its tasks.
type Look = Option<(String, Vec<(Entered, String)>)>;

thread_local! {
    static SEEN: RefCell<Look> = const { RefCell::new(None) };
}

fn standing(run: &Run) -> impl Iterator<Item = (Entered, &str)> {
    run.tasks.iter().filter_map(|task| {
        let entered = match task.state {
            TaskState::Pending | TaskState::Ready
                if orchestration_conflicted(task) || orchestration_out_of_budget(task) =>
            {
                Entered::NeedsYou
            }
            TaskState::Review => Entered::NeedsYou,
            TaskState::Failed => Entered::Failed,
            TaskState::Passed if orchestration_holds(run, task) => Entered::NeedsYou,
            TaskState::Passed => Entered::Finished,
            _ => return None,
        };
        Some((entered, task.id.as_str()))
    })
}

/// What changed since the last frame. The first look at a run says nothing.
pub(crate) fn announcements(state: &State) -> Vec<Announce> {
    SEEN.with(|cell| {
        let mut seen = cell.borrow_mut();
        let Some(run) = state.orchestration_view_run() else {
            *seen = None;
            return Vec::new();
        };
        let known = seen.as_ref().filter(|(id, _)| *id == run.meta.id);
        if known.is_some_and(|(_, entries)| {
            standing(run).eq(entries.iter().map(|(what, id)| (*what, id.as_str())))
        }) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some((_, entries)) = known {
            for (what, key, assertive) in [
                (Entered::NeedsYou, "orchestration.announce.needs_you", true),
                (Entered::Failed, "orchestration.announce.failed", false),
                (Entered::Finished, "orchestration.announce.finished", false),
            ] {
                let new: Vec<&str> = standing(run)
                    .filter(|(entered, task)| {
                        *entered == what
                            && !entries.iter().any(|(old, id)| *old == what && id == task)
                    })
                    .map(|(_, task)| task)
                    .collect();
                if !new.is_empty() {
                    let text = tr_args(key, &[("tasks", Arg::Str(&new.join(", ")))]);
                    out.push(Announce::new(text, assertive));
                }
            }
        }
        let entries = standing(run)
            .map(|(what, id)| (what, id.to_owned()))
            .collect();
        *seen = Some((run.meta.id.clone(), entries));
        out
    })
}
