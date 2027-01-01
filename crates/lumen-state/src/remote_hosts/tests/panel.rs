//! The remote host dialog, kept shells, host questions and model choice over the fake `ssh`.

use lumen_input::KeyInput;
use lumen_provider::Effort;

use super::*;
use crate::PickerKind;
use crate::remote_hosts::RemoteTab;

/// A connected host; the fake, its state and the folder kept alive.
fn connected(label: &str) -> (Fake, State) {
    let fake = Fake::new(label);
    let ws = fake.dir.join("local");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    (fake, state)
}

fn sent(fake: &Fake) -> String {
    std::fs::read_to_string(fake.dir.join("ops.log")).unwrap_or_default()
}

/// Wait for a process of its own (a pty or a detached thread) to have logged `text`.
fn logged(fake: &Fake, text: &str, count: usize) -> bool {
    let deadline = Instant::now() + lumen_common::testutil::CEILING;
    while fake.calls().matches(text).count() < count && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    fake.calls().matches(text).count() >= count
}

fn panel(state: &State) -> &RemotePanel {
    state.remote_panel().expect("dialog")
}

#[test]
fn files_and_text_are_searched_on_the_host_and_opened() {
    let (fake, mut state) = connected("search");
    state.new_session();
    state.remote_panel_open(0, RemoteTab::Files);
    assert!(state.modal_open());
    state.remote_panel_set_query("main");
    state.remote_panel_search();
    settle(&mut state);
    assert_eq!(panel(&state).found[0].path, "src/main.rs");
    state.remote_panel_select(RemoteTab::Text);
    settle(&mut state);
    assert_eq!(panel(&state).found[0].line, 1);
    assert!(panel(&state).truncated);
    state.remote_panel_open_found(0);
    assert!(state.remote_panel().is_none());
    settle(&mut state);
    state.settle_for_snapshot(lumen_common::testutil::CEILING);
    let path = state.inspector().viewer.expect("viewer").path.clone();
    assert!(state.remote_file_label(&path).is_some(), "{path}");
    assert!(sent(&fake).contains("\"op\":\"search_text\""));
}

#[test]
fn source_control_runs_on_the_host_and_reads_it_again() {
    let (fake, mut state) = connected("scm");
    state.remote_panel_open(0, RemoteTab::Changes);
    settle(&mut state);
    let repo = panel(&state).repo.clone().expect("repo");
    assert_eq!(repo.current, "main");
    assert!(repo.files[0].unstaged() && !repo.files[0].staged());
    state.remote_panel_stage(Some(0), false);
    settle(&mut state);
    state.remote_panel_set_message("round once");
    state.remote_panel_commit();
    settle(&mut state);
    assert!(panel(&state).message.is_empty());
    assert!(
        panel(&state)
            .note
            .as_deref()
            .is_some_and(|note| note.contains("abc1234")),
        "{:?}",
        panel(&state).note
    );
    state.remote_panel_switch("feature/x", false);
    settle(&mut state);
    let log = sent(&fake);
    for op in ["git_stage", "git_commit", "git_switch"] {
        assert!(log.contains(&format!("\"op\":\"{op}\"")), "{log}");
    }
    assert!(log.contains("\"paths\":[\"src/main.rs\"]"), "{log}");

    // Escape closes the dialog.
    state.handle_key(KeyInput::Escape);
    assert!(state.remote_panel().is_none());
}

#[test]
fn a_worktree_is_created_and_opened_on_the_host() {
    let (fake, mut state) = connected("worktree");
    state.remote_panel_open(0, RemoteTab::Worktrees);
    settle(&mut state);
    assert_eq!(panel(&state).worktrees.as_ref().map(Vec::len), Some(1));
    state.remote_panel_set_branch("fix");
    state.remote_panel_create_worktree();
    settle(&mut state);
    settle(&mut state);
    let other = fake.dir.join("other").to_string_lossy().into_owned();
    assert_eq!(panel(&state).workspace, other);
    assert_eq!(
        state
            .remote_session(0)
            .expect("session")
            .workspace
            .as_deref(),
        Some(other.as_str())
    );
}

#[test]
fn a_remote_chat_picks_a_model_of_its_host() {
    let (fake, mut state) = connected("model");
    state.remote_new_chat(0);
    state.set_picker(PickerKind::Models);
    assert_eq!(panel(&state).tab, RemoteTab::Model, "not the local list");
    settle(&mut state);
    state.remote_panel_pick_model(Some(0));
    state.remote_panel_pick_effort(Effort::High);
    assert!(
        state.model_label().contains("Opus"),
        "{}",
        state.model_label()
    );
    state.remote_panel_close();
    assert!(state.send_prompt_text("hello"));
    finish_turn(&mut state);
    let log = sent(&fake);
    assert!(
        log.contains("\"model\":{\"id\":\"opus\",\"provider\":\"claude-cli\"}")
            || log.contains("\"model\":{\"provider\":\"claude-cli\",\"id\":\"opus\"}"),
        "{log}"
    );
    assert!(log.contains("\"effort\":\"High\""), "{log}");
}

