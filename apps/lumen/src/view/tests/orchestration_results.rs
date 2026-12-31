//! A held result's card, its two answers and what is announced about a run.

use super::*;
use crate::state::{OrchestrationTaskState as TaskState, State};
use crate::view::i18n::tr;
use lumen_common::testutil::TestDir;

fn held_run(dir: &TestDir) -> State {
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.orchestration_seed_held_run().expect("a stored run");
    state
}

#[test]
fn a_held_result_says_why_and_accept_releases_it() {
    let dir = TestDir::with_prefix("lumen-view-held", "accept");
    let state = held_run(&dir);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let drawn = runtime.tree_text().to_owned();
    for text in [
        crate::view::i18n::tr_args(
            "orchestration.result.checks_changed",
            &[("files", lumen_i18n::Arg::Str("tests/upload.rs"))],
        ),
        crate::view::i18n::tr_args(
            "orchestration.result.left_out",
            &[("files", lumen_i18n::Arg::Str(".env"))],
        ),
        tr("orchestration.held.accept"),
    ] {
        assert!(drawn.contains(&text), "missing {text}: {drawn}");
    }
    click(&mut runtime, "orchestration.held.first.accept");
    let run = runtime.state().orchestration_view_run().unwrap();
    assert!(run.task("first").unwrap().result.as_ref().unwrap().accepted);
    assert!(!runtime.tree_text().contains("orchestration.held.first"));
}

#[test]
fn cancelling_the_waiting_tasks_takes_two_presses() {
    let dir = TestDir::with_prefix("lumen-view-held", "cancel");
    let state = held_run(&dir);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let state_of = |runtime: &Runtime<State>| {
        let run = runtime.state().orchestration_view_run().unwrap();
        run.task("next").unwrap().state
    };
    click(&mut runtime, "orchestration.held.first.cancel");
    assert_eq!(state_of(&runtime), TaskState::Pending);
    assert!(
        runtime
            .tree_text()
            .contains(&tr("orchestration.held.cancel_confirm"))
    );
    click(&mut runtime, "orchestration.held.first.cancel");
    assert_eq!(state_of(&runtime), TaskState::Cancelled);
}

#[test]
fn a_run_announces_each_change_once() {
    let dir = TestDir::with_prefix("lumen-view-held", "announce");
    let mut state = held_run(&dir);
    let said = crate::view::orchestration::announcements;
    assert!(said(&state).is_empty(), "the first look says nothing");
    state.orchestration_seed_failure().expect("a stored task");
    assert_eq!(said(&state).len(), 1);
    assert!(said(&state).is_empty());
}

#[test]
fn a_run_out_of_budget_says_so_and_a_press_adds_to_it() {
    let dir = TestDir::with_prefix("lumen-view-held", "budget");
    let state = held_run(&dir);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    let title = crate::view::i18n::tr_args(
        "orchestration.budget.title",
        &[("n", lumen_i18n::Arg::Usize(1))],
    );
    assert!(runtime.tree_text().contains(&title));
    click(&mut runtime, "orchestration.budget.add");
    let state = runtime.state();
    assert_eq!(state.status(), tr("orchestration.budget.added"));
    assert_eq!(state.orchestration_added_budget(), 5_000_000);
    let run = state.orchestration_view_run().unwrap();
    assert!(run.task("paid").unwrap().blocked.is_none(), "lifted");
}

#[test]
fn the_agent_is_asked_to_resolve_a_conflict() {
    let dir = TestDir::with_prefix("lumen-view-held", "resolve");
    let mut runtime = runtime_for(held_run(&dir), (1568.0, 1005.0));
    click(&mut runtime, "orchestration.conflicts.joined.resolve");
    let run = runtime.state().orchestration_view_run().unwrap();
    assert!(run.task("joined").unwrap().resolve_conflicts);
}

#[test]
fn resume_takes_up_an_interrupted_run() {
    let dir = TestDir::with_prefix("lumen-view-held", "resume");
    let mut runtime = runtime_for(held_run(&dir), (1568.0, 1005.0));
    assert!(runtime.state().orchestration_interrupted());
    click(&mut runtime, "orchestration.resume");
    lumen_common::testutil::wait_for("the run to be taken up", || {
        runtime.state_mut().tick();
        !runtime.state().orchestration_interrupted()
    });
}

#[test]
fn a_row_opens_into_its_card() {
    let dir = TestDir::with_prefix("lumen-view-held", "row");
    let mut runtime = runtime_for(held_run(&dir), (1568.0, 1400.0));
    let card = crate::view::i18n::tr_args(
        "orchestration.attempts",
        &[("n", lumen_i18n::Arg::Usize(0))],
    );
    assert!(!runtime.tree_text().contains(&card));
    click(&mut runtime, "orchestration.task.next");
    assert!(runtime.tree_text().contains(&card));
}

#[test]
fn the_settings_step_the_agents_of_this_computer() {
    let dir = TestDir::with_prefix("lumen-view-held", "agents");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings_anchor(
        crate::state::SettingsPane::Orchestration,
        "orchestration-parallel",
    );
    let before = state.orchestration_config().max_agents;
    let mut runtime = runtime_for(state, (1568.0, 2400.0));
    click(&mut runtime, "settings.orch.agents.up");
    assert_eq!(
        runtime.state().orchestration_config().max_agents,
        before + 1
    );
    click(&mut runtime, "settings.orch.budget.up");
    assert_eq!(
        runtime.state().orchestration_config().budget_microusd,
        1_000_000
    );
}

