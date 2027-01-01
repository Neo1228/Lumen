//! A task across projects through the app's own dialogs: creation, partial failure, what the
//! agent is given, restart, and removal.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, git, init_repo};
use lumen_input::KeyInput;

use super::create::WorkspaceAgent;
use super::{NavOverlay, TaskAction};
use crate::State;

const CEILING: Duration = Duration::from_secs(60);

fn wait_for(state: &mut State, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + CEILING;
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for the state");
        std::thread::yield_now();
    }
}

fn repo(root: &TestDir, name: &str) -> PathBuf {
    let path = root.join(name);
    assert!(std::fs::create_dir_all(&path).is_ok());
    init_repo(&path);
    assert!(std::fs::write(path.join("a.txt"), "one\n").is_ok());
    git(&path, &["add", "."]);
    git(&path, &["commit", "-q", "-m", "first"]);
    lumen_common::paths::canonicalize(&path).unwrap_or(path)
}

fn state_on(dir: &TestDir, cwd: &Path) -> State {
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.models.provider = "missing-provider".into();
    state.models.model = "missing-model".into();
    state.set_workspace(cwd);
    state.enable_nav_scans();
    state
}

/// Open the creation dialog on `primary` with `also` chosen and `name` typed, and submit.
fn submit_task(state: &mut State, primary: &Path, also: &Path, name: &str) {
    state.ws.recent_workspaces = vec![also.to_string_lossy().into_owned()];
    state.request_workspace_scan();
    wait_for(state, |s| s.ws.nav.list.repos.len() == 2);
    state.open_new_workspace_in(Some(primary), None);
    wait_for(state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.branch_count > 0)
    });
    state.new_workspace_pick_agent(WorkspaceAgent::Chat);
    state.new_workspace_focus(crate::CreateField::Name);
    state.handle_key(KeyInput::Text(name.to_owned()));
    state.new_workspace_toggle_also_list();
    state.new_workspace_toggle_also(&also.to_string_lossy());
    let view = state.new_workspace_view();
    assert!(
        view.is_some_and(|view| view
            .also
            .iter()
            .any(|project| project.selected && project.detail.starts_with("wt/"))),
        "the dialog shows what the other project gets"
    );
    state.submit_new_workspace();
}

/// The grouped view once its worker is done.
fn settled(state: &mut State) {
    wait_for(state, |s| {
        s.task_group_view().is_some_and(|view| view.busy.is_none())
    });
}

#[test]
fn creating_a_task_shares_exactly_its_worktrees_and_survives_a_restart() {
    let dir = TestDir::with_prefix("lumen-task", "create").canonical();
    let (a, b, c) = (repo(&dir, "a"), repo(&dir, "b"), repo(&dir, "c"));
    let mut state = state_on(&dir, &a);
    submit_task(&mut state, &a, &b, "login");
    let primary = dir.join("a-login");
    let other = dir.join("b-login");
    wait_for(&mut state, |s| s.ws.cwd == primary);
    assert!(primary.join("a.txt").is_file() && other.join("a.txt").is_file());

    assert_eq!(state.task_extra_roots(&primary), vec![other.clone()]);
    assert_eq!(state.task_extra_roots(&other), vec![primary.clone()]);
    // Neither the main checkouts nor an unrelated repository get anything.
    for outside in [&a, &b, &c] {
        assert!(state.task_extra_roots(outside).is_empty());
        assert!(state.task_prompt_section(outside).is_empty());
    }
    let prompt = state.task_prompt_section(&primary);
    assert!(prompt.contains(&other.display().to_string()), "{prompt}");
    assert!(prompt.contains("- b:"), "{prompt}");
    assert!(!prompt.contains(&c.display().to_string()), "{prompt}");
    assert_eq!(state.task_sidebar_rows().len(), 1);
    drop(state);

    let restarted = state_on(&dir, &other);
    assert_eq!(restarted.task_extra_roots(&other), vec![primary.clone()]);
    assert!(restarted.task_rows().iter().any(|row| row.current));
}

#[test]
fn a_partly_created_task_opens_its_view_and_can_be_retried() {
    let dir = TestDir::with_prefix("lumen-task", "partial").canonical();
    let (a, b) = (repo(&dir, "a"), repo(&dir, "b"));
    assert!(std::fs::create_dir_all(b.join(".lumen")).is_ok());
    assert!(
        std::fs::write(
            b.join(".lumen").join("repo.json"),
            r#"{"defaultBase":"release"}"#
        )
        .is_ok()
    );
    let mut state = state_on(&dir, &a);
    submit_task(&mut state, &a, &b, "half");
    wait_for(&mut state, |s| s.nav_overlay() == NavOverlay::TaskGroup);
    settled(&mut state);
    let view = state.task_group_view();
    assert!(
        view.as_ref()
            .is_some_and(|view| !view.complete && view.members[1].failed),
        "{view:?}"
    );
    // The failed repository is not shared.
    assert!(state.task_extra_roots(&dir.join("a-half")).is_empty());

    git(&b, &["branch", "release"]);
    state.task_run(TaskAction::Resume, None);
    settled(&mut state);
    let view = state.task_group_view();
    assert!(view.is_some_and(|view| view.complete));
    assert_eq!(
        state.task_extra_roots(&dir.join("a-half")),
        vec![dir.join("b-half")]
    );
}

