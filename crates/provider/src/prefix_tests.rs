use serde_json::json;

use super::*;
use crate::types::ChatMessage;

fn said(role: Role, content: &str) -> ChatMessage {
    ChatMessage {
        role,
        content: content.to_owned(),
        images: Vec::new(),
    }
}

fn request(messages: &[&str]) -> ChatRequest {
    ChatRequest {
        provider: "anthropic".to_owned(),
        model: "claude-sonnet-5-6".to_owned(),
        system: "Be brief.".to_owned(),
        messages: messages.iter().map(|text| said(Role::User, text)).collect(),
        ..ChatRequest::for_test()
    }
}

fn tools(names: &[&str]) -> Value {
    Value::Array(names.iter().map(|name| json!({"name": name})).collect())
}

/// One turn of `conversation` that sends one request at `at`.
fn turn(
    conversation: &str,
    request: &ChatRequest,
    tools: &Value,
    at: Instant,
) -> Option<CacheBreakCause> {
    in_conversation(conversation, || PrefixWatch::new(request))
        .and_then(|watch| watch.compare(request, tools, &[], at))
        .map(|(cause, _)| cause)
}

#[test]
fn every_cause_is_named_once_and_an_appended_history_is_no_break() {
    let id = "causes";
    let now = Instant::now();
    let both = tools(&["a", "b"]);
    let mut next = request(&["one"]);
    assert_eq!(
        turn(id, &next, &both, now),
        Some(CacheBreakCause::FirstRequest)
    );
    next.messages.push(said(Role::Assistant, "done"));
    next.messages.push(said(Role::User, "two"));
    assert_eq!(turn(id, &next, &both, now), None);

    next.model = "claude-opus-5-6".to_owned();
    assert_eq!(
        turn(id, &next, &both, now),
        Some(CacheBreakCause::ModelChanged)
    );
    // The same tools in another order are another prefix.
    let swapped = tools(&["b", "a"]);
    assert_eq!(
        turn(id, &next, &swapped, now),
        Some(CacheBreakCause::ToolsChanged)
    );
    next.system = "Be thorough.".to_owned();
    assert_eq!(
        turn(id, &next, &swapped, now),
        Some(CacheBreakCause::SystemChanged)
    );
    next.effort = Effort::Low;
    assert_eq!(
        turn(id, &next, &swapped, now),
        Some(CacheBreakCause::ReasoningChanged)
    );
    // A compaction: the summary stands where the first messages were.
    next.messages = vec![
        said(Role::System, "summary of one"),
        said(Role::User, "three"),
    ];
    assert_eq!(
        turn(id, &next, &swapped, now),
        Some(CacheBreakCause::HistoryRewritten)
    );
    let later = now + CLAUDE_TTL + Duration::from_secs(1);
    assert_eq!(
        turn(id, &next, &swapped, later),
        Some(CacheBreakCause::Expired)
    );
    // The lifetime runs from the last use, not from the first write.
    assert_eq!(turn(id, &next, &swapped, later + CLAUDE_TTL), None);
}

#[test]
fn only_claude_entries_expire_after_five_minutes() {
    let now = Instant::now();
    let mut asked = request(&["one"]);
    asked.provider = "openai".to_owned();
    asked.model = "gpt-6.2-sol".to_owned();
    let none = tools(&[]);
    turn("ttl", &asked, &none, now);
    assert_eq!(turn("ttl", &asked, &none, now + CLAUDE_TTL * 2), None);
    assert_eq!(
        turn("ttl", &asked, &none, now + CLAUDE_TTL * 2 + OTHER_TTL * 2),
        Some(CacheBreakCause::Expired)
    );
}

#[test]
fn within_a_turn_the_sent_messages_must_only_grow() {
    let request = request(&["grow"]);
    let watch = in_conversation("wire", || PrefixWatch::new(&request));
    let watch = watch.as_ref();
    let send = |wire: &[Value]| {
        watch
            .and_then(|watch| watch.compare(&request, &Value::Null, wire, Instant::now()))
            .map(|(cause, _)| cause)
    };
    let marked =
        json!({"role": "user", "content": [{"text": "a", "cache_control": {"type": "ephemeral"}}]});
    let unmarked = json!({"role": "user", "content": [{"text": "a"}]});
    let result = json!({"role": "user", "content": "result"});
    assert_eq!(send(&[marked]), Some(CacheBreakCause::FirstRequest));
    // The cache mark moved on; the message is the same.
    assert_eq!(send(&[unmarked.clone(), result.clone()]), None);
    let trimmed = json!({"role": "user", "content": "[trimmed]"});
    assert_eq!(
        send(&[unmarked, trimmed, result]),
        Some(CacheBreakCause::HistoryRewritten)
    );
}

#[test]
fn a_side_request_is_not_watched() {
    let mut side = request(&["one"]);
    side.side = true;
    assert!(PrefixWatch::new(&side).is_none());
}

#[test]
fn the_same_inputs_give_the_same_prefix_bytes() {
    let definitions = || {
        crate::native::tool_definitions_for(
            &[json!({"type": "function", "function": {"name": "mcp__a__b"}})],
            true,
            crate::native::ToolScope::detect(&std::env::temp_dir(), &request(&["one"])),
        )
    };
    assert_eq!(definitions().to_string(), definitions().to_string());
    let body = || {
        let tools = definitions();
        let tools = tools.as_array().cloned().unwrap_or_default();
        crate::anthropic::request_body(&request(&["one"]), &[], &tools).to_string()
    };
    assert_eq!(body(), body());

    let version_of = |names: &[&str], system: &str| {
        version(
            &tools_hash(&tools(names)),
            &lumen_common::hash::sha256_hex(system.as_bytes()),
        )
    };
    assert_eq!(version_of(&["a"], "s"), version_of(&["a"], "s"));
    assert_eq!(version_of(&["a"], "s").len(), VERSION_CHARS);
    assert_ne!(version_of(&["a"], "s"), version_of(&["a"], "s "));
    assert_ne!(version_of(&["a", "b"], "s"), version_of(&["b", "a"], "s"));
}