#[test]
fn apply_and_undo_change_the_files_of_a_real_repository() {
    use lumen_common::testutil::{git, init_repo};
    let dir = TestDir::with_prefix("lumen-view-held", "apply");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_repo(&repo);
    let file = repo.join("a.txt");
    let commit = |text: &str| {
        std::fs::write(&file, text).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "step"]);
        git(&repo, &["rev-parse", "HEAD"]).trim().to_owned()
    };
    let base = commit("one\n");
    let result = commit("two\n");
    git(&repo, &["reset", "-q", "--hard", &base]);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&repo);
    state
        .orchestration_seed_ended_run(&repo, &base, &result)
        .expect("a stored run");
    finish_background_work(&mut state);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    // The change can be read before it is applied.
    click(&mut runtime, "orchestration.apply.review");
    finish_background_work(runtime.state_mut());
    runtime.frame(0.0);
    let diff = runtime.state().diff().expect("the diff viewer");
    assert!(
        diff.files.iter().any(|file| file.path == "a.txt"),
        "{diff:?}"
    );
    runtime.state_mut().open_orchestration_page();
    finish_background_work(runtime.state_mut());
    runtime.frame(0.0);
    for expected in ["two\n", "one\n"] {
        click(&mut runtime, "orchestration.apply.button");
        finish_background_work(runtime.state_mut());
        runtime.frame(0.0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
    }
}

#[cfg(unix)]
#[test]
fn a_run_starts_from_a_typed_goal_after_its_plan_was_edited() {
    use lumen_framework::{Chord, ChordKey, ChordMods, KeyInput};
    let dir = TestDir::with_prefix("lumen-view-held", "start");
    let folder = dir.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let mut state = State::new_with_data_dir(dir.join("data"));
    let plan = r#"echo '{"tasks":[{"id":"a","title":"First","prompt":"do a","deps":[]},{"id":"b","title":"Second","prompt":"do b","deps":["a"]}]}'"#;
    state.orchestration_seed_planner(&folder, plan).unwrap();
    let mut runtime = runtime_for(state, (1568.0, 1400.0));
    assert!(runtime.focus_key_by_key(crate::state::ORCHESTRATION_GOAL_KEY));
    runtime.frame(0.0);
    runtime
        .state_mut()
        .on_focus_key(Some(crate::state::ORCHESTRATION_GOAL_KEY));
    // Typed with an input method; Enter breaks the line and the chord plans.
    let state = runtime.state_mut();
    state.handle_key(KeyInput::Preedit("업".into()));
    state.handle_key(KeyInput::Text("업로드를 고친다".into()));
    state.handle_key(KeyInput::Enter);
    state.handle_key(KeyInput::Text("진행 막대도".into()));
    assert!(state.handle_chord(Chord {
        key: ChordKey::Enter,
        mods: ChordMods {
            cmd: true,
            ..ChordMods::default()
        },
    }));
    lumen_common::testutil::wait_for("the plan", || {
        runtime.state_mut().tick();
        runtime
            .state()
            .orchestration_start_form()
            .is_some_and(|form| form.plan.is_some())
    });
    runtime.frame(0.0);
    assert!(
        runtime.state().orchestration_view_run().is_none(),
        "no worker yet"
    );
    click(&mut runtime, "orchestration.start.remove.0");
    click(&mut runtime, "orchestration.start.go");
    lumen_common::testutil::wait_for("the run", || {
        runtime.state_mut().tick();
        runtime.state().orchestration_view_run().is_some()
    });
    let run = runtime.state().orchestration_view_run().unwrap();
    assert_eq!(run.meta.goal, "업로드를 고친다\n진행 막대도");
    assert_eq!(run.tasks.len(), 1);
    assert!(run.tasks[0].id == "b" && run.tasks[0].deps.is_empty());
}

#[test]
fn the_budget_of_a_dollar_and_a_half_reads_as_such() {
    let dir = TestDir::with_prefix("lumen-view-held", "money");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state
        .orchestration_seed_budget(1_500_000)
        .expect("saved settings");
    state.show_settings_anchor(
        crate::state::SettingsPane::Orchestration,
        "orchestration-parallel",
    );
    assert!(tree(state, 1568.0, 2400.0).contains("$1.50"));
}

#[test]
fn a_plan_shows_a_hidden_character_command_and_a_foreign_agent() {
    let dir = TestDir::with_prefix("lumen-view-held", "plan");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.orchestration_seed_plan();
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    runtime.frame(0.0);
    let text = runtime.tree_text();
    assert!(text.contains("U+202E"), "{text}");
    assert!(text.contains("codex"), "{text}");
    assert!(text.contains(&tr("chat_agents.risk.delete")));
    click(&mut runtime, "orchestration.start.remove_command.1.0");
    runtime.frame(0.0);
    assert!(!runtime.tree_text().contains("U+202E"));
}

#[test]
fn an_agents_commands_wait_on_the_run_page_until_allowed_or_removed() {
    for answer in ["allow", "remove"] {
        let dir = TestDir::with_prefix("lumen-view-held", answer);
        let mut state = held_run(&dir);
        state
            .orchestration_seed_agent_commands()
            .expect("a stored task");
        let mut runtime = runtime_for(state, (1568.0, 1005.0));
        assert!(runtime.tree_text().contains("U+202E"));
        click(&mut runtime, &format!("orchestration.commands.{answer}"));
        let run = runtime.state().orchestration_view_run().unwrap();
        assert!(run.unapproved_commands().is_empty(), "{answer}");
        let kept = !run.task("added").unwrap().gates.is_empty();
        assert_eq!(kept, answer == "allow");
    }
}
