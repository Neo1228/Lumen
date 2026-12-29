//! Two Lumen processes on one data folder (two windows, or a window and a CLI command or SSH
//! host) are a normal case: approvals, attention and the evidence ledger must hold up.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use lumen_common::testutil::{TestDir, wait_for};
use lumen_companion::cli_queue::{CliRequest, enqueue};
use lumen_core::timeutil::now_secs;
use lumen_orchestration::model::{PermissionStatus, TaskSpec};
use lumen_orchestration::{Orchestrator, Store};
use lumen_provider::{ApprovalDecision, ApprovalRequest};

use crate::State;
use crate::approvals::MAIN_TURN_OWNER;
use crate::evidence::{ledger_path, read_records};
use crate::model::Msg;

/// One data folder and as many processes on it as a test opens.
struct Shared(TestDir);

impl Shared {
    fn new(name: &str) -> Self {
        Self(TestDir::with_prefix("lumen-two-windows", name))
    }

    fn process(&self) -> State {
        State::new_with_data_dir(self.0.to_path_buf())
    }
}

/// Give the chat on screen a reply: only a chat with messages can be brought back.
fn answer(state: &mut State) {
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant("done"));
}

/// A chat with one record in its ledger.
fn recorded_chat(state: &mut State) -> (String, std::path::PathBuf) {
    answer(state);
    let session = state.active_session_id();
    state.evidence_approval(&session, "run_command", "ls", true);
    let path = ledger_path(&state.host.data_dir, &session);
    assert_eq!(read_records(&path).len(), 1);
    (session, path)
}

#[test]
fn a_second_process_keeps_the_evidence_of_a_delete_that_can_be_undone() {
    let shared = Shared::new("undo");
    let mut window = shared.process();
    let (_session, path) = recorded_chat(&mut window);
    window.delete_session_now(window.active_index(), false);
    assert!(!path.exists());

    let _command = shared.process();

    assert!(window.undo_session_delete());
    assert_eq!(read_records(&path).len(), 1, "the ledger came back");
}

#[test]
fn a_delete_in_another_window_keeps_this_ones_evidence() {
    let shared = Shared::new("two-deletes");
    let mut window = shared.process();
    let (_session, path) = recorded_chat(&mut window);
    let mut other = shared.process();
    window.delete_session_now(window.active_index(), false);

    answer(&mut other);
    other.delete_session_now(other.active_index(), false);

    assert!(window.undo_session_delete());
    assert_eq!(read_records(&path).len(), 1);
}

#[test]
fn an_abandoned_delete_loses_its_evidence_once_the_undo_window_has_passed() {
    let shared = Shared::new("abandoned");
    let mut window = shared.process();
    let (_session, path) = recorded_chat(&mut window);
    window.delete_session_now(window.active_index(), false);
    drop(window);
    let marker = path.with_extension("undoable");
    fs::File::options()
        .write(true)
        .open(&marker)
        .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(60)))
        .expect("age the delete");

    let _next = shared.process();

    assert!(!path.with_extension("deleted").exists() && !marker.exists());
}

/// What a paired phone's tap leaves in the approvals queue.
fn tap(data_dir: &Path, id: u64, decision: &str) {
    let line = serde_json::json!({
        "decision": decision, "id": id, "kind": "approval", "unix": now_secs(),
    });
    fs::write(data_dir.join("approvals.queue.json"), format!("{line}\n")).expect("queue");
}

/// A card of `state` waiting on `cargo build`, with the thread that asked.
fn waiting_card(state: &State) -> (u64, JoinHandle<ApprovalDecision>) {
    let gate = Arc::clone(&state.chat.approval.gate);
    // A lost answer must fail the test, not stall it.
    gate.limit.set(Duration::from_secs(5)).expect("limit");
    let asking = Arc::clone(&gate);
    let waiter = std::thread::spawn(move || {
        asking.request(
            MAIN_TURN_OWNER,
            ApprovalRequest::tool("run_command", "cargo build"),
        )
    });
    wait_for("the card", || gate.pending_count() == 1);
    (gate.pending()[0].id, waiter)
}

#[test]
fn a_phone_approval_reaches_the_window_that_asked() {
    let shared = Shared::new("phone");
    let mut window = shared.process();
    let mut other = shared.process();
    let (id, waiter) = waiting_card(&window);
    tap(&window.host.data_dir, id, "approve");

    other.poll_companion_approvals();
    window.poll_companion_approvals();

    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
}

