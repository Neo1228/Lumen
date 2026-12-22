//! Per-agent ACP behaviour and the cost of resumed sessions, against in-process fake agents.

use std::sync::Arc;

use serde_json::{Value, json};

use super::acp::{run, run_with};
use super::acp_quirks::{self};
use super::testkit::{FakeAgent, collect, connect, request};
use crate::types::{AgentSession, ChatEvent, HarnessMode};

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn update(agent: &mut FakeAgent, session: &str, update: Value) {
    agent.send(json!({
        "jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": session, "update": update}
    }));
}

fn cost(amount: f64) -> Value {
    json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200000,
        "cost": {"amount": amount, "currency": "USD"}})
}

fn usage_cost(events: &[ChatEvent]) -> Option<f64> {
    events.iter().find_map(|event| match event {
        ChatEvent::Usage { cost_usd, .. } => Some(*cost_usd),
        _ => None,
    })
}

/// A resumed session whose agent reports `cumulative` during the turn.
fn resumed_turn(
    base: Option<f64>,
    cumulative: f64,
    load: bool,
    replayed: Option<f64>,
) -> (Option<f64>, Option<f64>) {
    let wire = connect(move |mut agent| {
        let init = agent.expect_method("initialize");
        let caps = if load {
            json!({"loadSession": true})
        } else {
            json!({"sessionCapabilities": {"resume": {}}})
        };
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": caps}),
        );
        let method = if load {
            "session/load"
        } else {
            "session/resume"
        };
        let opened = agent.expect_method(method);
        if let Some(amount) = replayed {
            // A load replays the whole conversation, usage updates included.
            update(&mut agent, "sess_old", cost(amount));
        }
        answer(&mut agent, &opened["id"], json!({}));
        let prompt = agent.expect_method("session/prompt");
        update(&mut agent, "sess_old", cost(cumulative));
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
    });
    let mut req = request(HarnessMode::Build, None);
    let slot = Arc::new(AgentSession::resumed(Some("sess_old".into()), base));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).expect("turn");
    (usage_cost(&events), slot.cost())
}

#[test]
fn a_fresh_session_charges_its_whole_cost_and_records_it() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        );
        let new = agent.expect_method("session/new");
        answer(&mut agent, &new["id"], json!({"sessionId": "s1"}));
        let prompt = agent.expect_method("session/prompt");
        update(&mut agent, "s1", cost(0.045));
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
    });
    let mut req = request(HarnessMode::Build, None);
    let slot = Arc::new(AgentSession::new(None));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).expect("turn");
    assert_eq!(usage_cost(&events), Some(0.045));
    assert_eq!(slot.cost(), Some(0.045));
}

#[test]
fn a_resumed_session_charges_only_what_the_turn_added() {
    let (charged, recorded) = resumed_turn(Some(0.10), 0.13, false, None);
    assert!((charged.expect("usage") - 0.03).abs() < 1e-9, "{charged:?}");
    assert_eq!(recorded, Some(0.13));
}

#[test]
fn a_failed_resume_starts_a_new_session_from_zero() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        );
        let resume = agent.expect_method("session/resume");
        agent.send(json!({"jsonrpc": "2.0", "id": resume["id"], "error": {"code": -32002, "message": "gone"}}));
        let new = agent.expect_method("session/new");
        answer(&mut agent, &new["id"], json!({"sessionId": "fresh"}));
        let prompt = agent.expect_method("session/prompt");
        update(&mut agent, "fresh", cost(0.02));
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
    });
    let mut req = request(HarnessMode::Build, None);
    let slot = Arc::new(AgentSession::resumed(Some("old".into()), Some(5.0)));
    req.agent_session = Some(Arc::clone(&slot));
    let mut events = Vec::new();
    run(wire, "Fake", &req, &mut collect(&mut events)).expect("turn");
    assert_eq!(usage_cost(&events), Some(0.02));
    assert_eq!(slot.cost(), Some(0.02));
}