#[test]
fn removing_a_task_asks_before_deleting_uncommitted_work() {
    let dir = TestDir::with_prefix("lumen-task", "remove").canonical();
    let (a, b) = (repo(&dir, "a"), repo(&dir, "b"));
    let mut state = state_on(&dir, &a);
    submit_task(&mut state, &a, &b, "tidy");
    let (first, second) = (dir.join("a-tidy"), dir.join("b-tidy"));
    wait_for(&mut state, |s| s.ws.cwd == first);
    assert!(std::fs::write(second.join("draft.txt"), "keep me\n").is_ok());

    state.open_task_group("tidy");
    settled(&mut state);
    state.task_remove();
    settled(&mut state);
    let confirm = state.task_group_view().and_then(|view| view.confirm);
    assert!(
        confirm.as_ref().is_some_and(|confirm| confirm.destructive),
        "{confirm:?}"
    );
    // Keeping leaves everything.
    state.task_cancel_remove();
    assert!(second.join("draft.txt").is_file() && first.is_dir());

    // Work that appears after the question asks again instead of being deleted.
    state.task_remove();
    settled(&mut state);
    assert!(std::fs::write(first.join("late.txt"), "new\n").is_ok());
    state.task_confirm_remove();
    settled(&mut state);
    assert!(first.join("late.txt").is_file() && second.join("draft.txt").is_file());
    assert!(
        state
            .task_group_view()
            .is_some_and(|view| view.confirm.is_some())
    );

    state.task_confirm_remove();
    // The view closes when all is removed, and stays with the reason when not.
    wait_for(&mut state, |s| {
        s.task_group_view().is_none_or(|view| view.busy.is_none())
    });
    let left = state.task_group_view();
    assert!(state.task_groups().is_empty(), "{left:?}");
    assert!(!first.exists() && !second.exists());
    // The open workspace was in the task: the app moved to the project first.
    assert_eq!(state.ws.cwd, a);
}

#[test]
fn an_edit_in_another_repository_is_checkpointed_there() {
    let dir = TestDir::with_prefix("lumen-task", "checkpoint").canonical();
    let (a, b) = (repo(&dir, "a"), repo(&dir, "b"));
    let mut state = state_on(&dir, &a);
    submit_task(&mut state, &a, &b, "undo");
    let (first, second) = (dir.join("a-undo"), dir.join("b-undo"));
    wait_for(&mut state, |s| s.ws.cwd == first);
    let session = state.active_session_id();
    state.push_system("turn");
    let at = state
        .active_session()
        .map_or(0, |session| session.messages.len().saturating_sub(1));
    state.checkpoint_begin_turn(&session, at, &first);
    assert!(std::fs::write(second.join("a.txt"), "two\n").is_ok());
    state.checkpoint_record_change(
        &session,
        lumen_provider::FileChange {
            path: second.join("a.txt").to_string_lossy().into_owned(),
            before: Some(b"one\n".to_vec()).into(),
            after: Some(b"two\n".to_vec()).into(),
            added: 1,
            removed: 1,
            executable: false,
        },
    );
    let _ = state.checkpoint_commit_turn(&session);
    let turns = state.checkpoint_turns();
    assert_eq!(turns.len(), 1, "{turns:?}");
    assert_eq!(turns[0].workspace, second.to_string_lossy());
    assert_eq!(turns[0].files[0].path, "a.txt");
}

#[test]
fn committing_from_the_view_commits_every_repository_with_changes() {
    let dir = TestDir::with_prefix("lumen-task", "commit").canonical();
    let (a, b) = (repo(&dir, "a"), repo(&dir, "b"));
    let mut state = state_on(&dir, &a);
    submit_task(&mut state, &a, &b, "ship");
    let (first, second) = (dir.join("a-ship"), dir.join("b-ship"));
    wait_for(&mut state, |s| s.ws.cwd == first);
    assert!(std::fs::write(first.join("x.txt"), "x\n").is_ok());

    state.open_task_group("ship");
    settled(&mut state);
    state.task_run(TaskAction::Commit, None);
    assert!(
        state
            .task_group_view()
            .is_some_and(|view| view.error.is_some()),
        "a commit needs a message"
    );
    state.handle_key(KeyInput::Text("Add x".to_owned()));
    state.task_run(TaskAction::Commit, None);
    settled(&mut state);
    let view = state.task_group_view();
    assert!(
        view.as_ref().is_some_and(|view| {
            view.members[0].commits == 1
                && view.members[0].changes == 0
                && view.members[1].commits == 0
                && view.members.iter().all(|member| member.note.is_some())
        }),
        "{view:?}"
    );
    assert!(git(&first, &["log", "--format=%s", "-1"]).contains("Add x"));
    assert!(git(&second, &["log", "--format=%s", "-1"]).contains("first"));
}

#[test]
fn a_typed_commit_message_stays_with_its_task() {
    let dir = TestDir::with_prefix("lumen-task", "drafts").canonical();
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    for name in ["one", "two"] {
        let group = lumen_workspace::task_group::TaskGroup {
            name: name.to_owned(),
            members: Vec::new(),
            created: 0,
        };
        assert!(lumen_workspace::task_group::begin(&data, &group).is_ok());
    }
    let typed = |state: &State| state.task_group_view().map(|view| view.message.text());
    state.open_task_group("one");
    state.ws.nav.tasks.message.set_text("fix the first");
    state.open_task_group("two");
    assert_eq!(typed(&state).as_deref(), Some(""));
    state.ws.nav.tasks.message.set_text("fix the second");
    state.open_task_group("one");
    assert_eq!(typed(&state).as_deref(), Some("fix the first"));
    state.open_task_group("two");
    assert_eq!(typed(&state).as_deref(), Some("fix the second"));
}
