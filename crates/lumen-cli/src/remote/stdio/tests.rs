//! The stdio protocol over in-memory streams and pipes: no ssh, no network, a scripted model.

use lumen_common::testutil::git;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;
use lumen_provider::{
    AgentQuestion, ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent, QuestionAnswer,
    QuestionOption,
};
use lumen_state::{RemoteLink, TurnEnd, TurnHooks};

use super::*;

mod repo_ops;

fn run_session(workspace: &Path, data_dir: &Path, requests: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for request in requests {
        input.push_str(&request.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    serve_blocking(
        Cursor::new(input),
        &mut output,
        data_dir,
        Some(workspace.to_path_buf()),
    )
    .expect("session");
    String::from_utf8(output)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("reply json"))
        .collect()
}

fn setup(label: &str) -> (TestDir, PathBuf, PathBuf) {
    let dir = TestDir::with_prefix("lumen-stdio", label);
    let workspace = dir.join("project");
    let data_dir = dir.join("data");
    std::fs::create_dir_all(workspace.join("src")).expect("workspace");
    std::fs::create_dir_all(workspace.join(".hidden")).expect("hidden");
    std::fs::create_dir_all(&data_dir).expect("data");
    std::fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("file");
    std::fs::write(workspace.join("README.md"), "# readme\n").expect("readme");
    let workspace = lumen_core::paths::canonicalize(&workspace).expect("canonical");
    (dir, workspace, data_dir)
}

/// The scripted model: asks to run a tool, then reports what it was told. `wait` keeps the
/// turn open until it is cancelled, `which` names the model and effort, `ask me` asks a
/// question and `plan it` puts a plan up for review.
fn scripted(request: &lumen_provider::ChatRequest, emit: &mut dyn FnMut(ChatEvent)) {
    let prompt = request
        .messages
        .last()
        .map(|message| message.content.clone())
        .unwrap_or_default();
    let done = || ChatEvent::Done {
        text: String::new(),
    };
    let decide = |ask: ApprovalRequest| {
        request
            .approval
            .as_ref()
            .map_or(ApprovalDecision::Deny, |hook| hook(ask))
    };
    if prompt.contains("wait") {
        emit(ChatEvent::Delta("waiting".to_owned()));
        while !request.cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        emit(ChatEvent::Error("cancelled".into()));
        return;
    }
    if prompt.contains("which") {
        emit(ChatEvent::Delta(format!(
            "{} {}",
            request.model,
            request.effort.as_str()
        )));
        emit(done());
        return;
    }
    if prompt.contains("ask me") {
        let mut ask = ApprovalRequest::tool("AskUserQuestion", "");
        ask.kind = ApprovalKind::Questions(vec![AgentQuestion {
            id: "q1".to_owned(),
            question: "Which database?".to_owned(),
            options: vec![QuestionOption {
                label: "SQLite".to_owned(),
                ..QuestionOption::default()
            }],
            allow_other: true,
            ..AgentQuestion::default()
        }]);
        let text = match decide(ask) {
            ApprovalDecision::Answers(answers) => answers
                .iter()
                .flat_map(|answer| answer.answers.clone())
                .collect::<Vec<_>>()
                .join(", "),
            _ => "No answer.".to_owned(),
        };
        emit(ChatEvent::Delta(text));
        emit(done());
        return;
    }
    if prompt.contains("plan it") {
        let mut ask = ApprovalRequest::tool("ExitPlanMode", "");
        ask.kind = ApprovalKind::PlanReview {
            markdown: "1. Add the table".to_owned(),
        };
        let approved = decide(ask).is_approved();
        emit(ChatEvent::Delta(
            if approved { "Building." } else { "Planning." }.to_owned(),
        ));
        emit(done());
        return;
    }
    if prompt.contains("leave a mark") {
        let ran = decide(ApprovalRequest::tool("run_command", "touch ran")).is_approved();
        let mark = if ran { "ran" } else { "refused" };
        std::fs::write(request.cwd.join(mark), request.mode.as_str()).expect("a mark");
        emit(done());
        return;
    }
    emit(ChatEvent::Delta("Looking. ".to_owned()));
    let decision = decide(ApprovalRequest::tool("run_command", "cargo test"));
    let text = if decision.is_approved() {
        "Ran it."
    } else {
        "Refused."
    };
    emit(ChatEvent::Delta(text.to_owned()));
    emit(done());
}

fn headless(workspace: &Path, data_dir: &Path) -> State {
    let mut state =
        State::headless_with_data_dir(data_dir.to_path_buf(), lumen_state::HeadlessRun::STORED);
    state.set_external_polling(false);
    state.set_session_only_writer(true);
    state.set_headless_workspace(workspace.to_path_buf());
    assert!(state.add_fake_model("fake", "other", scripted));
    assert!(state.add_fake_model("fake", "scripted", scripted));
    state.select_model("fake", "scripted");
    state
}

/// A server on its own thread, joined to a client by two pipes.
struct Pair {
    link: RemoteLink,
    server: std::thread::JoinHandle<Result<(), String>>,
}

fn pair(workspace: &Path, data_dir: &Path) -> Pair {
    let (server_in, client_out) = std::io::pipe().expect("pipe");
    let (client_in, server_out) = std::io::pipe().expect("pipe");
    let (workspace, data_dir) = (workspace.to_path_buf(), data_dir.to_path_buf());
    let server = std::thread::spawn(move || {
        let state = headless(&workspace, &data_dir);
        run(
            state,
            BufReader::new(server_in),
            server_out,
            &data_dir,
            true,
        )
    });
    Pair {
        link: RemoteLink::from_pipes(client_in, client_out).expect("link"),
        server,
    }
}

impl Pair {
    fn finish(self) {
        drop(self.link);
        self.server.join().expect("server").expect("session");
    }
}

/// Drive one turn, answering approvals with `answer`; returns the end and every event.
fn drive(
    link: &mut RemoteLink,
    op: &str,
    params: Value,
    answer: ApprovalDecision,
) -> (TurnEnd, Vec<ChatEvent>, String) {
    let (cancel, detach) = (AtomicBool::new(false), AtomicBool::new(false));
    let mut events = Vec::new();
    let mut turn = String::new();
    let end = link.drive_turn(
        op,
        params,
        &mut TurnHooks {
            approve: &move |_| answer.clone(),
            cancel: &cancel,
            detach: &detach,
            emit: &mut |event| events.push(event),
            started: &mut |id, _| turn = id.to_owned(),
        },
    );
    (end, events, turn)
}

fn text_of(events: &[ChatEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Delta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn prompt(text: &str) -> Value {
    json!({"text": text, "stream": true, "approvals": true, "new_session": true})
}

#[test]
fn list_dir_reads_files_and_refuses_escapes() {
    let (_dir, workspace, data_dir) = setup("files");
    let outside = workspace.parent().expect("parent").to_path_buf();
    let replies = run_session(
        &workspace,
        &data_dir,
        &[
            json!({"id": 1, "op": "list_dir", "path": "."}),
            json!({"id": 2, "op": "list_dir", "path": "src"}),
            json!({"id": 3, "op": "read_file", "path": "src/main.rs"}),
            json!({"id": 4, "op": "read_file", "path": "../escape"}),
            json!({"id": 5, "op": "list_dir", "path": outside.display().to_string()}),
            json!({"id": 6, "op": "list_dir", "path": "/etc"}),
            json!({"id": 7, "op": "read_file", "path": "src"}),
            json!({"id": 8, "op": "bogus"}),
            json!({"id": 9, "op": "list_dir", "path": outside.join("absent").display().to_string()}),
        ],
    );
    assert_eq!(
        replies[8]["error"], "path escapes the workspace",
        "a missing outside path must not be told apart from an existing one"
    );
    assert_eq!(replies[0]["entries"][0]["name"], ".hidden");
    let names: Vec<&str> = replies[0]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"src") && names.contains(&"README.md"));
    let src_dir_index = names.iter().position(|name| *name == "src").expect("src");
    let file_index = names
        .iter()
        .position(|name| *name == "README.md")
        .expect("readme");
    assert!(
        src_dir_index < file_index,
        "directories sort first: {names:?}"
    );
    assert_eq!(replies[1]["entries"][0]["name"], "main.rs");
    assert_eq!(replies[1]["entries"][0]["kind"], "file");
    assert_eq!(replies[1]["path"], "src");
    assert_eq!(replies[2]["content"], "fn main() {}\n");
    assert_eq!(replies[2]["truncated"], false);
    for index in [3, 4, 5] {
        assert_eq!(
            replies[index]["ok"], false,
            "reply {index}: {}",
            replies[index]
        );
        assert!(
            replies[index]["error"]
                .as_str()
                .is_some_and(|err| err.contains("escapes")),
            "{}",
            replies[index]
        );
    }
    assert_eq!(replies[6]["ok"], false, "read_file on a directory");
    assert!(
        replies[6]["error"]
            .as_str()
            .is_some_and(|err| err.contains("not a file")),
        "{}",
        replies[6]
    );
    assert_eq!(replies[7]["ok"], false);
    assert!(
        replies[7]["error"]
            .as_str()
            .is_some_and(|err| err.contains("unknown op")),
        "{}",
        replies[7]
    );
}

#[test]
fn write_file_replaces_only_the_version_that_was_read() {
    let (_dir, workspace, data_dir) = setup("write");
    let mut pair = pair(&workspace, &data_dir);
    let read = pair
        .link
        .call("read_file", json!({"path": "src/main.rs"}))
        .expect("read");
    let sha = read["sha256"].clone();
    let written = pair
        .link
        .call(
            "write_file",
            json!({"path": "src/main.rs", "content": "fn main() { run() }\n", "expected": sha}),
        )
        .expect("write");
    assert_eq!(written["conflict"], false);
    let disk = std::fs::read_to_string(workspace.join("src/main.rs")).expect("disk");
    assert_eq!(disk, "fn main() { run() }\n");
    // The same base version again: someone (here, this session) changed the file since.
    let stale = pair
        .link
        .call(
            "write_file",
            json!({"path": "src/main.rs", "content": "lost\n", "expected": sha}),
        )
        .expect("stale write");
    assert_eq!(stale["conflict"], true);
    let disk = std::fs::read_to_string(workspace.join("src/main.rs")).expect("disk");
    assert_eq!(disk, "fn main() { run() }\n");
    pair.link
        .call(
            "write_file",
            json!({"path": "src/new.rs", "content": "x\n"}),
        )
        .expect("new file");
    assert!(workspace.join("src/new.rs").is_file());
    for escaping in ["../out", "/etc/lumen-test", "src/../../out"] {
        let err = pair
            .link
            .call("write_file", json!({"path": escaping, "content": "x"}))
            .expect_err(escaping);
        assert!(err.contains("escapes"), "{err}");
    }
    pair.finish();
}

#[test]
fn git_status_and_diff_report_the_workspace_changes() {
    let (_dir, workspace, data_dir) = setup("git");
    let mut pair = pair(&workspace, &data_dir);
    // A link to a repository that is not there: the temp dir itself may lie inside a checkout.
    std::fs::write(workspace.join(".git"), "gitdir: missing\n").expect("link");
    let status = pair.link.call("git_status", json!({})).expect("status");
    assert_eq!(status["repo"], false, "{status}");
    std::fs::remove_file(workspace.join(".git")).expect("unlink");

    git(&workspace, &["init", "-q"]);
    git(&workspace, &["add", "-A"]);
    git(&workspace, &["commit", "-q", "-m", "first"]);
    std::fs::write(workspace.join("README.md"), "# changed\n").expect("edit");
    let status = pair.link.call("git_status", json!({})).expect("status");
    assert_eq!(status["repo"], true);
    let files = status["files"].as_array().expect("files");
    assert!(
        files.iter().any(|file| file["path"] == "README.md"),
        "{status}"
    );
    let diff = pair.link.call("git_diff", json!({})).expect("diff");
    let text = diff["diff"].as_str().expect("text");
    assert!(text.contains("+# changed"), "{text}");
    pair.finish();
}

#[test]
fn ports_answers_with_a_list() {
    let (_dir, workspace, data_dir) = setup("ports");
    let mut pair = pair(&workspace, &data_dir);
    // What listens depends on the machine; the shape and parsing do not.
    pair.link.listening_ports().expect("ports");
    pair.finish();
}

#[test]
fn a_streamed_turn_asks_for_approval_and_runs_what_was_approved() {
    let (_dir, workspace, data_dir) = setup("approve");
    let mut pair = pair(&workspace, &data_dir);
    let (end, events, turn) = drive(
        &mut pair.link,
        "prompt",
        prompt("run the tests"),
        ApprovalDecision::Approve,
    );
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "Looking. Ran it.");
    assert!(!turn.is_empty());

    let (end, events, _) = drive(
        &mut pair.link,
        "prompt",
        prompt("run the tests"),
        ApprovalDecision::Deny,
    );
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "Looking. Refused.");

    // Without `approvals` the host refuses tools itself and never asks.
    let (end, events, _) = drive(
        &mut pair.link,
        "prompt",
        json!({"text": "run the tests", "stream": true}),
        ApprovalDecision::Approve,
    );
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "Looking. Refused.");

    // The finished turn can be replayed by another session.
    let turns = pair.link.call("turns", json!({})).expect("turns");
    assert!(
        turns["turns"]
            .as_array()
            .expect("turns")
            .iter()
            .any(|item| item["turn"] == turn.as_str() && item["done"] == true),
        "{turns}"
    );
    let (end, events, _) = drive(
        &mut pair.link,
        "attach",
        json!({"turn": turn, "from": 0}),
        ApprovalDecision::Deny,
    );
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "Looking. Ran it.");
    let (end, _, _) = drive(
        &mut pair.link,
        "attach",
        json!({"turn": "../escape"}),
        ApprovalDecision::Deny,
    );
    assert_eq!(end, TurnEnd::Failed("no such turn".to_owned()));
    pair.finish();
}