/// Handshake that hands out `config_options` with the session.
fn droid_session(
    agent: &mut FakeAgent,
    current: &str,
    reply_current: &str,
) -> (Value, Option<Value>) {
    let init = agent.expect_method("initialize");
    answer(
        agent,
        &init["id"],
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    let new = agent.expect_method("session/new");
    let options = json!([{
        "id": "autonomy", "category": "mode", "type": "select", "currentValue": current,
        "options": [{"value": "normal"}, {"value": "auto-medium"}, {"value": "auto-high"}]
    }]);
    answer(
        agent,
        &new["id"],
        json!({"sessionId": "d1", "configOptions": options}),
    );
    // The next request is either the permission write or the prompt.
    let next = loop {
        let message = agent.read().expect("client message");
        if message.get("method").is_some() {
            break message;
        }
    };
    if next["method"] == "session/set_config_option" {
        let reply = json!([{
            "id": "autonomy", "category": "mode", "type": "select", "currentValue": reply_current,
            "options": [{"value": "normal"}, {"value": "auto-medium"}, {"value": "auto-high"}]
        }]);
        answer(agent, &next["id"], json!({"configOptions": reply}));
        let prompt = agent.expect_method("session/prompt");
        answer(agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        return (prompt, Some(next));
    }
    answer(agent, &next["id"], json!({"stopReason": "end_turn"}));
    (next, None)
}

#[test]
fn droid_full_access_sets_its_autonomy_option_and_checks_the_reply() {
    // A channel, not a shared slot: `run_with` can return before the agent thread stores the write.
    let (sink, seen) = std::sync::mpsc::channel();
    let wire = connect(move |mut agent| {
        let (_, write) = droid_session(&mut agent, "normal", "auto-high");
        let _ = sink.send(write);
    });
    let mut events = Vec::new();
    run_with(
        wire,
        "Droid",
        acp_quirks::for_agent("droid"),
        &|_| false,
        &request(HarnessMode::Full, None),
        &mut collect(&mut events),
    )
    .expect("turn");
    let write = seen
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("agent thread")
        .expect("set_config_option");
    assert_eq!(write["params"]["sessionId"], "d1");
    assert_eq!(write["params"]["configId"], "autonomy");
    assert_eq!(write["params"]["value"], "auto-high");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ChatEvent::Status(s) if s.contains("did not confirm"))),
        "{events:?}"
    );
}

#[test]
fn droid_reports_a_level_it_did_not_confirm_and_keeps_going() {
    let wire = connect(|mut agent| {
        droid_session(&mut agent, "normal", "normal");
    });
    let mut events = Vec::new();
    run_with(
        wire,
        "Droid",
        acp_quirks::for_agent("droid"),
        &|_| false,
        &request(HarnessMode::Full, None),
        &mut collect(&mut events),
    )
    .expect("turn");
    assert!(
        events.iter().any(
            |e| matches!(e, ChatEvent::Status(s) if s.contains("did not confirm the auto-high"))
        ),
        "{events:?}"
    );
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
}

#[test]
fn grok_authenticates_with_the_key_when_one_is_set_and_otherwise_the_cached_login() {
    for (key_set, expected) in [(true, "xai.api_key"), (false, "cached_token")] {
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            answer(
                &mut agent,
                &init["id"],
                json!({"protocolVersion": 1, "agentCapabilities": {},
                "authMethods": [{"id": "oauth"}, {"id": "cached_token"}, {"id": "xai.api_key"}]}),
            );
            let first = agent.expect_method("session/new");
            agent.send(json!({"jsonrpc": "2.0", "id": first["id"], "error": {"code": -32000, "message": "auth_required"}}));
            let auth = agent.expect_method("authenticate");
            assert_eq!(auth["params"]["methodId"], expected);
            answer(&mut agent, &auth["id"], json!({}));
            let second = agent.expect_method("session/new");
            answer(&mut agent, &second["id"], json!({"sessionId": "g1"}));
            let prompt = agent.expect_method("session/prompt");
            answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        });
        let mut events = Vec::new();
        run_with(
            wire,
            "Grok",
            acp_quirks::for_agent("grok"),
            &move |name| key_set && name == "XAI_API_KEY",
            &request(HarnessMode::Build, None),
            &mut collect(&mut events),
        )
        .expect("turn");
    }
}
