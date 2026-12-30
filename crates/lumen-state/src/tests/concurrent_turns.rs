//! Chats run their turns side by side: each owns its stream, approvals, checkpoint and stop.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_provider::{ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent};

use super::support::*;
use crate::agents::AgentRole;
use crate::approvals::ApprovalMode;
use crate::forge_pages::PrTab;
use crate::turn_machine::MAX_CONCURRENT_TURNS;
use crate::workspaces::AgentMarkState;
use crate::*;

/// Prompts the model may finish.
type Gates = Arc<Mutex<HashSet<String>>>;

/// A model that streams `<prompt>:`, asks for approval when the prompt starts with `ask`, then
/// holds the turn open until the test releases the prompt or the turn is cancelled.
fn with_model(state: &mut State) -> Gates {
    let gates = Gates::default();
    let released = Arc::clone(&gates);
    assert!(
        state.add_fake_model("fake", "fake-model", move |request, emit| {
            let prompt = request
                .messages
                .last()
                .map(|message| message.content.clone())
                .unwrap_or_default();
            emit(ChatEvent::Delta(format!("{prompt}:")));
            if prompt.starts_with("ask") || prompt.starts_with("plan") {
                let decision = request.approval.as_ref().map(|hook| {
                    hook(ApprovalRequest {
                        tool: "run_command".into(),
                        detail: prompt.clone(),
                        preview: None,
                        kind: if prompt.starts_with("plan") {
                            ApprovalKind::PlanReview {
                                markdown: prompt.clone(),
                            }
                        } else {
                            Default::default()
                        },
                        always_label: None,
                        context: Default::default(),
                    })
                });
                let answer = match decision {
                    Some(ApprovalDecision::Approve) => "yes",
                    _ => "no",
                };
                emit(ChatEvent::Delta(answer.into()));
            }
            while !request.cancel.load(Ordering::SeqCst)
                && !released.lock().is_ok_and(|set| set.contains(&prompt))
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            if let Some(status) = prompt.strip_prefix("fail ") {
                emit(ChatEvent::ResponseHeaders(
                    lumen_provider::ResponseHeaders {
                        retry_after_secs: Some(0),
                        ..Default::default()
                    },
                ));
                emit(ChatEvent::Error(format!("HTTP {status}: refused").into()));
                return;
            }
            emit(ChatEvent::Done {
                text: String::new(),
            });
        })
    );
    state.models.provider = "fake".into();
    state.models.model = "fake-model".into();
    gates
}

fn release(gates: &Gates, prompt: &str) {
    if let Ok(mut set) = gates.lock() {
        set.insert(prompt.to_owned());
    }
}

fn folder(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(&path).expect("folder");
    path
}

/// A new chat in `dir`/`name` that sends `prompt`; returns its id.
fn chat_in(state: &mut State, dir: &Path, name: &str, prompt: &str) -> String {
    state.set_workspace(&folder(dir, name));
    state.new_session();
    let id = state.active_session_id();
    state.composer.draft = prompt.into();
    state.submit();
    id
}

fn reply(state: &State, id: &str) -> String {
    state
        .chats
        .sessions
        .iter()
        .find(|session| session.id == id)
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default()
}

fn show(state: &mut State, id: &str) {
    let index = state.chats.session_position(id).expect("session");
    state.select_session(index);
}

#[test]
fn two_chats_stream_at_once_and_each_reply_gets_its_own_text() {
    let (mut state, dir) = fresh_state("turns-stream");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "alpha");
    let b = chat_in(&mut state, &dir, "b", "beta");
    wait_for(&mut state, |s| {
        reply(s, &a) == "alpha:" && reply(s, &b) == "beta:"
    });
    assert!(state.chat.turn.busy_in(&a) && state.chat.turn.busy_in(&b));
    release(&gates, "beta");
    wait_for(&mut state, |s| !s.chat.turn.busy_in(&b));
    assert!(
        state.chat.turn.busy_in(&a),
        "one ending leaves the other running"
    );
    release(&gates, "alpha");
    wait_for(&mut state, |s| !s.busy());
    assert_eq!(reply(&state, &a), "alpha:");
    assert_eq!(reply(&state, &b), "beta:");
}

