//! Slow commands must not hold the UI thread: they return at once with a `Working…` status
//! and report through `tick` when the worker finishes.

use std::path::Path;
use std::time::Duration;

use super::support::*;
use crate::status::StatusMessage;
use crate::*;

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
    state.cwd = dir.to_path_buf();
    let before = state.active_session().map_or(0, |s| s.messages.len());
    // The command parks until the test releases it: the call returning while it is parked proves it
    // does not wait for the command, with no latency bound that a scheduler stall could break.
    state.handle_command("/run while [ ! -e release ]; do sleep 0.01; done; echo slow-done");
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
    state.cwd = dir.to_path_buf();
    let origin = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    state.handle_command("/run sleep 0.3; echo for-origin");
    state.new_session();
    let other = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert_ne!(origin, other);
    settle(&mut state);
    let origin_text: Vec<String> = state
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
            .sessions
            .iter()
            .find(|s| s.id == other)
            .is_some_and(|s| s.messages.is_empty()),
        "the new session must stay empty"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failing_command_is_reported_as_an_error_message() {
    let (mut state, dir) = fresh_state("task-fail");
    state.cwd = dir.to_path_buf();
    state.handle_command("/run exit 3");
    settle(&mut state);
    let error = state
        .active_session()
        .and_then(|s| s.messages.last())
        .is_some_and(|m| m.error);
    assert!(error, "non-zero exit marks the reply as an error");
    assert!(last_text(&state).contains("exit 3"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn git_commands_report_after_the_worker_finishes() {
    let (mut state, dir) = fresh_state("task-git");
    state.cwd = dir.to_path_buf();
    let before = state.active_session().map_or(0, |s| s.messages.len());
    state.handle_command("/git log");
    assert!(state.has_running_tasks(), "git runs off the UI thread");
    settle(&mut state);
    // The temp directory may sit inside a repository (git succeeds) or outside one (git
    // fails with "Git log failed"): either way the worker posts exactly one reply.
    let after = state.active_session().map_or(0, |s| s.messages.len());
    assert!(
        after > before,
        "worker posted no reply: {}",
        last_text(&state)
    );
    assert!(!state.has_running_tasks());
    let _ = std::fs::remove_dir_all(&dir);
}

fn texts_of(state: &State, id: &str) -> Vec<String> {
    state
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default()
}

fn active_id(state: &State) -> String {
    state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default()
}

/// Issue `command`, open a new session while it runs, and return `(origin, other)` after settling.
fn issue_then_switch(tag: &str, command: &str) -> (State, String, String, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.cwd = dir.to_path_buf();
    let origin = active_id(&state);
    state.handle_command(command);
    assert!(
        state.has_running_tasks(),
        "{command} runs off the UI thread"
    );
    state.new_session();
    let other = active_id(&state);
    assert_ne!(origin, other);
    settle(&mut state);
    (state, origin, other, dir)
}

#[test]
fn git_result_lands_in_the_session_that_issued_the_command() {
    let (state, origin, other, dir) = issue_then_switch("task-git-origin", "/git log");
    assert!(
        !texts_of(&state, &origin).is_empty(),
        "origin got the reply"
    );
    assert!(
        texts_of(&state, &other).is_empty(),
        "new session stays empty"
    );
    assert_eq!(
        active_id(&state),
        other,
        "the user stays on the new session"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn forge_result_lands_in_the_session_that_issued_the_command() {
    let (state, origin, other, dir) = issue_then_switch("task-forge-origin", "/forge status");
    // `/forge status` now reports through the neutral Forge trait as `<kind> [<repo>] (<cli>): <state>` (the repo name depends on the checkout, so match loosely).
    assert!(
        texts_of(&state, &origin)
            .iter()
            .any(|t| t.starts_with("GitHub") && t.contains("(gh):")),
        "{:?}",
        texts_of(&state, &origin)
    );
    assert!(texts_of(&state, &other).is_empty());
    assert_eq!(active_id(&state), other);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browser_task_posts_to_its_origin_session() {
    let (mut state, dir) = fresh_state("task-browser-origin");
    let origin = active_id(&state);
    // The browser continuations report through `push_system` like every other task.
    state.spawn_task(
        "browser design",
        || "captured".to_owned(),
        |s, text| {
            s.push_system(text);
        },
    );
    state.new_session();
    let other = active_id(&state);
    settle(&mut state);
    assert_eq!(texts_of(&state, &origin), vec!["captured".to_owned()]);
    assert!(texts_of(&state, &other).is_empty());
    assert_eq!(active_id(&state), other);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn background_task_keeps_the_foreground_view_untouched() {
    let (mut state, dir) = fresh_state("task-foreground");
    state.cwd = dir.to_path_buf();
    state.handle_command("/run sleep 0.2; echo quiet");
    state.new_session();
    state.scroll_up = 120.0;
    let tab = state.center_tab();
    settle(&mut state);
    assert_eq!(state.scroll_up, 120.0, "scroll of the viewed session");
    assert_eq!(state.center_tab(), tab);
    let _ = std::fs::remove_dir_all(&dir);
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
    state.sessions.retain(|s| s.id != origin);
    state.active = 0;
    let current = active_id(&state);
    settle(&mut state);
    assert_eq!(texts_of(&state, &current), vec!["late reply".to_owned()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_knows_whether_its_workspace_is_still_current() {
    let (mut state, dir) = fresh_state("task-workspace");
    let first = state.cwd.clone();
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

fn unread_of(state: &State, id: &str) -> bool {
    state
        .sessions
        .iter()
        .find(|s| s.id == id)
        .is_some_and(|s| s.unread)
}

#[test]
fn result_in_a_background_session_marks_it_unread() {
    let (mut state, dir) = fresh_state("task-unread");
    state.cwd = dir.to_path_buf();
    let origin = active_id(&state);
    state.handle_command("/run sleep 0.2; echo done-in-background");
    state.new_session();
    let other = active_id(&state);
    settle(&mut state);
    assert!(unread_of(&state, &origin), "origin shows the unread dot");
    assert!(!unread_of(&state, &other), "the viewed session stays read");
    // Opening the session clears the dot (viewing acknowledges).
    let index = state.sessions.iter().position(|s| s.id == origin);
    state.select_session(index.unwrap_or(0));
    assert!(!unread_of(&state, &origin));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn result_in_the_viewed_session_does_not_mark_it_unread() {
    let (mut state, dir) = fresh_state("task-read");
    state.cwd = dir.to_path_buf();
    let origin = active_id(&state);
    state.handle_command("/run echo visible");
    settle(&mut state);
    assert!(!unread_of(&state, &origin));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn result_behind_another_tab_marks_the_session_unread() {
    let (mut state, dir) = fresh_state("task-unread-tab");
    state.cwd = dir.to_path_buf();
    let origin = active_id(&state);
    state.handle_command("/run sleep 0.2; echo behind-tab");
    state.show_center(CenterTab::Terminal);
    settle(&mut state);
    assert!(unread_of(&state, &origin), "chat is not on screen");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_without_a_message_leaves_the_session_read() {
    let (mut state, dir) = fresh_state("task-silent");
    let origin = active_id(&state);
    state.spawn_task(
        "quiet",
        || (),
        |s, ()| s.status = StatusMessage::info("quiet done"),
    );
    state.new_session();
    settle(&mut state);
    assert!(!unread_of(&state, &origin));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn background_commands_are_capped_and_the_refused_one_never_runs() {
    use std::cell::Cell;
    use std::rc::Rc;

    let (mut state, _dir) = fresh_state("task-cap");
    let ran = Rc::new(Cell::new(0usize));
    for n in 0..24 {
        let ran = Rc::clone(&ran);
        state.spawn_task(
            format!("job {n}"),
            || std::thread::sleep(Duration::from_millis(150)),
            move |_, ()| ran.set(ran.get() + 1),
        );
    }
    assert!(
        state.status.starts_with("Too many background commands"),
        "status={}",
        state.status
    );
    assert!(wait_until(|| {
        state.tick();
        !state.has_running_tasks()
    }));
    assert_eq!(ran.get(), 16, "only the accepted commands report back");
}