#[test]
fn stop_ends_a_running_turn() {
    let (_dir, workspace, data_dir) = setup("stop");
    let mut pair = pair(&workspace, &data_dir);
    let cancel = Arc::new(AtomicBool::new(false));
    let detach = AtomicBool::new(false);
    let stop = Arc::clone(&cancel);
    let started = Instant::now();
    let end = pair.link.drive_turn(
        "prompt",
        prompt("wait for me"),
        &mut TurnHooks {
            approve: &|_| ApprovalDecision::Deny,
            cancel: &cancel,
            detach: &detach,
            emit: &mut |event| {
                if matches!(event, ChatEvent::Delta(_)) {
                    stop.store(true, Ordering::SeqCst);
                }
            },
            started: &mut |_, _| {},
        },
    );
    assert_eq!(end, TurnEnd::Done);
    assert!(started.elapsed() < Duration::from_secs(30));
    // The session is free again.
    let (end, _, _) = drive(
        &mut pair.link,
        "prompt",
        prompt("run the tests"),
        ApprovalDecision::Approve,
    );
    assert_eq!(end, TurnEnd::Done);
    pair.finish();
}

#[test]
fn a_turn_survives_its_client_and_is_followed_by_the_next_one() {
    let (_dir, workspace, data_dir) = setup("survive");
    let (server_in, mut client_out) = std::io::pipe().expect("pipe");
    let (client_in, server_out) = std::io::pipe().expect("pipe");
    let (ws, data) = (workspace.clone(), data_dir.clone());
    let server = std::thread::spawn(move || {
        let state = headless(&ws, &data);
        run(state, BufReader::new(server_in), server_out, &data, true)
    });
    let mut request = prompt("run the tests");
    request["id"] = json!(1);
    request["op"] = json!("prompt");
    writeln!(client_out, "{request}").expect("send");
    let mut lines = BufReader::new(client_in).lines();
    let mut turn = String::new();
    for line in &mut lines {
        let event: Value = serde_json::from_str(&line.expect("line")).expect("json");
        if event["event"] == "started" {
            turn = event["turn"].as_str().expect("turn").to_owned();
        }
        if event["event"] == "approval" {
            break;
        }
    }
    // The connection drops while the tool waits for an answer.
    drop(client_out);
    drop(lines);

    let mut second = pair(&workspace, &data_dir);
    let listed = second.link.call("turns", json!({})).expect("turns");
    assert!(
        listed["turns"]
            .as_array()
            .expect("turns")
            .iter()
            .any(|item| item["turn"] == turn.as_str() && item["running"] == true),
        "{listed}"
    );
    let (end, events, _) = drive(
        &mut second.link,
        "attach",
        json!({"turn": turn, "from": 0}),
        ApprovalDecision::Approve,
    );
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "Looking. Ran it.");
    second.finish();
    server.join().expect("server").expect("session");
}

