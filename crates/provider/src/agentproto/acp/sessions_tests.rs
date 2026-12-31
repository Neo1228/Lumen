//! Opt-in ACP v1 updates and per-turn tokens. Every agent message here is composed after the
//! ACP v1 specification, not recorded from a run.

use serde_json::{Value, json};

use lumen_common::ToolStatus;

use super::run;
use crate::agentproto::testkit::{FakeAgent, collect, connect, request};
use crate::types::{ChatEvent, HarnessMode, ToolActivity};

fn answer(agent: &mut FakeAgent, id: &Value, result: Value) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn update(agent: &mut FakeAgent, session: &str, update: Value) {
    agent.send(json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": session, "update": update}}));
}

/// Run one turn in which the agent sends `updates` and then answers with `response`.
fn turn(updates: Vec<(&'static str, Value)>, response: Value) -> Vec<ChatEvent> {
    let wire = connect(move |mut agent| {
        let init = agent.expect_method("initialize");
        let caps = &init["params"]["clientCapabilities"];
        assert_eq!(
            caps["session"],
            json!({"notices": {}, "compaction": {}, "configOptions": {"boolean": {}}})
        );
        assert_eq!(caps["plan"], json!({}));
        assert_eq!(caps["subagents"], json!({}));
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        );
        let new = agent.expect_method("session/new");
        answer(&mut agent, &new["id"], json!({"sessionId": "main"}));
        let prompt = agent.expect_method("session/prompt");
        for (session, sent) in updates {
            update(&mut agent, session, sent);
        }
        answer(&mut agent, &prompt["id"], response);
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    events
}

fn end() -> Value {
    json!({"stopReason": "end_turn"})
}

fn last_row(events: &[ChatEvent], id: &str) -> ToolActivity {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            ChatEvent::Tool(tool) if tool.id == id => Some(tool.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no row {id} in {events:?}"))
}

fn usage(events: &[ChatEvent]) -> Vec<(u64, u64, u64)> {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                ..
            } => Some((*input_tokens, *output_tokens, *cached_input_tokens)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_turn_reports_the_tokens_of_its_answer_and_not_the_context_size() {
    let context = json!({"sessionUpdate": "usage_update", "used": 90000, "size": 200000});
    let measured = turn(
        vec![("main", context.clone())],
        json!({"stopReason": "end_turn", "usage": {"inputTokens": 500, "outputTokens": 40,
            "cachedReadTokens": 100, "totalTokens": 540}}),
    );
    assert_eq!(usage(&measured), [(500, 40, 100)]);
    // Neither field: not measured, so nothing is reported.
    assert_eq!(usage(&turn(vec![("main", context)], end())), []);
}

#[test]
fn notices_compaction_and_plans_update_their_rows() {
    let events = turn(
        vec![
            (
                "main",
                json!({"sessionUpdate": "notice", "severity": "warning",
                "title": "MCP server unavailable", "description": "Continuing without it."}),
            ),
            (
                "main",
                json!({"sessionUpdate": "compaction_update", "compactionId": "c1",
                "status": "in_progress"}),
            ),
            (
                "main",
                json!({"sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
                "content": {"type": "text", "text": "kept: the schema work"}}),
            ),
            (
                "main",
                json!({"sessionUpdate": "compaction_update", "compactionId": "c1",
                "status": "completed"}),
            ),
            (
                "main",
                json!({"sessionUpdate": "plan_update", "plan": {"type": "items",
                "planId": "p1", "entries": [{"content": "Read", "priority": "high",
                "status": "completed"}]}}),
            ),
            (
                "main",
                json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown",
                "planId": "p2", "content": "## Steps"}}),
            ),
            (
                "main",
                json!({"sessionUpdate": "plan_removed", "planId": "p2"}),
            ),
        ],
        end(),
    );
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Status(text)
        if text == "MCP server unavailable: Continuing without it.")));
    let compaction = last_row(&events, "compaction/c1");
    assert_eq!(compaction.status, ToolStatus::Done);
    assert_eq!(compaction.result, "kept: the schema work");
    let items = last_row(&events, "plan/p1");
    assert_eq!(
        (items.status, items.result.as_str()),
        (ToolStatus::Done, "[x] Read")
    );
    assert_eq!(last_row(&events, "plan/p2").result, "Plan removed");
}

#[test]
fn child_sessions_are_listed_under_their_own_row() {
    let events = turn(
        vec![
            (
                "main",
                json!({"sessionUpdate": "subagent_update", "sessionId": "kid",
                "title": "Test investigator", "state": {"state": "running"}}),
            ),
            (
                "kid",
                json!({"sessionUpdate": "tool_call", "toolCallId": "call_1",
                "title": "Run tests", "kind": "execute", "status": "completed"}),
            ),
            (
                "kid",
                json!({"sessionUpdate": "agent_message_chunk", "messageId": "m1",
                "content": {"type": "text", "text": "two failures"}}),
            ),
            (
                "kid",
                json!({"sessionUpdate": "plan", "entries": [{"content": "child only",
                "priority": "low", "status": "pending"}]}),
            ),
            (
                "main",
                json!({"sessionUpdate": "subagent_update", "sessionId": "kid",
                "state": {"state": "idle", "stopReason": "end_turn"}}),
            ),
        ],
        end(),
    );
    let child = last_row(&events, "session/kid");
    assert_eq!(child.status, ToolStatus::Done);
    assert_eq!(child.detail, "Test investigator");
    assert_eq!(last_row(&events, "kid/call_1").parent, "session/kid");
    assert_eq!(
        last_row(&events, "session/kid/text1").result,
        "two failures"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ChatEvent::Tool(t) if t.name == "plan"))
    );
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::Delta(_))));
}

#[test]
fn a_child_still_working_is_heard_after_the_parents_answer() {
    let wire = connect(|mut agent| {
        let init = agent.expect_method("initialize");
        answer(
            &mut agent,
            &init["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        );
        let new = agent.expect_method("session/new");
        answer(&mut agent, &new["id"], json!({"sessionId": "main"}));
        let prompt = agent.expect_method("session/prompt");
        update(
            &mut agent,
            "main",
            json!({"sessionUpdate": "subagent_update",
            "sessionId": "kid", "state": {"state": "running"}}),
        );
        answer(&mut agent, &prompt["id"], json!({"stopReason": "end_turn"}));
        update(
            &mut agent,
            "kid",
            json!({"sessionUpdate": "tool_call", "toolCallId": "late",
            "title": "Finish", "kind": "read", "status": "completed"}),
        );
        update(
            &mut agent,
            "main",
            json!({"sessionUpdate": "subagent_update",
            "sessionId": "kid", "state": {"state": "idle"}}),
        );
        // Keep the pipe open until the client hangs up.
        while agent.read().is_some() {}
    });
    let mut events = Vec::new();
    run(
        wire,
        "Fake",
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    assert_eq!(last_row(&events, "kid/late").parent, "session/kid");
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
}