#[test]
fn one_writer_per_folder_and_the_cap_queue_with_a_reason() {
    let (mut state, dir) = fresh_state("turns-limits");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "shared", "first");
    let title = state.chats.chat_title(&a).expect("title").to_owned();
    let b = chat_in(&mut state, &dir, "shared", "second");
    assert!(!state.chat.turn.busy_in(&b));
    assert_eq!(state.chat_queued_count(), 1);
    assert!(state.status.contains(&title), "{:?}", state.status);
    for n in 1..MAX_CONCURRENT_TURNS {
        chat_in(&mut state, &dir, &format!("own-{n}"), &format!("own {n}"));
    }
    assert_eq!(state.chat.turn.running().count(), MAX_CONCURRENT_TURNS);
    let last = chat_in(&mut state, &dir, "extra", "over the cap");
    assert!(!state.chat.turn.busy_in(&last));
    let cards = state.chat_queue_cards();
    assert!(cards.iter().all(|card| card.waiting.is_some()), "{cards:?}");
    release(&gates, "first");
    wait_for(&mut state, |s| s.chat.turn.busy_in(&b));
    release(&gates, "second");
    wait_for(&mut state, |s| s.chat.turn.busy_in(&last));
}

#[test]
fn approvals_belong_to_their_turn_and_the_chat_on_screen_answers_its_own() {
    let (mut state, dir) = fresh_state("turns-approvals");
    state.set_approval_mode(ApprovalMode::Ask);
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "ask a");
    let b = chat_in(&mut state, &dir, "b", "ask b");
    wait_for(&mut state, |s| s.pending_approvals().len() == 2);
    for id in [&a, &b] {
        let index = state.chats.session_position(id).expect("session");
        assert_eq!(state.session_state(index), Some(AgentMarkState::Waiting));
    }
    // The second asked later, but its chat is the one on screen.
    assert_eq!(state.pending_approvals()[0].detail, "ask b");
    show(&mut state, &a);
    assert_eq!(state.pending_approvals()[0].detail, "ask a");
    state.decide_pending_approval(true);
    wait_for(&mut state, |s| reply(s, &a) == "ask a:yes");
    assert_eq!(reply(&state, &b), "ask b:");
    assert_eq!(state.pending_approvals().len(), 1);
    release(&gates, "ask a");
    wait_for(&mut state, |s| !s.chat.turn.busy_in(&a));
    assert_eq!(state.pending_approvals().len(), 1, "b still asks");
}

#[test]
fn stop_and_send_now_touch_only_their_own_chat() {
    let (mut state, dir) = fresh_state("turns-stop");
    state.set_approval_mode(ApprovalMode::Ask);
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "shared", "ask a");
    wait_for(&mut state, |s| s.pending_approvals().len() == 1);

    // Cmd+Enter in a second chat of the same folder waits instead of killing the first.
    state.new_session();
    let b = state.active_session_id();
    state.composer.draft = "urgent".into();
    assert!(state.steer_composer_draft());
    assert!(state.chat.turn.busy_in(&a));
    assert_eq!(state.chat_queued_count(), 1);
    assert!(state.send_queued_now(0));
    state.stop();
    assert!(state.chat.turn.busy_in(&a));
    assert_eq!(state.pending_approvals().len(), 1);

    let c = chat_in(&mut state, &dir, "other", "gamma");
    wait_for(&mut state, |s| reply(s, &c) == "gamma:");
    state.stop();
    assert!(!state.chat.turn.busy_in(&c) && state.chat.turn.busy_in(&a));
    assert_eq!(state.pending_approvals().len(), 1);
    assert!(reply(&state, &c).ends_with("_Stopped_"));

    show(&mut state, &a);
    state.stop();
    assert!(!state.chat.turn.busy_in(&a));
    assert!(state.pending_approvals().is_empty());
    let _ = (b, gates);
}

#[test]
fn a_typed_answer_goes_to_the_question_on_screen_not_the_oldest_one() {
    let (mut state, dir) = fresh_state("turns-typed-answer");
    state.set_approval_mode(ApprovalMode::Ask);
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "plan a");
    wait_for(&mut state, |s| s.pending_approvals().len() == 1);
    let b = chat_in(&mut state, &dir, "b", "plan b");
    wait_for(&mut state, |s| s.pending_approvals().len() == 2);
    assert!(
        state.chat.turn.busy_in(&b),
        "the prompt typed in b did not answer a"
    );
    state.composer.draft = "smaller steps".into();
    assert!(state.answer_pending_with_draft("smaller steps"));
    let left = state.pending_approvals();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].detail, "plan a");
    state.new_session();
    assert!(!state.answer_pending_with_draft("unrelated"));
    assert_eq!(state.pending_approvals().len(), 1);
    release(&gates, "plan a");
    release(&gates, "plan b");
    let _ = a;
}

