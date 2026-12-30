//! Pure graph, store, mailbox, loopback API and MCP tests (no agent processes needed).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::field_reassign_with_default,
    reason = "test assertions and fixtures"
)]

use lumen_common::testutil::TestDir;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use lumen_orchestration::model::{
    DispatchKind, DispatchStatus, Event, GateSpec, MessageKind, OrchestrationConfig, RunMeta,
    RunState, TaskSpec, TaskState,
};
use lumen_orchestration::{Orchestrator, Store, graph, mcp, server, validate_specs};

fn spec(id: &str, deps: &[&str]) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: format!("Task {id}"),
        prompt: format!("Do {id}"),
        deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn meta(id: &str) -> RunMeta {
    RunMeta {
        id: id.to_owned(),
        goal: "golden goal".to_owned(),
        repo: None,
        base_branch: None,
        workspace: String::new(),
        created_at: 10,
        depth: 0,
        config: OrchestrationConfig::default(),
        format: lumen_orchestration::model::RUN_FORMAT,
        parent: None,
        base_commit: None,
    }
}

#[test]
fn invalid_graphs_are_rejected() {
    assert!(validate_specs(&[]).is_err());
    let mut dup = vec![spec("a", &[]), spec("a", &[])];
    assert!(validate_specs(&dup).is_err());
    dup = vec![spec("a", &["missing"])];
    assert!(validate_specs(&dup).is_err());
    let cycle = vec![spec("a", &["b"]), spec("b", &["a"])];
    let err = validate_specs(&cycle).expect_err("cycle");
    assert!(err.contains("cycle"), "{err}");
    let own = vec![spec("a", &["a"])];
    assert!(validate_specs(&own).is_err());
}

#[test]
fn scheduler_dispatches_dependents_only_after_dependencies_pass() {
    let dir = TestDir::new("schedule");
    let mut orch = Orchestrator::open(&dir);
    let run = orch
        .start_with_specs(
            "goal",
            None,
            None,
            vec![
                spec("a", &[]),
                spec("b", &[]),
                spec("c", &["a"]),
                spec("d", &["a", "b"]),
            ],
            dir.to_path_buf(),
        )
        .expect("run");
    assert_eq!(run.state, RunState::Running);
    assert_eq!(run.task("a").map(|task| task.state), Some(TaskState::Ready));
    assert_eq!(
        run.task("c").map(|task| task.state),
        Some(TaskState::Pending)
    );
    // Starting a and b directly through the engine proves slot accounting: free slots are 1 when
    // max_concurrent is 2 and two tasks are active.
    let mut run = orch.run(&run.meta.id).expect("load");
    run.meta.config.max_concurrent = 2;
    let now = 100;
    graph::start_dispatch(
        &mut run,
        "a",
        DispatchKind::Worker,
        "/tmp/a",
        "br-a",
        "fake",
        "d1",
        now,
    );
    graph::start_dispatch(
        &mut run,
        "b",
        DispatchKind::Worker,
        "/tmp/b",
        "br-b",
        "fake",
        "d2",
        now,
    );
    assert_eq!(graph::free_slots(&run, 2), 0);
    assert!(graph::next_ready(&run, 0).is_empty());
    let outcome = graph::complete_worker(&mut run, "a", true, Some("a done".to_owned()), now);
    assert_eq!(outcome, graph::Outcome::Passed);
    let changed = graph::refresh_ready(&mut run);
    assert_eq!(changed, vec!["c".to_owned()]);
    assert_eq!(graph::free_slots(&run, 2), 1);
    assert_eq!(graph::next_ready(&run, 4), vec!["c".to_owned()]);
    // Completing c fails the graph only once nothing else can run.
    let outcome = graph::complete_worker(&mut run, "b", false, Some("b broke".to_owned()), now);
    assert_eq!(outcome, graph::Outcome::Retry);
    assert_eq!(run.task("b").map(|task| task.state), Some(TaskState::Ready));
    assert_eq!(run.task("b").map(|task| task.attempts), Some(1));
    graph::refresh_run_state(&mut run);
    assert_eq!(run.state, RunState::Running);
}

