//! State tests: agents, approvals, events and turn hooks.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use super::support::*;
use crate::agents::*;
use crate::approvals::*;
use crate::*;
use lumen_provider::{ApprovalDecision, ApprovalRequest, ChatEvent};

#[test]
fn approval_gate_blocks_until_decision() {
    let gate = Arc::new(ApprovalGate::new());
    let worker_gate = Arc::clone(&gate);
    let handle = std::thread::spawn(move || {
        worker_gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "run_command".into(),
                detail: "cargo test".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    wait_until(|| gate.pending_count() > 0);
    let pending = gate.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool, "run_command");
    assert!(gate.decide(pending[0].id, ApprovalDecision::Approve));
    assert_eq!(
        handle.join().unwrap_or(ApprovalDecision::Deny),
        ApprovalDecision::Approve
    );
}

#[test]
fn cancelling_agent_denies_only_its_pending_approvals() {
    let (mut state, dir) = fresh_state("agent-approval");
    let gate = Arc::clone(&state.chat.approval.gate);
    let agent_gate = Arc::clone(&gate);
    let agent = std::thread::spawn(move || {
        agent_gate.request(
            Owner::Agent(7),
            ApprovalRequest {
                tool: "run_command".into(),
                detail: "cargo test".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    let main_gate = Arc::clone(&gate);
    let main = std::thread::spawn(move || {
        main_gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "write_file".into(),
                detail: "a.txt".into(),
                preview: None,
                kind: Default::default(),
                always_label: None,
                context: Default::default(),
            },
        )
    });
    assert!(wait_until(|| gate.pending_count() == 2));
    state.fleet.agents.push(running_agent(7));
    assert!(state.cancel_agent(7));
    assert_eq!(
        agent.join().unwrap_or(ApprovalDecision::Approve),
        ApprovalDecision::Deny
    );
    let left = state.pending_approvals();
    assert_eq!(left.len(), 1, "main turn approval must survive: {left:?}");
    assert_eq!(left[0].owner, MAIN_TURN_OWNER);
    state.decide_approval(left[0].id, ApprovalDecision::Approve);
    assert_eq!(
        main.join().unwrap_or(ApprovalDecision::Deny),
        ApprovalDecision::Approve
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn agent_completion_routes_to_originating_session() {
    let dir = fresh_dir("agent-session-route");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let origin = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.new_session();
    let active = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert_ne!(origin, active);
    let (tx, rx) = mpsc::channel::<ChatEvent>();
    let id = 42u32;
    state.fleet.agents.push(AgentRun {
        id,
        role: AgentRole::Worker,
        title: "Background task".into(),
        prompt: "do work".into(),
        status: RunState::Running,
        detail: "Working".into(),
        output: String::new(),
        tokens: 0,
        cost_usd: 0.0,
        elapsed_secs: 0,
        rx: Some(rx),
        cancel: Arc::new(AtomicBool::new(false)),
        started: Instant::now(),
        finished_secs: None,
        writes_in: None,
    });
    state.fleet.bind_chat(id, origin.clone());
    let _ = tx.send(ChatEvent::Done {
        text: "finished".into(),
    });
    state.tick();
    assert!(
        state
            .attention
            .inbox
            .iter()
            .any(|entry| entry.session_id == origin),
        "inbox={:?}",
        state.attention.inbox
    );
    assert!(
        state
            .chats
            .sessions
            .iter()
            .find(|session| session.id == origin)
            .is_some_and(|session| session.unread),
        "origin session should be marked unread"
    );
    assert!(!state.fleet.chat_of(id).is_some());
    let _ = fs::remove_dir_all(&dir);
}

/// What a paired phone's tap leaves in the approvals queue.
fn tap(data_dir: &Path, id: u64, decision: &str) {
    let line = serde_json::json!({
        "decision": decision,
        "id": id,
        "kind": "approval",
        "unix": now_secs(),
    });
    fs::write(data_dir.join("approvals.queue.json"), format!("{line}\n")).unwrap();
}

#[test]
fn a_bot_request_is_listed_shown_to_phones_and_answered_from_there() {
    use crate::attention_list::AttentionOwner;
    let (mut state, dir) = fresh_state("attention-bot");
    let pending = Arc::new(lumen_bots::owner_approval::PendingApprovals::in_data_dir(
        &state.host.data_dir,
    ));
    let hook = pending.hook(
        "attention:1".into(),
        "owner".into(),
        Box::new(|_| true),
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(30),
    );
    let waiter =
        std::thread::spawn(move || hook(ApprovalRequest::tool("run_command", "cargo publish")));
    let mine = AttentionOwner::Bot {
        conversation: "attention:1".into(),
    };
    assert!(wait_until(|| {
        state.poll_companion_approvals();
        state.attention().iter().any(|item| item.owner == mine)
    }));
    let item = state
        .attention()
        .into_iter()
        .find(|item| item.owner == mine)
        .unwrap();
    assert_eq!(item.detail, "cargo publish");
    let shown = fs::read_to_string(state.host.data_dir.join("companion-attention.json")).unwrap();
    assert!(shown.contains(&item.id.to_string()), "{shown}");
    tap(&state.host.data_dir, item.id, "approve");
    assert!(state.poll_companion_approvals());
    // The same tap resent after a reconnect, and a late answer on this computer.
    tap(&state.host.data_dir, item.id, "deny");
    state.poll_companion_approvals();
    assert!(
        !state.answer_attention(item.id, false),
        "the first answer stands"
    );
    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    assert!(
        !state
            .host
            .data_dir
            .join("companion-attention.json")
            .exists()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_first_answer_to_a_card_wins_and_the_ledger_says_where_it_came_from() {
    let (mut state, dir) = fresh_state("attention-first");
    let gate = Arc::clone(&state.chat.approval.gate);
    let asking = Arc::clone(&gate);
    let waiter = std::thread::spawn(move || {
        asking.request(
            MAIN_TURN_OWNER,
            ApprovalRequest::tool("run_command", "cargo build"),
        )
    });
    assert!(wait_until(|| gate.pending_count() == 1));
    let id = state.pending_approvals()[0].id;
    let session = state.active_session_id();
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant(""));
    tap(&state.host.data_dir, id, "approve");
    state.poll_companion_approvals();
    state.decide_approval(id, ApprovalDecision::Deny);
    tap(&state.host.data_dir, id, "deny");
    state.poll_companion_approvals();
    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    let ledger = evidence::ledger_path(&state.host.data_dir, &session);
    let rows = fs::read_to_string(ledger).unwrap();
    let answers: Vec<&str> = rows
        .lines()
        .filter(|line| line.contains("\"kind\":\"approval\""))
        .collect();
    assert_eq!(answers.len(), 1, "{rows}");
    assert!(answers[0].contains("\"allowed\":true"), "{rows}");
    assert!(answers[0].contains("\"by\":\"phone\""), "{rows}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_worker_permission_is_listed_and_denied_through_its_run() {
    use crate::attention_list::AttentionOwner;
    use lumen_orchestration::model::{PermissionStatus, TaskSpec};
    let (mut state, dir) = fresh_state("attention-worker");
    let mut engine = lumen_orchestration::Orchestrator::open(&state.host.data_dir);
    let workspace = TestDir::with_prefix("lumen-attention", "ws");
    let spec = TaskSpec {
        id: "t1".into(),
        title: "Task".into(),
        prompt: "Do it".into(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let run = engine
        .start_with_specs("goal", None, None, vec![spec], workspace.to_path_buf())
        .unwrap()
        .meta
        .id;
    let request = engine
        .request_permission(&run, "t1", "rm -rf build", "clean")
        .unwrap();
    state.poll_companion_approvals();
    let item = state
        .attention()
        .into_iter()
        .find(|item| {
            item.owner
                == AttentionOwner::Worker {
                    run: run.clone(),
                    task: "t1".into(),
                }
        })
        .expect("listed");
    assert!(state.answer_attention(item.id, false));
    assert_eq!(
        engine.permission(&run, &request.id).unwrap().status,
        PermissionStatus::Denied
    );
    assert!(state.attention().is_empty());
    assert!(!state.answer_attention(item.id, true), "it no longer waits");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_spawned_agent_follows_the_saved_command_rules() {
    let (mut state, dir) = fresh_state("agent-saved-rules");
    let workspace = TestDir::with_prefix("lumen-agent-rules", "ws");
    state.ws.cwd = lumen_common::paths::canonicalize(&workspace).unwrap();
    state.chat.approval_mode = ApprovalMode::Ask;
    // The user once chose "always allow" for this command in this project.
    let remember = lumen_provider::approval_rules::wrap(
        Arc::new(|_| ApprovalDecision::ApproveAlways),
        state.host.data_dir.clone(),
        &state.ws.cwd,
        "Always allow".into(),
    );
    remember(ApprovalRequest::tool(
        "run_command",
        "run_command echo remembered",
    ));
    let (answered, answers) = mpsc::channel();
    let answered = std::sync::Mutex::new(answered);
    assert!(state.add_fake_model("fake", "rules", move |request, _| {
        let ask = request.approval.clone().expect("approval hook");
        let decision = ask(ApprovalRequest::tool(
            "run_command",
            "run_command echo remembered",
        ));
        let _ = answered.lock().unwrap().send(decision);
    }));
    state.models.provider = "fake".into();
    state.models.model = "rules".into();
    let id = state
        .spawn_agent(AgentRole::Worker, "run it")
        .expect("agent");
    let decision = answers.recv_timeout(Duration::from_secs(20));
    state.cancel_agent(id);
    assert_eq!(decision.ok(), Some(ApprovalDecision::Approve));
    assert!(state.pending_approvals().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

/// A path of the project named in full is no write outside it: "always" is offered, and the
/// saved rule answers the next time.
#[cfg(unix)]
#[test]
fn a_rule_for_a_path_in_the_project_is_offered_and_kept() {
    let (mut state, _dir) = fresh_state("rule-in-project");
    // A folder that exists and is no temporary one, where every path counts as harmless.
    let cwd = Path::new(env!("CARGO_MANIFEST_DIR"));
    let inside = format!("cp a {}/b", cwd.display());
    state.ws.cwd = cwd.to_path_buf();
    let ask = |state: &mut State, command: &str| {
        let hook = state.approval_hook(MAIN_TURN_OWNER);
        let hook = state
            .with_saved_rules(hook, "opengateway", cwd)
            .expect("hook");
        let detail = format!("run_command {command}");
        let turn = std::thread::spawn(move || {
            let mut request = ApprovalRequest::tool("run_command", &detail);
            request.always_label = Some("Always".into());
            hook(request)
        });
        let gate = Arc::clone(&state.chat.approval.gate);
        wait_until(|| turn.is_finished() || gate.pending_count() == 1);
        let offered = gate.pending().first().map(|card| {
            let offered = gate.extra(card.id).always_label.is_some();
            state.decide_approval(card.id, ApprovalDecision::ApproveAlways);
            offered
        });
        turn.join().expect("the answer");
        offered
    };
    assert_eq!(ask(&mut state, &inside), Some(true));
    assert_eq!(ask(&mut state, &inside), None, "the rule answers");
    for _ in 0..2 {
        assert_eq!(ask(&mut state, "cp a /work/other/b"), Some(false));
    }
}

/// A card asked with `cargo build`, with its thread.
fn ask_build(state: &State) -> (u64, std::thread::JoinHandle<ApprovalDecision>) {
    let gate = Arc::clone(&state.chat.approval.gate);
    let asking = Arc::clone(&gate);
    let waiter = std::thread::spawn(move || {
        asking.request(
            MAIN_TURN_OWNER,
            ApprovalRequest::tool("run_command", "cargo build"),
        )
    });
    assert!(wait_until(|| gate.pending_count() == 1));
    (gate.pending()[0].id, waiter)
}

#[test]
fn a_queued_phone_answer_beats_a_later_one_on_this_computer() {
    let (mut state, dir) = fresh_state("attention-overtaken");
    let (id, waiter) = ask_build(&state);
    // What the server leaves when it takes a phone's tap that the desktop has not read yet.
    assert!(
        lumen_companion::pwa::claim_approval(&state.host.data_dir, id, false, "phone").is_none()
    );
    state.decide_approval(id, ApprovalDecision::Approve);
    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    let answer = lumen_companion::pwa::approval_answer(&state.host.data_dir, id).expect("answer");
    assert!(!answer.allowed && answer.by == "phone", "{answer:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_card_nobody_answers_is_denied_and_the_ledger_says_it_ran_out() {
    let (mut state, dir) = fresh_state("attention-timeout");
    state
        .chat
        .approval
        .gate
        .limit
        .set(Duration::from_millis(400))
        .expect("limit");
    let session = state.active_session_id();
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant(""));
    // Sets where phones are told the outcome.
    let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
    let waiter =
        std::thread::spawn(move || hook(ApprovalRequest::tool("run_command", "cargo build")));
    let gate = Arc::clone(&state.chat.approval.gate);
    assert!(wait_until(|| gate.pending_count() == 1));
    let id = gate.pending()[0].id;
    state.poll_companion_approvals();
    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    state.poll_companion_approvals();
    state.poll_companion_approvals();
    let rows =
        fs::read_to_string(evidence::ledger_path(&state.host.data_dir, &session)).expect("ledger");
    let answers: Vec<&str> = rows
        .lines()
        .filter(|line| line.contains("\"kind\":\"approval\""))
        .collect();
    assert_eq!(answers.len(), 1, "{rows}");
    assert!(answers[0].contains("\"allowed\":false"), "{rows}");
    assert!(answers[0].contains("\"by\":\"timeout\""), "{rows}");
    let answer = lumen_companion::pwa::approval_answer(&state.host.data_dir, id).expect("answer");
    assert!(!answer.allowed && answer.by == "timeout", "{answer:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_waiting_bot_and_worker_are_pushed_to_phones_once_without_what_they_ask() {
    use crate::attention_list::{AttentionOwner, push_text};
    use lumen_orchestration::model::TaskSpec;
    let (mut state, dir) = fresh_state("attention-push");
    state.attention.notifications = true;
    let pending = Arc::new(lumen_bots::owner_approval::PendingApprovals::in_data_dir(
        &state.host.data_dir,
    ));
    let cancel = Arc::new(AtomicBool::new(false));
    let hook = pending.hook(
        "push:4471".into(),
        "owner".into(),
        Box::new(|_| true),
        Arc::clone(&cancel),
        Duration::from_secs(30),
    );
    let waiter = std::thread::spawn(move || {
        hook(ApprovalRequest::tool(
            "run_command",
            "deploy --token hunter2",
        ))
    });
    let mut engine = lumen_orchestration::Orchestrator::open(&state.host.data_dir);
    let workspace = TestDir::with_prefix("lumen-attention", "push-ws");
    let spec = TaskSpec {
        id: "t1".into(),
        title: "Task".into(),
        prompt: "Do it".into(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    };
    let run = engine
        .start_with_specs("goal", None, None, vec![spec], workspace.to_path_buf())
        .expect("run")
        .meta
        .id;
    engine
        .request_permission(&run, "t1", "cat secrets.env", "read")
        .expect("request");
    let mine = |item: &attention_list::AttentionItem| match &item.owner {
        AttentionOwner::Bot { conversation } => conversation == "push:4471",
        AttentionOwner::Worker { run: of, .. } => *of == run,
        _ => false,
    };
    assert!(wait_until(|| {
        state.poll_companion_approvals();
        state.attention().iter().filter(|item| mine(item)).count() == 2
    }));
    let before = state.sent_phone_notices().len();
    assert!(before >= 2, "{:?}", state.sent_phone_notices());
    state.poll_companion_approvals();
    assert_eq!(state.sent_phone_notices().len(), before, "told once");
    for item in state.attention().into_iter().filter(|item| mine(item)) {
        let (title, body) = push_text(&item.owner).expect("words");
        assert!(state.sent_phone_notices().contains(&(title.clone(), None)));
        for secret in [item.detail.as_str(), "4471", "hunter2", "secrets.env"] {
            assert!(!title.contains(secret) && !body.contains(secret), "{body}");
        }
    }
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    let _ = fs::remove_dir_all(&dir);
}