#[test]
fn a_turn_whose_runner_died_is_reported_not_awaited() {
    let (_dir, workspace, data_dir) = setup("dead");
    let turns = turns::turn_dir(&data_dir);
    std::fs::create_dir_all(&turns).expect("dir");
    // A log with no end and no heartbeat: the process that wrote it is gone.
    std::fs::write(
        turns.join("abc-1.jsonl"),
        "{\"event\":\"started\",\"turn\":\"abc-1\",\"session\":\"s\"}\n",
    )
    .expect("log");
    let replies = run_session(
        &workspace,
        &data_dir,
        &[json!({"id": 1, "op": "attach", "turn": "abc-1"})],
    );
    let last = replies.last().expect("reply");
    assert_eq!(last["ok"], false, "{last}");
    assert_eq!(last["error"], "the turn stopped without finishing");
}

#[test]
fn prompt_runs_allowed_commands_and_refuses_remote_shell_lines() {
    let (_dir, workspace, data_dir) = setup("commands");
    let replies = run_session(
        &workspace,
        &data_dir,
        &[
            json!({"id": 1, "op": "prompt", "text": "/sessions"}),
            json!({"id": 2, "op": "prompt", "text": "!echo nope"}),
            json!({"id": 3, "op": "prompt", "text": "/approvals auto"}),
            json!({"id": 4, "op": "prompt", "text": " "}),
        ],
    );
    assert_eq!(replies[0]["ok"], true, "{}", replies[0]);
    assert!(
        replies[0]["messages"]
            .as_array()
            .is_some_and(|messages| !messages.is_empty()),
        "/sessions appends a system message: {}",
        replies[0]
    );
    assert_eq!(replies[1]["ok"], false);
    assert_eq!(replies[2]["ok"], false);
    assert_eq!(replies[3]["ok"], false);
}