#[test]
fn retries_exhaust_and_cancel_dependents() {
    let mut run = lumen_orchestration::model::Run::new(meta("r-retry"));
    let mut task = graph::task_from_spec(&spec("a", &[]), 0, 1, 0);
    task.max_retries = 1;
    let dependent = graph::task_from_spec(&spec("b", &["a"]), 1, 1, 0);
    run.tasks.push(task);
    run.tasks.push(dependent);
    graph::refresh_ready(&mut run);
    assert_eq!(run.task("a").map(|task| task.state), Some(TaskState::Ready));

    graph::start_dispatch(
        &mut run,
        "a",
        DispatchKind::Worker,
        "/w",
        "b",
        "fake",
        "d1",
        1,
    );
    let first = graph::complete_worker(&mut run, "a", false, Some("nope".to_owned()), 2);
    assert_eq!(first, graph::Outcome::Retry);
    assert_eq!(run.task("a").map(|task| task.state), Some(TaskState::Ready));

    graph::start_dispatch(
        &mut run,
        "a",
        DispatchKind::Worker,
        "/w",
        "b",
        "fake",
        "d2",
        3,
    );
    let second = graph::complete_worker(&mut run, "a", false, Some("again".to_owned()), 4);
    assert_eq!(second, graph::Outcome::Failed);
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Failed)
    );
    graph::refresh_ready(&mut run);
    assert_eq!(
        run.task("b").map(|task| task.state),
        Some(TaskState::Cancelled)
    );
    graph::refresh_run_state(&mut run);
    assert_eq!(run.state, RunState::Failed);
}

#[test]
fn gates_tests_then_review_then_pass() {
    let mut run = lumen_orchestration::model::Run::new(meta("r-gates"));
    let mut gates_task = spec("a", &[]);
    gates_task.gates = vec![GateSpec::default_tests(), GateSpec::default_review()];
    run.tasks.push(graph::task_from_spec(&gates_task, 0, 1, 0));
    graph::refresh_ready(&mut run);
    graph::start_dispatch(
        &mut run,
        "a",
        DispatchKind::Worker,
        "/w",
        "b",
        "fake",
        "d1",
        1,
    );
    let outcome = graph::complete_worker(&mut run, "a", true, Some("ok".to_owned()), 2);
    assert!(matches!(
        outcome,
        graph::Outcome::Gate {
            index: 0,
            gate: GateSpec::Tests { .. }
        }
    ));
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Verifying)
    );
    let outcome = graph::complete_gate(&mut run, "a", true, Some("tests ok".to_owned()), 3);
    assert!(matches!(
        outcome,
        graph::Outcome::Gate {
            index: 1,
            gate: GateSpec::Review { .. }
        }
    ));
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Review)
    );
    let outcome = graph::complete_gate(&mut run, "a", true, Some("approved".to_owned()), 4);
    assert_eq!(outcome, graph::Outcome::Passed);
    assert_eq!(
        run.task("a").map(|task| task.state),
        Some(TaskState::Passed)
    );
    graph::refresh_run_state(&mut run);
    assert_eq!(run.state, RunState::Completed);
}

#[test]
fn restart_recovery_requeues_interrupted_dispatch() {
    let dir = TestDir::new("recover");
    let mut orch = Orchestrator::open(&dir);
    let run = orch
        .start_with_specs("goal", None, None, vec![spec("a", &[])], dir.to_path_buf())
        .expect("run");
    let run_id = run.meta.id;
    // Simulate a process that died after dispatching: append the Running snapshot directly.
    let store = Store::new(&dir);
    store
        .with_lock(|store| {
            let mut run = store.load_run(&run_id)?;
            graph::start_dispatch(
                &mut run,
                "a",
                DispatchKind::Worker,
                "/tmp/w",
                "br",
                "fake",
                "d-live",
                50,
            );
            let task = run.task("a").cloned().ok_or("task missing".to_owned())?;
            store.append_event(&run_id, &Event::TaskUpdated { task })?;
            Ok(())
        })
        .expect("simulate crash");
    // A fresh process loads the store and sees the task stuck Running.
    let mut restarted = Orchestrator::open(&dir);
    let loaded = restarted.run(&run_id).expect("load");
    assert_eq!(
        loaded.task("a").map(|task| task.state),
        Some(TaskState::Running)
    );
    let requeued = restarted.recover(&run_id).expect("recover");
    assert_eq!(requeued, vec!["a".to_owned()]);
    let after = restarted.run(&run_id).expect("load after");
    let task = after.task("a").expect("task");
    assert_eq!(task.state, TaskState::Ready);
    assert_eq!(task.attempts, 0);
    assert_eq!(
        task.last_dispatch().map(|dispatch| dispatch.status),
        Some(DispatchStatus::Interrupted)
    );
    // Recovery is recorded in the store, so a second restart does not requeue again.
    let requeued_again = Orchestrator::open(&dir)
        .recover(&run_id)
        .expect("recover again");
    assert!(requeued_again.is_empty());
}