#[test]
fn a_request_from_a_turn_that_no_longer_runs_is_denied() {
    let (mut state, _dir) = fresh_state("turns-orphan");
    let gate = Arc::clone(&state.chat.approval.gate);
    let asked = std::thread::spawn(move || {
        gate.request(
            approvals::Owner::Turn(99),
            ApprovalRequest {
                tool: "run_command".into(),
                detail: "late".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    wait_for(&mut state, |_| asked.is_finished());
    assert!(matches!(asked.join(), Ok(ApprovalDecision::Deny)));
}

#[test]
fn each_turn_checkpoints_its_own_files() {
    let (mut state, dir) = fresh_state("turns-checkpoints");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "alpha");
    let b = chat_in(&mut state, &dir, "b", "beta");
    let change = |path: &str| lumen_provider::FileChange {
        path: path.into(),
        before: None.into(),
        after: Some(b"new\n".to_vec()).into(),
        added: 1,
        removed: 0,
        executable: false,
    };
    state.checkpoint_record_change(&a, change("a.txt"));
    state.checkpoint_record_change(&b, change("b.txt"));
    release(&gates, "alpha");
    release(&gates, "beta");
    wait_for(&mut state, |s| !s.busy());
    for (id, path) in [(&a, "a.txt"), (&b, "b.txt")] {
        let turn = state.turn_checkpoint(id, 1).expect("checkpoint");
        let paths: Vec<&str> = turn.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, [path]);
    }
}

#[test]
fn a_restart_restores_every_interrupted_chat() {
    let (mut state, dir) = fresh_state("turns-restart");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "alpha");
    let b = chat_in(&mut state, &dir, "b", "beta");
    wait_for(&mut state, |s| {
        reply(s, &a) == "alpha:" && reply(s, &b) == "beta:"
    });
    state.interrupt_turn_for_exit();
    assert!(!state.busy());
    drop(state);
    let mut reopened = State::new_with_data_dir(dir.join("data"));
    for (id, partial) in [(&a, "alpha:"), (&b, "beta:")] {
        show(&mut reopened, id);
        let text = reply(&reopened, id);
        assert!(text.starts_with(partial), "{text}");
        assert!(reopened.can_retry_last_turn(), "{text}");
    }
    let _ = gates;
}

#[test]
fn a_failed_checks_notice_opens_that_requests_checks_tab_with_a_fix_action() {
    let (mut state, dir) = fresh_state("turns-checks-notice");
    let repo = folder(&dir, "repo");
    let target = pr_notice::pr_target(&repo.to_string_lossy(), 7, true);
    state.record_job_at(&target, &repo, "Checks failed on PR #7", "repo · topic");
    let id = state.toasts()[0].id;
    assert!(state.toast_offers_fix(id));
    assert!(state.open_toast(id));
    assert_eq!(state.forge.pr.selector, "7");
    assert_eq!(state.forge.pr.tab, PrTab::Checks);
}

#[test]
fn a_chat_without_a_request_never_answers_another_chats() {
    let (mut state, dir) = fresh_state("turns-foreign-approval");
    state.set_approval_mode(ApprovalMode::Ask);
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "ask a");
    wait_for(&mut state, |s| s.pending_approvals().len() == 1);
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    assert!(!state.agent_card_key(&lumen_input::KeyInput::Enter));
    state.decide_pending_approval(true);
    assert_eq!(state.pending_approvals().len(), 1, "a still asks");
    show(&mut state, &a);
    assert!(state.chat.turn.busy_in(&a));
    state.decide_pending_approval(true);
    wait_for(&mut state, |s| reply(s, &a) == "ask a:yes");
    release(&gates, "ask a");
}

