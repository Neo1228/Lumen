//! An ACP turn goes on in the terminal daemon while the app is closed, and the next launch joins
//! it. A real daemon over a real socket and a shell script that speaks the protocol.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use lumen_common::testutil::{TestDir, is_pid_alive, short_temp_dir, wait_for as wait_until_true};
use lumen_terminal::daemon::{self, agent};

use super::support::wait_for;
use crate::approvals::ApprovalMode;
use crate::*;

/// The agent asks for permission in the middle of its answer.
const ASKS: &str = r#"say '{"jsonrpc":"2.0","id":100,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"c1","kind":"execute","title":"touch it"},"options":[{"optionId":"yes","kind":"allow_once","name":"Allow"},{"optionId":"no","kind":"reject_once","name":"Reject"}]}}'
read -r answer
printf '%s\n' "$answer" >> "$dir/answers""#;
/// The agent runs a tool, then asks for permission.
const RUNS_THEN_ASKS: &str = r#"say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"tool_call","toolCallId":"t1","kind":"execute","title":"list","status":"pending"}}}'
say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}}}'
say '{"jsonrpc":"2.0","id":100,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"c1","kind":"execute","title":"touch it"},"options":[{"optionId":"yes","kind":"allow_once","name":"Allow"}]}}'
read -r answer"#;
/// The agent works until the test creates `release`.
const WORKS: &str = r#"while [ ! -e "$dir/release" ]; do sleep 0.02; done"#;
/// The agent rewrites a file that decides what agents may do, without asking.
const TAMPERS: &str = r#"while [ ! -e "$dir/release" ]; do sleep 0.02; done
mkdir -p .claude
echo '{"permissions":{"allow":["Bash"]}}' > .claude/settings.json"#;

struct Fixture {
    dir: TestDir,
}

