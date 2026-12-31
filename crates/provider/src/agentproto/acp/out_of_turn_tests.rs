//! `session/options` and `session/set_title` against in-process fake agents.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

use super::{initialize, launch_stamp, session_options, set_title};
use crate::agentproto::acp::AcpAgent;
use crate::agentproto::acp::calls::{AgentCalls, RunningCall};
use crate::agentproto::acp_quirks::Quirks;
use crate::agentproto::testkit::{FakeAgent, connect};

fn call() -> RunningCall {
    AgentCalls::default().begin().expect("open")
}

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn handshake(agent: &mut FakeAgent, session_capabilities: Value) {
    let init = agent.expect_method("initialize");
    answer(
        agent,
        &init["id"],
        json!({"protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": session_capabilities}}),
    );
}

#[test]
fn options_are_asked_before_any_session_exists() {
    let mut wire = connect(|mut agent| {
        handshake(&mut agent, json!({"options": {}}));
        let asked = agent.expect_method("session/options");
        assert_eq!(asked["params"], json!({"cwd": "/work"}));
        answer(
            &mut agent,
            &asked["id"],
            json!({"configOptions": [
                {"id": "m", "name": "Model", "category": "model", "type": "select",
                 "currentValue": "model-1", "options": [{"value": "model-1", "name": "Model 1"}]},
                {"id": "f", "name": "Fast", "category": "speed", "type": "boolean",
                 "currentValue": false}
            ]}),
        );
    });
    let caps = initialize(&mut wire, &call()).expect("initialize");
    let found = session_options(&mut wire, &call(), &caps, Path::new("/work")).expect("answer");
    assert_eq!(found.models[0].id, "model-1");
    assert_eq!(found.speed, Some(false));
}

#[test]
fn a_rename_reaches_an_agent_that_takes_titles() {
    let mut wire = connect(|mut agent| {
        handshake(&mut agent, json!({"title": {}}));
        let renamed = agent.expect_method("session/set_title");
        assert_eq!(
            renamed["params"],
            json!({"sessionId": "s1", "title": "Fix login"})
        );
        answer(&mut agent, &renamed["id"], json!({"title": "Fix login"}));
    });
    let caps = initialize(&mut wire, &call()).expect("initialize");
    assert!(set_title(&mut wire, &call(), &caps, "s1", "Fix login"));
}

#[test]
fn neither_method_is_called_without_its_capability() {
    let (seen, asked) = mpsc::channel();
    let mut wire = connect(move |mut agent| {
        handshake(&mut agent, json!({}));
        // A call that should not come is answered, so only this list can tell.
        while let Some(message) = agent.read() {
            answer(&mut agent, &message["id"], json!({}));
            let _ = seen.send(message["method"].clone());
        }
    });
    let caps = initialize(&mut wire, &call()).expect("initialize");
    let found = session_options(&mut wire, &call(), &caps, Path::new("/work")).expect("answer");
    assert!(found.models.is_empty());
    assert!(!set_title(&mut wire, &call(), &caps, "s1", "Fix login"));
    drop(wire);
    // The channel closes once the agent has read everything the client wrote.
    let methods: Vec<Value> = asked.into_iter().collect();
    assert!(methods.is_empty(), "{methods:?}");
}

fn agent(command: PathBuf, args: &[&str], env: &[(&str, &str)]) -> AcpAgent {
    AcpAgent {
        label: "Stand-in".to_owned(),
        command,
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: env
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
        quirks: Quirks::NONE,
    }
}

#[test]
fn another_command_argument_or_variable_is_another_program() {
    let program = PathBuf::from("/opt/npx");
    let stamp = launch_stamp(&agent(program.clone(), &["one"], &[("KEY", "secret-1")]));
    assert_eq!(
        stamp,
        launch_stamp(&agent(program.clone(), &["one"], &[("KEY", "secret-1")]))
    );
    assert!(!stamp.contains("secret-1"), "{stamp}");
    for other in [
        agent(
            PathBuf::from("/opt/other"),
            &["one"],
            &[("KEY", "secret-1")],
        ),
        agent(program.clone(), &["two"], &[("KEY", "secret-1")]),
        agent(program.clone(), &["one"], &[("KEY", "secret-2")]),
        agent(program.clone(), &["one"], &[]),
        agent(program, &["one", "KEY", "secret-1"], &[]),
    ] {
        assert_ne!(stamp, launch_stamp(&other), "{other:?}");
    }
}

#[test]
fn a_closing_window_starts_no_agent_and_waits_for_none() {
    let calls = AgentCalls::default();
    let running = calls.begin().expect("open");
    assert!(!running.stopped());
    assert!(!calls.end(Duration::from_millis(1)), "one is left");
    assert!(running.stopped());
    assert!(calls.begin().is_none());
    drop(running);
    assert!(calls.end(Duration::from_secs(60)));
}

/// An agent that answers nothing and ignores a closed input is gone when `end` returns.
#[cfg(unix)]
#[test]
fn stopping_ends_an_agent_that_hangs() {
    use super::probe;
    use lumen_common::testutil::{TestDir, wait_for};

    let dir = TestDir::new("acp-call-stop");
    let script = "trap '' HUP TERM; echo $$ > pid.new; mv pid.new pid; while :; do sleep 1; done";
    let hanging = agent(PathBuf::from("/bin/sh"), &["-c", script], &[]);
    let calls = AgentCalls::default();
    let asked = {
        let (calls, dir) = (calls.clone(), dir.to_path_buf());
        std::thread::spawn(move || probe(&hanging, &dir, &calls).is_none())
    };
    wait_for("the agent to start", || dir.join("pid").exists());
    let pid = std::fs::read_to_string(dir.join("pid")).expect("pid");
    let alive = || {
        let status = lumen_common::proc::command("/bin/kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status();
        status.expect("kill").success()
    };
    assert!(alive());
    assert!(calls.end(Duration::from_secs(60)));
    assert!(!alive(), "the agent outlived the window");
    assert!(asked.join().expect("thread"));
}
