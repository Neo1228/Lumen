//! `session/options` and `session/set_title` against in-process fake agents.

use std::path::Path;

use serde_json::{Value, json};

use super::{initialize, session_options, set_title};
use crate::agentproto::testkit::{FakeAgent, connect};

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
    let caps = initialize(&mut wire).expect("initialize");
    let found = session_options(&mut wire, &caps, Path::new("/work")).expect("answer");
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
    let caps = initialize(&mut wire).expect("initialize");
    assert!(set_title(&mut wire, &caps, "s1", "Fix login"));
}

#[test]
fn neither_method_is_called_without_its_capability() {
    let mut wire = connect(|mut agent| {
        handshake(&mut agent, json!({}));
        assert!(agent.read().is_none(), "nothing follows");
    });
    let caps = initialize(&mut wire).expect("initialize");
    let found = session_options(&mut wire, &caps, Path::new("/work")).expect("answer");
    assert!(found.models.is_empty());
    assert!(!set_title(&mut wire, &caps, "s1", "Fix login"));
}
