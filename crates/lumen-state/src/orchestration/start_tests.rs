//! Planning from the app: what was typed survives a failure and a cancel.

use lumen_common::testutil::{TestDir, wait_for};

use crate::State;

fn planned(state: &mut State) {
    wait_for("planning to end", || {
        state.orchestration_finish_start();
        !state.orchestration_start_form().unwrap().planning
    });
}

#[cfg(unix)]
#[test]
fn a_failed_or_cancelled_plan_keeps_the_goal() {
    let dir = TestDir::with_prefix("lumen-start", "fail");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let folder = dir.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    state
        .orchestration_seed_planner(&folder, "echo no plan here >&2; exit 3")
        .unwrap();
    state.orchestration_set_goal("fix uploads");
    state.orchestration_plan();
    planned(&mut state);
    let form = state.orchestration_start_form().unwrap();
    assert!(form.error.is_some_and(|why| why.contains("no plan here")));
    assert_eq!(form.goal, "fix uploads");

    state
        .orchestration_seed_planner(&folder, "sleep 30")
        .unwrap();
    state.orchestration_plan();
    assert!(state.orchestration_start_form().unwrap().planning);
    state.orchestration_cancel_plan();
    let form = state.orchestration_start_form().unwrap();
    assert!(!form.planning && form.plan.is_none() && form.error.is_none());
    assert_eq!(form.goal, "fix uploads");
}