/// A run with one worker waiting for permission: `(run, request)`.
fn waiting_worker(data_dir: &Path) -> (String, String) {
    let mut engine = Orchestrator::open(data_dir);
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
        .start_with_specs("goal", None, None, vec![spec], data_dir.join("work"))
        .expect("run")
        .meta
        .id;
    let request = engine
        .request_permission(&run, "t1", "rm -rf build", "clean")
        .expect("request")
        .id;
    (run, request)
}

fn status(data_dir: &Path, run: &str, request: &str) -> PermissionStatus {
    Orchestrator::open(data_dir)
        .permission(run, request)
        .expect("request")
        .status
}

#[test]
fn a_second_window_leaves_the_first_ones_attention_cards_and_answers() {
    let shared = Shared::new("attention-cards");
    let mut window = shared.process();
    let data_dir = window.host.data_dir.clone();
    let (run, request) = waiting_worker(&data_dir);
    window.poll_companion_approvals();
    let id = window
        .attention_id_of_permission(&run, &request)
        .expect("listed");
    let mut other = shared.process();
    other.poll_companion_approvals();
    let shown = fs::read_to_string(data_dir.join("companion-attention.json")).expect("cards");
    assert!(shown.contains(&id.to_string()), "{shown}");

    tap(&data_dir, id, "approve");
    other.poll_companion_approvals();
    window.poll_companion_approvals();

    assert_eq!(status(&data_dir, &run, &request), PermissionStatus::Allowed);
}

#[test]
fn a_phone_is_shown_the_approval_card_of_a_window_that_did_not_save_last() {
    let shared = Shared::new("snapshot");
    let mut window = shared.process();
    let mut other = shared.process();
    let (id, waiter) = waiting_card(&window);
    window.poll_companion_approvals();
    other.new_session();
    other.save_now();
    let waiting = lumen_companion::pwa::waiting_approvals(&window.host.data_dir).expect("snapshot");
    assert!(waiting.contains(&id), "{waiting:?}");

    tap(&window.host.data_dir, id, "approve");
    other.poll_companion_approvals();
    window.poll_companion_approvals();

    assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    window.poll_companion_approvals();
    let waiting = lumen_companion::pwa::waiting_approvals(&window.host.data_dir).expect("snapshot");
    assert!(!waiting.contains(&id), "{waiting:?}");
}

#[test]
fn a_phone_stop_for_a_chat_with_approvals_waits_for_the_window_running_it() {
    let shared = Shared::new("stop");
    let mut window = shared.process();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    assert!(window.add_fake_model("fake", "hold", move |_, _| {
        let held = held.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = held.recv_timeout(Duration::from_secs(20));
    }));
    window.models.provider = "fake".into();
    window.models.model = "hold".into();
    window.composer.draft = "go".into();
    window.submit();
    assert!(window.busy());
    let session = window.active_session_id();
    let mut other = shared.process();
    enqueue(&window.host.data_dir, CliRequest::StopTurn { session }).expect("queue");

    other.tick();
    window.tick();

    assert!(!window.busy(), "the running window took the stop");
    drop(release);
}

#[test]
fn a_failed_attention_answer_can_be_given_again() {
    let shared = Shared::new("attention-retry");
    let mut window = shared.process();
    let data_dir = window.host.data_dir.clone();
    let (run, request) = waiting_worker(&data_dir);
    window.poll_companion_approvals();
    let id = window
        .attention_id_of_permission(&run, &request)
        .expect("listed");
    assert_eq!(Store::new(&data_dir).pending_permissions().len(), 1);
    let busy = lumen_common::fslock::lock_file(
        &data_dir.join("orchestration").join(".lock"),
        Duration::from_secs(1),
    )
    .expect("hold the run store");

    assert!(!window.answer_attention(id, true), "nothing was saved");
    assert_eq!(status(&data_dir, &run, &request), PermissionStatus::Pending);
    assert_eq!(lumen_companion::pwa::approval_answer(&data_dir, id), None);
    drop(busy);

    assert!(window.answer_attention(id, true));
    assert_eq!(status(&data_dir, &run, &request), PermissionStatus::Allowed);
}