#[test]
fn a_writing_subagent_owns_its_folder() {
    let (mut state, dir) = fresh_state("turns-agent-writer");
    let gates = with_model(&mut state);
    state.set_workspace(&folder(&dir, "shared"));
    state.new_session();
    assert!(state.spawn_agent(AgentRole::Worker, "worker job").is_some());
    let b = chat_in(&mut state, &dir, "shared", "second");
    assert!(!state.chat.turn.busy_in(&b));
    assert_eq!(state.chat_queued_count(), 1);
    assert!(
        state.spawn_agent(AgentRole::Worker, "rival job").is_none(),
        "one writer per folder"
    );
    assert!(state.spawn_agent(AgentRole::Scout, "look").is_some());
    release(&gates, "worker job");
    wait_for(&mut state, |s| s.chat.turn.busy_in(&b));
    release(&gates, "look");
    release(&gates, "second");
}

#[test]
fn stop_cancels_only_the_subagents_of_its_chat() {
    let (mut state, dir) = fresh_state("turns-agent-stop");
    let gates = with_model(&mut state);
    state.set_workspace(&folder(&dir, "a"));
    state.new_session();
    let a = state.active_session_id();
    let first = state.spawn_agent(AgentRole::Worker, "job a").expect("a");
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    let second = state.spawn_agent(AgentRole::Worker, "job b").expect("b");
    show(&mut state, &a);
    state.stop();
    let running = |state: &State, id: u32| {
        state
            .fleet
            .agents
            .iter()
            .any(|run| run.id == id && run.status.is_active())
    };
    assert!(!running(&state, first));
    assert!(running(&state, second));
    release(&gates, "job b");
}

#[test]
fn commit_drafting_does_not_wait_for_another_chat() {
    let (mut state, dir) = fresh_state("turns-commit-ai");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "a", "alpha");
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    state.scm_ai_commit();
    let notice = state.scm.notice.as_ref().map(|notice| notice.text.clone());
    assert_eq!(
        notice,
        Some(lumen_i18n::tr("state.msg.reading_staged_changes"))
    );
    release(&gates, "alpha");
}

#[test]
fn a_limit_continues_in_the_chat_that_hit_it() {
    let (mut state, dir) = fresh_state("turns-limit");
    state.set_continue_after_limit(true);
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "fail 429");
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    let b = state.active_session_id();
    release(&gates, "fail 429");
    wait_for(&mut state, |s| {
        !s.chat.turn.busy_in(&b) && s.chat.turn.busy_in(&a) && reply(s, &a).ends_with(':')
    });
    assert_eq!(state.active_session_id(), b);
    assert!(state.usage_limit().is_none());
    assert!(reply(&state, &b).is_empty(), "nothing was sent to b");
}

#[test]
fn a_failed_turn_names_the_provider_that_ran_it() {
    let (mut state, dir) = fresh_state("turns-failure-name");
    let gates = with_model(&mut state);
    assert!(state.add_fake_model("other", "other-model", |_, _| {}));
    let a = chat_in(&mut state, &dir, "a", "fail 401");
    state.models.provider = "other".into();
    state.models.model = "other-model".into();
    release(&gates, "fail 401");
    wait_for(&mut state, |s| !s.chat.turn.busy_in(&a));
    let text = reply(&state, &a);
    assert!(text.contains("fake") && !text.contains("other"), "{text}");
}

#[test]
fn words_said_before_the_first_call_are_marked_as_its_introduction() {
    let (mut state, dir) = fresh_state("turns-intro");
    assert!(state.add_fake_model("fake", "fake-model", move |_, emit| {
        emit(ChatEvent::Delta("I will write it. ".into()));
        emit(ChatEvent::Tool(lumen_provider::ToolActivity {
            id: "c1".into(),
            parent: String::new(),
            name: "write_file".into(),
            detail: "a.txt".into(),
            status: lumen_core::session::ToolStatus::Done,
            result: String::new(),
        }));
        emit(ChatEvent::Delta("Done.".into()));
        emit(ChatEvent::Done {
            text: String::new(),
        });
    }));
    state.models.provider = "fake".into();
    state.models.model = "fake-model".into();
    let a = chat_in(&mut state, &dir, "a", "go");
    wait_for(&mut state, |s| !s.chat.turn.busy_in(&a));
    let msg = state
        .chats
        .sessions
        .iter()
        .find(|session| session.id == a)
        .and_then(|session| session.messages.last())
        .expect("reply");
    let intro = msg.lead.and_then(|lead| msg.text.get(..lead));
    assert_eq!(intro, Some("I will write it. "));
}