#[test]
fn malformed_lines_get_an_error_reply_and_end_of_input_stops() {
    let (_dir, workspace, data_dir) = setup("malformed");
    let mut output = Vec::new();
    serve_blocking(
        Cursor::new(b"not json\n{\"id\":9,\"op\":\"hello\"}\n".to_vec()),
        &mut output,
        &data_dir,
        Some(workspace),
    )
    .expect("session");
    let replies: Vec<Value> = String::from_utf8(output)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["ok"], false);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[1]["ok"], true);
    assert_eq!(replies[1]["id"], 9);
}

/// A store that allows everything, as the earlier release or this one wrote it.
fn allow_all(data_dir: &Path, keys: &Value) {
    let text = include_str!("../../../../lumen-state/src/tests/golden/store_v4_two_settings.json");
    let mut store: Value = serde_json::from_str(text).expect("json");
    let object = store.as_object_mut().expect("an object");
    object.remove("mode");
    object.remove("approval");
    object.extend(keys.as_object().expect("keys").clone());
    std::fs::write(data_dir.join("sessions.json"), store.to_string()).expect("store");
}

/// The mark the scripted model leaves, and the mode it ran in.
fn mark(workspace: &Path) -> (&'static str, String) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        for name in ["ran", "refused"] {
            if let Ok(mode) = std::fs::read_to_string(workspace.join(name))
                && !mode.is_empty()
            {
                return (name, mode);
            }
        }
        assert!(Instant::now() < deadline, "the agent never got to its call");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Nobody has said that they can answer: an agent started first thing runs nothing, whatever
