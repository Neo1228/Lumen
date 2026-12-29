//! Slow commands must not hold the UI thread: they return at once with a `Working…` status
//! and report through `tick` when the worker finishes.

use std::path::Path;
use std::time::Duration;

use super::support::*;
use crate::*;

/// `/run` uses the platform shell (`sh`, or `cmd` on Windows). Both wait for a `release` file.
const PARKED_RUN: &str = if cfg!(windows) {
    "/run for /l %i in (0,0,1) do @if exist release (echo slow-done& exit 0)"
} else {
    "/run while [ ! -e release ]; do sleep 0.01; done; echo slow-done"
};

/// A command that is still running when the caller has moved on.
const DELAYED_RUN: &str = if cfg!(windows) {
    "/run ping -n 2 127.0.0.1 >nul & echo for-origin"
} else {
    "/run sleep 0.3; echo for-origin"
};

fn last_text(state: &State) -> String {
    state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

#[test]
fn run_returns_immediately_and_reports_on_tick() {
    let (mut state, dir) = fresh_state("task-run");
    state.ws.cwd = dir.to_path_buf();
    let before = state.active_session().map_or(0, |s| s.messages.len());
    // The command parks until the test releases it: the call returning while it is parked proves it
    // does not wait for the command, with no latency bound that a scheduler stall could break.
    state.handle_command(PARKED_RUN);
    assert!(
        state.status.starts_with("Working…"),
        "status={}",
        state.status
    );
    assert!(state.has_running_tasks() && state.has_pending_io());
    assert_eq!(
        state.active_session().map_or(0, |s| s.messages.len()),
        before
    );
    // Ticks while it runs stay cheap and change nothing.
    for _ in 0..20 {
        state.tick();
    }
    assert!(state.has_running_tasks(), "still parked after the ticks");
    std::fs::write(dir.join("release"), "").expect("release the command");
    settle(&mut state);
    assert!(!state.has_running_tasks());
    assert!(
        last_text(&state).contains("slow-done"),
        "{}",
        last_text(&state)
    );
    assert_eq!(state.status, "Ready");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn result_lands_in_the_session_that_issued_the_command() {
    let (mut state, dir) = fresh_state("task-session");
    state.ws.cwd = dir.to_path_buf();
    let origin = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    state.handle_command(DELAYED_RUN);
    state.new_session();
    let other = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert_ne!(origin, other);
    settle(&mut state);
    let origin_text: Vec<String> = state
        .chats
        .sessions
        .iter()
        .find(|s| s.id == origin)
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default();
    assert!(
        origin_text.iter().any(|t| t.contains("for-origin")),
        "{origin_text:?}"
    );
    assert!(
        state
            .chats
            .sessions
            .iter()
            .find(|s| s.id == other)
            .is_some_and(|s| s.messages.is_empty()),
        "the new session must stay empty"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn texts_of(state: &State, id: &str) -> Vec<String> {
    state
        .chats
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn task_whose_session_was_deleted_posts_to_the_active_session() {
    let (mut state, dir) = fresh_state("task-origin-gone");
    let origin = active_id(&state);
    state.spawn_task(
        "late",
        || "late reply".to_owned(),
        |s, text| s.push_system(text),
    );
    state.new_session();
    state.chats.sessions.retain(|s| s.id != origin);
    state.chats.active = 0;
    let current = active_id(&state);
    settle(&mut state);
    assert_eq!(texts_of(&state, &current), vec!["late reply".to_owned()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_knows_whether_its_workspace_is_still_current() {
    let (mut state, dir) = fresh_state("task-workspace");
    let first = state.ws.cwd.clone();
    let second = dir.join("second");
    let _ = std::fs::create_dir_all(&second);
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let record = |label: &'static str, seen: &std::rc::Rc<RefCell<Vec<_>>>| {
        let seen = std::rc::Rc::clone(seen);
        move |s: &mut State, _: ()| {
            seen.borrow_mut().push((
                label,
                s.task_workspace_is_current(),
                s.task_workspace().map(Path::to_path_buf),
            ));
        }
    };
    state.spawn_task("same", || (), record("same", &seen));
    settle(&mut state);
    state.spawn_task(
        "moved",
        || std::thread::sleep(Duration::from_millis(100)),
        record("moved", &seen),
    );
    state.set_workspace(&second);
    settle(&mut state);
    let seen = seen.borrow();
    assert_eq!(seen[0], ("same", true, Some(first.clone())));
    assert!(!seen[1].1, "workspace changed while the task ran");
    assert_eq!(seen[1].2, Some(first));
    assert!(
        state.task_workspace().is_none(),
        "no origin outside a continuation"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn background_commands_are_capped_and_the_rest_wait_their_turn() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::tasks::MAX_TASKS;

    let (mut state, _dir) = fresh_state("task-cap");
    let ran = Rc::new(Cell::new(0usize));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    for n in 0..MAX_TASKS + 8 {
        let ran = Rc::clone(&ran);
        let (running, peak) = (Arc::clone(&running), Arc::clone(&peak));
        state.spawn_task(
            format!("job {n}"),
            move || {
                peak.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(150));
                running.fetch_sub(1, Ordering::SeqCst);
            },
            move |_, ()| ran.set(ran.get() + 1),
        );
    }
    assert!(!state.can_spawn_task(), "a new one would have to wait");
    assert!(wait_until(|| {
        state.tick();
        !state.has_running_tasks()
    }));
    // None is dropped: a caller's "loading" flag is only cleared by its continuation.
    assert_eq!(ran.get(), MAX_TASKS + 8);
    assert!(
        peak.load(Ordering::SeqCst) <= MAX_TASKS,
        "no more than the cap at once"
    );
}