#[test]
fn mailbox_messages_are_ordered_and_marked_read() {
    let dir = TestDir::new("bus");
    let mut orch = Orchestrator::open(&dir);
    let run = orch
        .start_with_specs("goal", None, None, vec![spec("a", &[])], dir.to_path_buf())
        .expect("run");
    let id = run.meta.id;
    let sent = orch
        .send(
            &id,
            "coordinator",
            "a",
            MessageKind::Status,
            "hello",
            "start now",
            None,
        )
        .expect("send");
    assert_eq!(sent.id, "m1");
    let inbox = orch.inbox(&id, "a", false).expect("inbox");
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].subject, "hello");
    let again = orch.inbox(&id, "a", false).expect("inbox again");
    assert!(again.is_empty());
    let peeked = orch.inbox(&id, "a", true).expect("peek");
    assert_eq!(peeked.len(), 1);
    assert!(peeked[0].read);
    assert!(orch.inbox(&id, "b", false).expect("other agent").is_empty());
}

fn http(
    addr: std::net::SocketAddr,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).expect("connect");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let body = body.unwrap_or("");
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if !body.is_empty() {
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).expect("write");
    let mut buffer = Vec::new();
    let _ = stream.read_to_end(&mut buffer);
    let text = String::from_utf8_lossy(&buffer).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    (status, body)
}

#[test]
fn loopback_api_requires_token_and_exposes_orchestration_ops() {
    let dir = TestDir::new("api");
    let mut orch = Orchestrator::open(&dir);
    let run = orch
        .start_with_specs("goal", None, None, vec![spec("a", &[])], dir.to_path_buf())
        .expect("run");
    let id = run.meta.id;
    let handle = server::start_server(&dir, "127.0.0.1", 0).expect("start");
    assert!(server::start_server(&dir, "0.0.0.0", 0).is_err());
    let (status, _) = http(handle.addr, None, "GET", "/health", None);
    assert_eq!(status, 200);
    let (status, _) = http(handle.addr, None, "GET", "/runs", None);
    assert_eq!(status, 401);
    let token = handle.token.clone();
    let (status, body) = http(handle.addr, Some(&token), "GET", "/runs", None);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(&id));
    let send_body = "{\"from\":\"coordinator\",\"to\":\"a\",\"subject\":\"go\",\"body\":\"start\"}";
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "POST",
        &format!("/runs/{id}/send"),
        Some(send_body),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"m1\""));
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "GET",
        &format!("/runs/{id}/inbox?agent=a"),
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("start"));
    let done_body = "{\"task\":\"a\",\"status\":\"ok\",\"summary\":\"through api\"}";
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "POST",
        &format!("/runs/{id}/done"),
        Some(done_body),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"passed\""));
    // Permission requests: coordinator answers follow the setting, over HTTP too.
    let ask = "{\"task\":\"a\",\"action\":\"ls /etc\",\"reason\":\"look\"}";
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "POST",
        &format!("/runs/{id}/permissions"),
        Some(ask),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"p1\""), "{body}");
    let approve = "{\"allow\":true,\"reason\":\"read only\"}";
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "POST",
        &format!("/runs/{id}/permissions/p1"),
        Some(approve),
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("approvals are off"), "{body}");
    let store = Store::new(&dir);
    let mut config = store.load_config();
    config.coordinator_approvals = true;
    store.save_config(&config).expect("save config");
    let (status, body) = http(
        handle.addr,
        Some(&token),
        "POST",
        &format!("/runs/{id}/permissions/p1"),
        Some(approve),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"allowed\""), "{body}");
    let endpoint = Store::new(&dir).read_api_endpoint().expect("api.json");
    assert!(endpoint.url.starts_with("http://127.0.0.1:"));
    handle.shutdown();
    assert!(Store::new(&dir).read_api_endpoint().is_none());
}