/// The host is sent the word main sent for the pair, and nothing wider for one that shares a
/// value with a stricter pair.
#[test]
fn a_host_is_sent_the_mode_of_every_old_pair() {
    use crate::{ApprovalMode, Permission};
    use lumen_provider::HarnessMode;
    let (fake, mut state) = connected("modes");
    state.remote_new_chat(0);
    for (mode, approval, word) in [
        (HarnessMode::Plan, ApprovalMode::Auto, "plan"),
        (HarnessMode::Plan, ApprovalMode::Ask, "plan"),
        (HarnessMode::Plan, ApprovalMode::Deny, "plan"),
        (HarnessMode::Build, ApprovalMode::Auto, "build"),
        (HarnessMode::Build, ApprovalMode::Ask, "build"),
        (HarnessMode::Build, ApprovalMode::Deny, "build"),
        (HarnessMode::AcceptEdits, ApprovalMode::Auto, "build"),
        (HarnessMode::AcceptEdits, ApprovalMode::Ask, "accept-edits"),
        (HarnessMode::AcceptEdits, ApprovalMode::Deny, "build"),
        (HarnessMode::Full, ApprovalMode::Auto, "full"),
        (HarnessMode::Full, ApprovalMode::Ask, "full"),
        (HarnessMode::Full, ApprovalMode::Deny, "build"),
    ] {
        state.select_permission(Permission::from_old(mode, approval));
        assert!(state.send_prompt_text("say hello"));
        finish_turn(&mut state);
        let log = sent(&fake);
        let last = log
            .lines()
            .rfind(|line| line.contains(r#""op":"prompt""#))
            .expect("a prompt");
        assert!(
            last.contains(&format!(r#""mode":"{word}""#)),
            "{mode:?} {approval:?}: {last}"
        );
    }
}

#[test]
fn a_host_question_shows_a_card_and_the_typed_answer_is_sent() {
    let (fake, mut state) = connected("question");
    // Questions reach the user even when tools run without asking.
    state.select_permission(crate::Permission::Auto);
    state.remote_new_chat(0);
    assert!(state.send_prompt_text("ask me"));
    lumen_common::testutil::wait_for("the question", || {
        state.tick();
        !state.pending_approvals().is_empty()
    });
    let id = state.pending_approvals()[0].id;
    assert_eq!(state.approval_questions(id)[0].question, "Which database?");
    assert!(state.answer_pending_with_draft("Postgres"));
    finish_turn(&mut state);
    let log = sent(&fake);
    assert!(log.contains("\"answers\""), "{log}");
    assert!(log.contains("Postgres"), "{log}");
}

#[test]
fn remote_shells_are_kept_by_the_host_and_closed_with_their_tab() {
    let (fake, mut state) = connected("shells");
    state.settings_remote_terminal(0);
    let first = state
        .terminal_remote()
        .and_then(|r| r.session)
        .expect("session");
    assert!(
        logged(&fake, &format!("new-session -A -s {first}"), 1),
        "{}",
        fake.calls()
    );
    // Restart joins the same shell on the host.
    state.terminal_restart();
    assert_eq!(
        state.terminal_remote().and_then(|r| r.session),
        Some(first.clone())
    );
    // The tab goes away without the user closing it, as when the app quits.
    if let Some(mut session) = state.terms.term.session.take() {
        session.kill();
    }
    state.terms.term.remote = None;
    state.settings_remote_terminal(0);
    assert_eq!(
        state.terminal_remote().and_then(|r| r.session),
        Some(first.clone()),
        "with no tab showing it, a new terminal joins the shell left running"
    );
    state.end_remote_shells(state.terminal_remote().into_iter().collect());
    assert!(
        logged(&fake, &format!("kill-session -t ={first}"), 1),
        "{}",
        fake.calls()
    );
}

#[test]
fn the_connection_test_reports_what_the_host_lacks() {
    let (fake, mut state) = connected("setup");
    state.remote_panel_open(0, RemoteTab::Setup);
    settle(&mut state);
    let setup = panel(&state).setup.clone().expect("report");
    assert!(setup.reachable && setup.answers && setup.tmux && setup.git);
    assert_eq!(setup.version, "0.1.0-test");

    std::fs::write(fake.dir.join("no_lumen"), "1").expect("marker");
    state.remote_test_connection();
    settle(&mut state);
    let setup = panel(&state).setup.clone().expect("report");
    assert!(
        setup.reachable && !setup.answers && setup.lumen.is_none(),
        "{setup:?}"
    );

    state.remote_install_lumen(0);
    assert!(state.remote_panel().is_none());
    assert!(state.terminal_remote().is_some());
    assert!(logged(&fake, "releases/download", 1), "{}", fake.calls());
}
