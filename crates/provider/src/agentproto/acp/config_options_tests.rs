//! Config options and the sign-in check against in-process fake agents.

use serde_json::{Value, json};

use super::{offered, speed_change};
use crate::agentproto::acp::run;
use crate::agentproto::testkit::{FakeAgent, collect, connect, request};
use crate::types::HarnessMode;
use lumen_common::testutil::TestDir;

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn options(model: &str, fast: bool) -> Value {
    json!([
        {"id": "m", "name": "Model", "category": "model", "type": "select", "currentValue": model,
         "options": [{"group": "g", "name": "G", "options": [
             {"value": "model-1", "name": "Model 1"}, {"value": "model-2", "name": "Model 2"}
         ]}]},
        {"id": "f", "name": "Fast", "category": "speed", "type": "boolean", "currentValue": fast}
    ])
}

fn initialize(agent: &mut FakeAgent, caps: Value) {
    let init = agent.expect_method("initialize");
    let session = &init["params"]["clientCapabilities"]["session"];
    assert_eq!(session["configOptions"]["boolean"], json!({}));
    answer(
        agent,
        &init["id"],
        json!({"protocolVersion": 1, "agentCapabilities": caps, "authMethods": []}),
    );
}

#[test]
fn models_and_the_speed_option_are_read_from_config_options() {
    let found = offered(&options("model-1", true));
    let ids: Vec<&str> = found.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["model-1", "model-2"]);
    assert_eq!(found.speed, Some(true));

    // A select runs from slowest to fastest; one value is no switch.
    let select = |current: &str, values: &[&str]| {
        let values: Vec<Value> = values.iter().map(|v| json!({"value": v})).collect();
        json!([{"id": "s", "category": "speed", "type": "select",
            "currentValue": current, "options": values}])
    };
    let three = select("normal", &["slow", "normal", "fast"]);
    assert_eq!(offered(&three).speed, Some(false));
    assert_eq!(
        speed_change(&three, true),
        Some(json!({"configId": "s", "value": "fast"}))
    );
    assert_eq!(speed_change(&three, false), None);
    assert_eq!(offered(&select("only", &["only"])).speed, None);
    assert_eq!(
        speed_change(&options("model-1", false), true),
        Some(json!({"configId": "f", "type": "boolean", "value": true}))
    );
    assert_eq!(offered(&json!(null)), super::Offered::default());
}

#[test]
fn a_turn_sets_the_chosen_model_and_speed_through_config_options() {
    let data = TestDir::new("acp-speed");
    crate::set_fast_switch(&data, "acp-speed-test", true).expect("save");
    let wire = connect(|mut agent| {
        initialize(&mut agent, json!({}));
        let new = agent.expect_method("session/new");
        answer(
            &mut agent,
            &new["id"],
            json!({"sessionId": "s1", "configOptions": options("model-1", false)}),
        );
        let model = agent.expect_method("session/set_config_option");
        assert_eq!(
            model["params"],
            json!({"sessionId": "s1", "configId": "m", "value": "model-2"})
        );
        answer(
            &mut agent,
            &model["id"],
            json!({"configOptions": options("model-2", false)}),
        );
        let speed = agent.expect_method("session/set_config_option");
        assert_eq!(speed["params"]["configId"], "f");
        assert_eq!(speed["params"]["type"], "boolean");
        assert_eq!(speed["params"]["value"], true);
        answer(
            &mut agent,
            &speed["id"],
            json!({"configOptions": options("model-2", true)}),
        );
        let prompt = agent.expect_method("session/prompt");
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
    });
    let mut req = request(HarnessMode::Build, None);
    req.provider = "acp-speed-test".into();
    req.model = "model-2".into();
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).expect("turn");
    assert_eq!(crate::fast_switch("acp-speed-test"), Some(true));
}

#[test]
fn a_signed_out_agent_is_told_before_a_session_is_opened() {
    let wire = connect(|mut agent| {
        initialize(&mut agent, json!({"auth": {"status": {}}}));
        let status = agent.expect_method("auth/status");
        answer(
            &mut agent,
            &status["id"],
            json!({"state": "unauthenticated"}),
        );
        assert!(agent.read().is_none(), "nothing follows");
    });
    let req = request(HarnessMode::Build, None);
    let mut events = Vec::new();
    let err = run(wire, "Fake", &req, &mut collect(&mut events)).expect_err("signed out");
    assert!(
        err.to_string().contains("needs you to sign in first"),
        "{err}"
    );
}