#[test]
fn mcp_stdio_lists_tools_and_calls_orchestration_ops() {
    let dir = TestDir::new("mcp");
    let mut input = Vec::new();
    let lines = [
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}).to_string(),
        serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}).to_string(),
        serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"orchestrate_start","arguments":{"goal":"mcp goal","plan":{"tasks":[{"id":"t1","title":"one","prompt":"do it"}]}}}}).to_string(),
        serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"orchestrate_status","arguments":{}}}).to_string(),
        serde_json::json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"orchestrate_send","arguments":{"run":"latest","from":"coordinator","to":"t1","subject":"hi","body":"there"}}}).to_string(),
    ];
    for line in &lines {
        input.extend_from_slice(line.as_bytes());
        input.push(b'\n');
    }
    let mut output = Vec::new();
    mcp::serve(&dir, input.as_slice(), &mut output).expect("serve");
    let text = String::from_utf8(output).expect("utf8");
    let responses: Vec<serde_json::Value> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(responses.len(), 5, "{text}");
    assert_eq!(
        responses[0]["result"]["protocolVersion"],
        serde_json::json!("2025-06-18")
    );
    let tools = responses[1]["result"]["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for expected in [
        "orchestrate_start",
        "orchestrate_status",
        "orchestrate_send",
        "orchestrate_inbox",
        "orchestrate_done",
        "orchestrate_tick",
        "orchestrate_gate",
        "orchestrate_request_permission",
        "orchestrate_decide_permission",
        "orchestrate_permissions",
    ] {
        assert!(names.contains(&expected), "missing {expected} in {names:?}");
    }
    let started: serde_json::Value = serde_json::from_str(
        responses[2]["result"]["content"][0]["text"]
            .as_str()
            .expect("text"),
    )
    .expect("started json");
    assert_eq!(started["tasks"], serde_json::json!(1));
    assert!(
        responses[3]["result"]["content"][0]["text"]
            .as_str()
            .expect("status")
            .contains("\"t1\"")
    );
    // "latest" is not a run id: the tool returns a JSON-RPC error for the unknown run.
    assert!(responses[4].get("error").is_some());
}

#[test]
fn a_2026_07_28_client_is_served_without_a_handshake() {
    let dir = TestDir::new("mcp-modern");
    let meta = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let old = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2099-01-01",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let mut input = Vec::new();
    for (id, method, params) in [
        (1, "server/discover", serde_json::json!({"_meta": meta})),
        (2, "tools/list", serde_json::json!({"_meta": meta})),
        (
            3,
            "tools/call",
            serde_json::json!({"_meta": meta, "name": "orchestrate_list", "arguments": {}}),
        ),
        (4, "tools/list", serde_json::json!({"_meta": old})),
    ] {
        let line = serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        input.extend_from_slice(format!("{line}\n").as_bytes());
    }
    let mut output = Vec::new();
    mcp::serve(&dir, input.as_slice(), &mut output).expect("serve");
    let replies: Vec<serde_json::Value> = String::from_utf8(output)
        .expect("utf8")
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(replies.len(), 4);
    for reply in &replies[..3] {
        assert_eq!(reply["result"]["resultType"], "complete", "{reply}");
    }
    assert_eq!(replies[0]["result"]["supportedVersions"][0], "2026-07-28");
    assert!(
        replies[1]["result"]["ttlMs"]
            .as_u64()
            .is_some_and(|ttl| ttl > 0)
    );
    assert_eq!(replies[1]["result"]["cacheScope"], "private");
    assert_eq!(replies[3]["error"]["code"], -32022);
}

#[test]
fn plan_parsing_accepts_fences_gate_labels_and_test_commands() {
    let output = "Here is the plan:\n```json\n{\"tasks\":[{\"id\":\"a\",\"title\":\"A\",\"prompt\":\"do a\",\"gate\":\"tests\",\"test_command\":\"cargo test -p lumen\"},{\"id\":\"b\",\"title\":\"B\",\"prompt\":\"do b\",\"deps\":[\"a\"],\"gate\":\"review\"}]}\n```\n";
    let config = OrchestrationConfig::default();
    let tasks = lumen_orchestration::parse_plan(output, &config).expect("plan");
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].deps.len(), 0);
    match &tasks[0].gates[0] {
        GateSpec::Tests { command } => {
            assert_eq!(
                command,
                &vec![
                    "cargo".to_owned(),
                    "test".to_owned(),
                    "-p".to_owned(),
                    "lumen".to_owned()
                ]
            );
        }
        other => panic!("unexpected gate {other:?}"),
    }
    assert!(matches!(tasks[1].gates[0], GateSpec::Review { .. }));
    assert_eq!(tasks[1].deps, vec!["a".to_owned()]);
    // Default gates apply when the plan names none.
    let mut with_defaults = config;
    with_defaults.default_tests_gate = true;
    with_defaults.default_review_gate = true;
    let tasks = lumen_orchestration::parse_plan(
        "{\"tasks\":[{\"id\":\"a\",\"title\":\"A\",\"prompt\":\"do a\"}]}",
        &with_defaults,
    )
    .expect("default gates");
    assert_eq!(tasks[0].gates.len(), 2);
}

