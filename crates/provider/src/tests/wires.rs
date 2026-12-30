//! The wires of the agent loop as test cases: how each one is sent, and how its server writes the
//! same reply.

use std::sync::mpsc::Receiver;

use lumen_common::testutil::{TestDir, http};
use serde_json::{Value, json};

use crate::types::{ChatEvent, ChatMessage, ChatRequest, ProviderError, Role};

/// One reply of a fake model.
#[derive(Clone)]
pub(super) enum Step {
    /// Thought, text and tool calls.
    Calls(&'static str, Vec<(&'static str, Value)>),
    Say(&'static str),
    /// The output limit cut the answer.
    Length(&'static str),
    /// The stream ended early.
    Cut(&'static str),
    RateLimited,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum WireCase {
    Chat,
    Anthropic,
    Gemini,
    Gateway,
    Ollama,
}

/// The wires that run tools.
pub(super) const AGENTIC: [WireCase; 3] = [WireCase::Chat, WireCase::Anthropic, WireCase::Gemini];
pub(super) const ALL: [WireCase; 5] = [
    WireCase::Chat,
    WireCase::Anthropic,
    WireCase::Gemini,
    WireCase::Gateway,
    WireCase::Ollama,
];

fn sse(events: &[Value], end: &str) -> String {
    let mut body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    body.push_str(end);
    http::http_reply("200 OK", "text/event-stream", &[], &body)
}

impl WireCase {
    pub(super) fn request(self, dir: &TestDir) -> ChatRequest {
        let (provider, model) = match self {
            Self::Chat => ("openai", "gpt-x"),
            Self::Anthropic => ("anthropic", "claude-sonnet-5-6"),
            Self::Gemini => ("gemini", "gemini-3.5-flash-lite"),
            Self::Gateway => ("opengateway", "gpt-x"),
            Self::Ollama => ("ollama", "local"),
        };
        ChatRequest {
            provider: provider.into(),
            model: model.into(),
            system: "sys".into(),
            mode: crate::HarnessMode::Build,
            cwd: dir.to_path_buf(),
            messages: vec![said(Role::User, "go")],
            ..ChatRequest::for_test()
        }
    }

    pub(super) fn reply(self, step: &Step) -> String {
        if matches!(step, Step::RateLimited) {
            return http::http_reply(
                "429 Too Many Requests",
                "application/json",
                &[("retry-after", "0")],
                &json!({"error": {"message": "rate limit"}}).to_string(),
            );
        }
        let (thought, text, calls, stop): (&str, &str, &[(&str, Value)], Option<bool>) = match step
        {
            Step::Calls(text, calls) => ("hm", text, calls, Some(false)),
            Step::Say(text) => ("", text, &[], Some(false)),
            Step::Length(text) => ("", text, &[], Some(true)),
            Step::Cut(text) => ("", text, &[], None),
            Step::RateLimited => ("", "", &[], None),
        };
        match self {
            Self::Chat | Self::Gateway => chat_reply(thought, text, calls, stop),
            Self::Anthropic => anthropic_reply(thought, text, calls, stop),
            Self::Gemini => gemini_reply(thought, text, calls, stop),
            Self::Ollama => {
                let body = json!({
                    "message": {"content": text},
                    "done": stop.is_some(),
                    "done_reason": if stop == Some(true) { "length" } else { "stop" },
                    "prompt_eval_count": 10, "eval_count": 2,
                });
                http::http_reply("200 OK", "application/json", &[], &body.to_string())
            }
        }
    }

    pub(super) fn send(
        self,
        base: &str,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<(), ProviderError> {
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(20)))
        });
        // No MCP server and no hook of this machine takes part.
        let routing = crate::routing::Routing {
            isolated: true,
            ..Default::default()
        };
        crate::routing::scope(routing, || match self {
            Self::Chat => crate::native::send_native(&agent, base, "k", request, emit),
            Self::Anthropic => {
                crate::anthropic::send_anthropic_at(&agent, base, "k", request, emit)
            }
            Self::Gemini => crate::gemini::send_gemini_at(&agent, base, "k", request, emit),
            Self::Gateway => crate::openai::send_opengateway(&agent, base, "k", request, emit),
            Self::Ollama => crate::ollama::send_ollama(&agent, base, request, emit),
        })
    }

    /// Run `request` against `steps`: the events, and the bodies that were sent.
    pub(super) fn run(
        self,
        request: &ChatRequest,
        steps: &[Step],
        mut watch: impl FnMut(&ChatEvent),
    ) -> (Vec<ChatEvent>, Vec<String>) {
        let (base, bodies) = self.serve(steps);
        let mut events = Vec::new();
        let _ = self.send(&base, request, &mut |event| {
            watch(&event);
            events.push(event);
        });
        (events, bodies.try_iter().collect())
    }

    fn serve(self, steps: &[Step]) -> (String, Receiver<String>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let replies = steps.iter().map(|step| self.reply(step)).collect();
        let base = http::serve_replies(replies, move |request| {
            let (_, body) = http::split_http_request(&request);
            let _ = tx.send(String::from_utf8_lossy(body).into_owned());
        });
        (base, rx)
    }
}