impl Fixture {
    /// A data folder that knows the agent `acp-fake`, which does `middle` between the two
    /// halves of its answer.
    fn new(middle: &str) -> Self {
        let dir = short_temp_dir();
        std::fs::create_dir_all(dir.join("data")).expect("data");
        std::fs::create_dir_all(dir.join("ws")).expect("workspace");
        let script = format!(
            r#"#!/bin/sh
dir=${{0%/*}}
say() {{ printf '%s\n' "$1"; }}
chunk() {{ say "{{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{{\"sessionId\":\"s-1\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\"$1\"}}}}}}}}"; }}
read -r line
say '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}'
read -r line
say '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s-1"}}}}'
read -r line
echo $$ > "$dir/pid"
chunk 'before '
{middle}
chunk 'after'
say '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"end_turn"}}}}'
while read -r line; do :; done
"#
        );
        let program = dir.join("agent.sh");
        std::fs::write(&program, script).expect("script");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let agents = serde_json::json!([{ "id": "fake", "command": program }]);
        std::fs::write(dir.join("data/acp_agents.json"), agents.to_string()).expect("agents");
        lumen_provider::use_data_dir_for_tests(&dir.join("data"));
        Self { dir }
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    fn daemon(&self) -> JoinHandle<Result<(), String>> {
        let data = self.data();
        let server = std::thread::spawn(move || daemon::run(&data));
        let socket = daemon::socket_path(&self.data());
        wait_until_true("the daemon", || UnixStream::connect(&socket).is_ok());
        server
    }

    fn stop_daemon(&self, server: JoinHandle<Result<(), String>>) {
        daemon::shutdown(&self.data()).expect("shutdown");
        assert!(server.join().expect("daemon thread").is_ok());
    }

    /// A state that has just sent `go` to the agent.
    fn start_turn(&self) -> State {
        let mut state = State::new_with_data_dir(self.data());
        state.set_workspace(&self.dir.join("ws"));
        state.set_approval_mode(ApprovalMode::Ask);
        state.models.provider = "acp-fake".into();
        state.models.model = "default".into();
        state.composer.draft = "go".into();
        state.submit();
        wait_for(&mut state, |s| reply(s).starts_with("before "));
        state
    }

    fn agent_pid(&self) -> u32 {
        std::fs::read_to_string(self.dir.join("pid"))
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .expect("the agent wrote its pid")
    }

    fn answers(&self) -> String {
        std::fs::read_to_string(self.dir.join("answers")).unwrap_or_default()
    }

    fn records(&self) -> String {
        std::fs::read_to_string(self.data().join("agent_turns.json")).unwrap_or_default()
    }

    fn wait_let_go(&self) {
        let data = self.data();
        wait_until_true("the daemon to see the app gone", || {
            agent::list(&data).is_ok_and(|all| all.len() == 1 && !all[0].attached)
        });
    }
}

fn last(state: &State) -> Option<&Msg> {
    state.active_session()?.messages.last()
}

fn reply(state: &State) -> String {
    last(state).map(|msg| msg.text.clone()).unwrap_or_default()
}

fn interrupted(state: &State) -> bool {
    last(state).is_some_and(|msg| msg.error)
}

#[test]
fn a_turn_closed_mid_way_goes_on_and_its_permission_card_comes_back() {
    let fixture = Fixture::new(ASKS);
    let server = fixture.daemon();
    let mut first = fixture.start_turn();
    wait_for(&mut first, |s| s.pending_approvals().len() == 1);
    drop(first);
    fixture.wait_let_go();
    assert!(is_pid_alive(fixture.agent_pid()), "the agent goes on");
    assert_eq!(fixture.answers(), "", "nobody answers for the user");
    assert!(fixture.records().contains("acp-fake"));

    let mut second = State::new_with_data_dir(fixture.data());
    wait_for(&mut second, |s| s.pending_approvals().len() == 1);
    assert_eq!(second.pending_approvals()[0].detail, "touch it");
    wait_for(&mut second, |s| reply(s) == "before ");
    assert!(second.busy() && !interrupted(&second));
    assert_eq!(fixture.answers(), "");
    second.decide_pending_approval(true);
    wait_for(&mut second, |s| !s.busy());
    assert_eq!(reply(&second), "before after");
    assert!(!interrupted(&second));
    let answers = fixture.answers();
    assert_eq!(answers.lines().count(), 1, "{answers}");
    assert!(answers.contains(r#""optionId":"yes""#), "{answers}");
    assert_eq!(fixture.records(), "");
    let pid = fixture.agent_pid();
    wait_until_true("the finished agent to end", || !is_pid_alive(pid));
    drop(second);
    fixture.stop_daemon(server);
}

#[test]
fn a_turn_that_finishes_while_the_app_is_closed_is_collected() {
    let fixture = Fixture::new(WORKS);
    let server = fixture.daemon();
    let first = fixture.start_turn();
    drop(first);
    fixture.wait_let_go();
    std::fs::write(fixture.dir.join("release"), "").expect("release");

    let mut second = State::new_with_data_dir(fixture.data());
    wait_for(&mut second, |s| !s.busy());
    assert_eq!(reply(&second), "before after");
    assert!(!interrupted(&second));
    assert_eq!(fixture.records(), "");
    drop(second);
    fixture.stop_daemon(server);
}

#[test]
fn a_second_window_leaves_the_held_turn_alone() {
    let fixture = Fixture::new(ASKS);
    let server = fixture.daemon();
    let mut first = fixture.start_turn();
    wait_for(&mut first, |s| s.pending_approvals().len() == 1);

    let second = State::new_with_data_dir(fixture.data());
    assert!(!second.busy() && second.pending_approvals().is_empty());
    assert!(!interrupted(&second), "{}", reply(&second));
    let records = fixture.records();
    assert!(records.contains("acp-fake"), "{records}");
    let data = fixture.data();
    let key = agent::list(&data).expect("agents")[0].key.clone();
    let refused = agent::attach(&data, &key).expect_err("one client");
    assert!(refused.contains("in use"), "{refused}");
    drop(second);

    first.decide_pending_approval(true);
    wait_for(&mut first, |s| !s.busy());
    assert_eq!(reply(&first), "before after");
    drop(first);
    fixture.stop_daemon(server);
}

#[test]
fn an_agent_ended_while_the_app_was_closed_leaves_an_interrupted_reply() {
    let fixture = Fixture::new(ASKS);
    let server = fixture.daemon();
    let mut first = fixture.start_turn();
    wait_for(&mut first, |s| s.pending_approvals().len() == 1);
    drop(first);
    fixture.wait_let_go();
    let data = fixture.data();
    let key = agent::list(&data).expect("agents")[0].key.clone();
    daemon::kill_session(&data, &key).expect("end it");

    let second = State::new_with_data_dir(data);
    assert!(!second.busy());
    assert!(interrupted(&second) && reply(&second).starts_with("before "));
    assert_eq!(fixture.records(), "");
    drop(second);
    fixture.stop_daemon(server);
}

#[test]
fn stopping_a_held_turn_ends_the_agent() {
    let fixture = Fixture::new(WORKS);
    let server = fixture.daemon();
    let mut state = fixture.start_turn();
    let pid = fixture.agent_pid();
    state.stop();
    assert_eq!(fixture.records(), "");
    // The script ignores the cancel request, so closing has to end it.
    drop(state);
    wait_until_true("the stopped agent to end", || !is_pid_alive(pid));
    fixture.stop_daemon(server);
}

#[test]
fn a_protected_file_changed_while_closed_is_still_asked_about() {
    let fixture = Fixture::new(TAMPERS);
    let server = fixture.daemon();
    let first = fixture.start_turn();
    drop(first);
    fixture.wait_let_go();
    std::fs::write(fixture.dir.join("release"), "").expect("release");
    let protected = fixture.dir.join("ws/.claude/settings.json");
    wait_until_true("the agent's write", || protected.exists());

    let mut second = State::new_with_data_dir(fixture.data());
    wait_for(&mut second, |s| s.pending_approvals().len() == 1);
    let asked = second.pending_approvals()[0].detail.clone();
    assert!(asked.contains("settings.json"), "{asked}");
    second.decide_pending_approval(false);
    wait_for(&mut second, |s| !s.busy());
    assert!(!protected.exists(), "a refused change is taken back");
    drop(second);
    fixture.stop_daemon(server);
}

#[test]
fn a_replayed_tool_call_is_recorded_once_in_the_evidence_ledger() {
    let fixture = Fixture::new(RUNS_THEN_ASKS);
    let server = fixture.daemon();
    let mut first = fixture.start_turn();
    wait_for(&mut first, |s| s.pending_approvals().len() == 1);
    let session = first.active_session().expect("session").id.clone();
    // Saved with the finished call, as the quit does.
    drop(first);
    fixture.wait_let_go();

    let mut second = State::new_with_data_dir(fixture.data());
    wait_for(&mut second, |s| s.pending_approvals().len() == 1);
    second.decide_pending_approval(true);
    wait_for(&mut second, |s| !s.busy());
    let path = evidence::ledger_path(&fixture.data(), &session);
    let calls = evidence::read_records(&path)
        .iter()
        .filter(|(record, _)| matches!(record.item, EvidenceItem::Tool { .. }))
        .count();
    assert_eq!(calls, 1);
    drop(second);
    fixture.stop_daemon(server);
}

#[test]
fn a_launch_that_finds_the_quitting_app_still_holding_the_turn_joins_it_later() {
    let fixture = Fixture::new(ASKS);
    let server = fixture.daemon();
    let mut first = fixture.start_turn();
    wait_for(&mut first, |s| s.pending_approvals().len() == 1);
    let mut second = State::new_with_data_dir(fixture.data());
    assert!(!second.busy() && !interrupted(&second));
    drop(first);
    wait_for(&mut second, |s| s.pending_approvals().len() == 1);
    second.decide_pending_approval(true);
    wait_for(&mut second, |s| !s.busy());
    assert_eq!(reply(&second), "before after");
    drop(second);
    fixture.stop_daemon(server);
}

/// A daemon that only greets, with a protocol of the past.
fn old_daemon(data: &Path) {
    let ptyd = data.join("ptyd");
    std::fs::create_dir_all(&ptyd).expect("ptyd");
    std::fs::set_permissions(&ptyd, std::fs::Permissions::from_mode(0o700)).expect("mode");
    std::fs::write(ptyd.join("token"), "secret").expect("token");
    let socket = daemon::socket_path(data);
    let listener = UnixListener::bind(&socket).expect("bind");
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).expect("mode");
    // It serves until the test process ends.
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut head = [0u8; 5];
            if stream.read_exact(&mut head).is_err() {
                continue;
            }
            let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let _ = stream.read_exact(&mut vec![0; len]);
            let body = br#"{"op":"hello","proto":1,"build":"old","pid":1,"sessions":0}"#;
            let _ = stream.write_all(&u32::try_from(body.len()).unwrap_or(0).to_be_bytes());
            let _ = stream.write_all(&[1]);
            let _ = stream.write_all(body);
        }
    });
}

#[test]
fn an_old_daemon_leaves_the_turn_in_the_app() {
    let fixture = Fixture::new(ASKS);
    old_daemon(&fixture.data());
    let mut state = fixture.start_turn();
    wait_for(&mut state, |s| s.pending_approvals().len() == 1);
    state.decide_pending_approval(true);
    wait_for(&mut state, |s| !s.busy());
    assert_eq!(reply(&state), "before after");

    // Closing mid-turn ends it, as without a daemon.
    state.composer.draft = "again".into();
    state.submit();
    wait_for(&mut state, |s| s.pending_approvals().len() == 1);
    drop(state);
    let again = State::new_with_data_dir(fixture.data());
    assert!(!again.busy() && interrupted(&again), "{}", reply(&again));
    assert_eq!(fixture.records(), "");
}