#[cfg(unix)]
#[test]
fn cancelling_from_another_process_kills_the_running_worker() {
    let dir = TestDir::new("cancel");
    let mut orch = Orchestrator::open(&dir);
    let mut config = orch.config().clone();
    config.worker_agent.program = "/bin/sh".to_owned();
    // The prompt becomes `$0`; the worker would write `late` after two seconds.
    config.worker_agent.args = vec!["-c".to_owned(), "sleep 2; : > late".to_owned()];
    orch.save_config(config).expect("config");
    let run = orch
        .start_with_specs("goal", None, None, vec![spec("a", &[])], dir.to_path_buf())
        .expect("run");
    let run_id = run.meta.id;
    orch.tick(&run_id).expect("dispatch");
    Orchestrator::open(&dir)
        .cancel(&run_id, None)
        .expect("cancel");
    let started = std::time::Instant::now();
    while !orch.live_runs().is_empty() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
        orch.poll(&run_id).expect("poll");
    }
    assert!(started.elapsed() < Duration::from_millis(1_800));
    assert!(!dir.join("late").exists());
    let task = orch.run(&run_id).expect("run").task("a").cloned();
    assert_eq!(task.map(|task| task.state), Some(TaskState::Cancelled));
}

#[test]
fn a_retried_task_runs_again_with_what_it_had_blocked() {
    let dir = TestDir::new("retry");
    let mut orch = Orchestrator::open(&dir);
    let run = orch
        .start_with_specs(
            "goal",
            None,
            None,
            vec![spec("a", &[]), spec("b", &["a"]), spec("c", &[])],
            dir.to_path_buf(),
        )
        .expect("run");
    let id = run.meta.id;
    assert!(orch.retry(&id, "a").is_err(), "a has not ended");
    assert!(orch.retry(&id, "nope").is_err());
    let cancelled = orch.cancel(&id, None).expect("cancel");
    assert_eq!(cancelled.state, RunState::Cancelled);
    assert!(orch.store().cancel_requested(&id, "a"));
    assert!(orch.retry(&id, "b").is_err(), "b still waits for a");
    let run = orch.retry(&id, "a").expect("retry");
    assert!(!orch.store().cancel_requested(&id, "a"));
    let state = |id: &str| run.task(id).map(|task| task.state);
    assert_eq!(state("a"), Some(TaskState::Ready));
    assert_eq!(state("c"), Some(TaskState::Cancelled));
    assert_eq!(run.state, RunState::Running);
    assert!(!run.cancelled);
    let stored = orch.run(&id).expect("load");
    assert_eq!(
        stored.task("a").map(|task| task.state),
        Some(TaskState::Ready)
    );

    // A dependency failure elsewhere takes the dependents with it, and the retry gives them back.
    let mut run = stored;
    run.task_mut("a").expect("a").max_retries = 0;
    run.task_mut("a").expect("a").attempts = 1;
    run.task_mut("a").expect("a").state = TaskState::Running;
    graph::complete_worker(&mut run, "a", false, None, 1);
    if let Some(task) = run.task_mut("b") {
        task.state = TaskState::Pending;
    }
    graph::refresh_ready(&mut run);
    assert_eq!(
        run.task("b").map(|task| task.state),
        Some(TaskState::Cancelled)
    );
    let changed = graph::retry_task(&mut run, "a").expect("retry");
    assert!(changed.contains(&"b".to_owned()), "{changed:?}");
    assert_eq!(
        run.task("b").map(|task| task.state),
        Some(TaskState::Pending)
    );
    assert_eq!(run.task("a").map(|task| task.attempts), Some(0));
}

#[test]
fn mcp_stdio_answers_a_batch_with_a_batch() {
    let dir = TestDir::new("mcp-batch");
    let batch = serde_json::json!([
        {"jsonrpc":"2.0","method":"notifications/initialized"},
        {"jsonrpc":"2.0","id":1,"method":"ping"},
        {"jsonrpc":"2.0","id":2,"method":"tools/list"},
    ]);
    let mut output = Vec::new();
    mcp::serve(&dir, format!("{batch}\n").as_bytes(), &mut output).expect("serve");
    let reply: serde_json::Value = serde_json::from_slice(&output).expect("one line");
    let ids: Vec<i64> = reply
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|response| response["id"].as_i64())
        .collect();
    assert_eq!(ids, [1, 2]);
}