/// this machine stores.
#[test]
fn a_spawn_as_the_first_request_runs_nothing_unasked() {
    for keys in [
        json!({"mode": "build", "approval": "auto"}),
        json!({"mode": "accept-edits", "approval": "ask"}),
        json!({"mode": "full", "approval": "ask"}),
        json!({"permission": "auto"}),
        json!({"permission": "full"}),
    ] {
        let (_dir, workspace, data_dir) = setup("spawn-first");
        allow_all(&data_dir, &keys);
        let mut pair = pair(&workspace, &data_dir);
        let reply = pair
            .link
            .call("prompt", json!({"text": "/spawn worker leave a mark"}))
            .expect("the command");
        let (what, mode) = mark(&workspace);
        assert_eq!(what, "refused", "{keys}: {reply}");
        assert_ne!(mode, "full", "{keys}");
        pair.finish();
    }
}

/// `/permission` holds for the turns after it, and nothing in the session goes past the value
/// this machine stores.
#[test]
fn a_remote_choice_holds_for_the_next_turn_and_only_narrows() {
    let (_dir, workspace, data_dir) = setup("remote-choice");
    allow_all(&data_dir, &json!({"permission": "full"}));
    let mut pair = pair(&workspace, &data_dir);
    let turn = |link: &mut RemoteLink, params: Value| {
        for name in ["ran", "refused"] {
            let _ = std::fs::remove_file(workspace.join(name));
        }
        let (end, _, _) = drive(link, "prompt", params, ApprovalDecision::Deny);
        assert_eq!(end, TurnEnd::Done);
        mark(&workspace).1
    };
    let plain = || prompt("leave a mark");
    assert_eq!(turn(&mut pair.link, plain()), "full", "as stored");
    let named = |mode: &str| {
        let mut params = plain();
        params["mode"] = mode.into();
        params
    };
    assert_eq!(turn(&mut pair.link, named("plan")), "plan", "one turn");
    let choose = |link: &mut RemoteLink, line: &str| link.call("prompt", json!({"text": line}));
    choose(&mut pair.link, "/permission plan").expect("stricter");
    assert_eq!(turn(&mut pair.link, plain()), "plan", "the choice holds");
    assert_eq!(turn(&mut pair.link, named("full")), "plan", "no way around");
    choose(&mut pair.link, "/permission full").expect_err("looser than now");
    choose(&mut pair.link, "/permission ask").expect("still within the stored value");
    assert_eq!(turn(&mut pair.link, named("full")), "build");
    pair.finish();
    // The session's choice is its own: the machine keeps what it stored.
    let next = State::headless_with_data_dir(data_dir, lumen_state::HeadlessRun::STORED);
    assert_eq!(next.permission(), Permission::Full);
}

#[test]
fn a_host_that_stores_plan_is_not_left_from_afar() {
    let (_dir, workspace, data_dir) = setup("remote-plan");
    allow_all(&data_dir, &json!({"mode": "plan", "approval": "ask"}));
    let mut pair = pair(&workspace, &data_dir);
    for line in ["/permission ask", "/approvals auto", "/permission auto"] {
        let refused = pair.link.call("prompt", json!({"text": line}));
        assert!(refused.is_err(), "{line}: {refused:?}");
    }
    let mut params = prompt("leave a mark");
    params["mode"] = "full".into();
    let (end, _, _) = drive(&mut pair.link, "prompt", params, ApprovalDecision::Deny);
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(mark(&workspace), ("refused", "plan".to_owned()));
    pair.finish();
}