pub(super) fn said(role: Role, content: &str) -> ChatMessage {
    ChatMessage {
        role,
        content: content.to_string(),
        images: Vec::new(),
        rounds: Vec::new(),
    }
}

fn chat_reply(thought: &str, text: &str, calls: &[(&str, Value)], stop: Option<bool>) -> String {
    let mut delta = json!({"content": text});
    if !thought.is_empty() {
        delta["reasoning_content"] = json!(thought);
    }
    if !calls.is_empty() {
        delta["tool_calls"] = calls
            .iter()
            .enumerate()
            .map(|(index, (name, args))| {
                json!({"index": index, "id": format!("c{index}"), "type": "function",
                    "function": {"name": name, "arguments": args.to_string()}})
            })
            .collect();
    }
    let finish = stop.map(|length| match (length, calls.is_empty()) {
        (true, _) => "length",
        (false, true) => "stop",
        (false, false) => "tool_calls",
    });
    let events = [
        json!({"choices": [{"delta": delta, "finish_reason": finish}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 2}}),
    ];
    sse(
        &events,
        if stop.is_some() {
            "data: [DONE]\n\n"
        } else {
            ""
        },
    )
}

fn anthropic_reply(
    thought: &str,
    text: &str,
    calls: &[(&str, Value)],
    stop: Option<bool>,
) -> String {
    let mut blocks = Vec::new();
    if !thought.is_empty() {
        blocks.push(json!({"type": "thinking", "thinking": thought, "signature": "sig"}));
    }
    blocks.push(json!({"type": "text", "text": text}));
    for (index, (name, args)) in calls.iter().enumerate() {
        blocks.push(
            json!({"type": "tool_use", "id": format!("c{index}"), "name": name, "input": args}),
        );
    }
    let mut events = vec![json!({"type": "message_start", "message":
        {"usage": {"input_tokens": 10, "output_tokens": 1}}})];
    events.extend(blocks.into_iter().enumerate().map(|(index, block)| {
        json!({"type": "content_block_start", "index": index, "content_block": block})
    }));
    if let Some(length) = stop {
        let reason = match (length, calls.is_empty()) {
            (true, _) => "max_tokens",
            (false, true) => "end_turn",
            (false, false) => "tool_use",
        };
        events.push(
            json!({"type": "message_delta", "delta": {"stop_reason": reason},
            "usage": {"output_tokens": 2}}),
        );
        events.push(json!({"type": "message_stop"}));
    }
    sse(&events, "")
}

fn gemini_reply(thought: &str, text: &str, calls: &[(&str, Value)], stop: Option<bool>) -> String {
    let mut parts = Vec::new();
    if !thought.is_empty() {
        parts.push(json!({"text": thought, "thought": true}));
    }
    parts.push(json!({"text": text, "thoughtSignature": "sig"}));
    for (name, args) in calls {
        parts.push(json!({"functionCall": {"name": name, "args": args}}));
    }
    let mut candidate = json!({"content": {"parts": parts}});
    if let Some(length) = stop {
        candidate["finishReason"] = json!(if length { "MAX_TOKENS" } else { "STOP" });
    }
    sse(
        &[json!({"candidates": [candidate],
            "usageMetadata": {"promptTokenCount": 10, "candidatesTokenCount": 2}})],
        "",
    )
}
