//! Planning from the app: what was typed survives a failure and a cancel.

use lumen_common::testutil::TestDir;
#[cfg(unix)]
use lumen_common::testutil::wait_for;

use crate::State;

#[cfg(unix)]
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
    assert_eq!(form.goal.text(), "fix uploads");

    state
        .orchestration_seed_planner(&folder, "sleep 30")
        .unwrap();
    state.orchestration_plan();
    assert!(state.orchestration_start_form().unwrap().planning);
    state.orchestration_cancel_plan();
    let form = state.orchestration_start_form().unwrap();
    assert!(!form.planning && form.plan.is_none() && form.error.is_none());
    assert_eq!(form.goal.text(), "fix uploads");
}

#[test]
fn the_form_keeps_a_budget_of_a_dollar_and_a_half() {
    let dir = TestDir::with_prefix("lumen-start", "budget");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.update_orchestration_config(|config| config.budget_microusd = 1_500_000);
    state.orchestration_open_start();
    let form = state.orchestration_start_form().unwrap();
    assert_eq!(form.budget_microusd, 1_500_000);
}
