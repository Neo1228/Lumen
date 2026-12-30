use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::http::{
    cut_stream, emit_response_headers, exchange, is_success, new_agent, parse_event, read_body_text,
};
use crate::native::{Answer, Reply, Transport, Wire, drive};
use crate::types::{ChatEvent, ChatRequest, Effort, ModelSpec, ProviderError};
use crate::wire::{CONTINUE_PROMPT, Stop, extract_api_error, messages_json, stop_of};

pub(crate) const PROVIDER_ID: &str = "ollama";
const DISCOVER_TIMEOUT: Duration = Duration::from_millis(600);
/// Upper bound for a `/api/tags` response.
const MAX_MODEL_LIST_BYTES: u64 = 1024 * 1024;
/// Upper bound for one chat response body.
const MAX_CHAT_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

/// How long a model list (or the fact that the server is down) is reused. Discovery runs on every
/// registry refresh, and an absent Ollama costs a connect timeout each time.
const LIST_TTL: Duration = Duration::from_secs(30);
const DOWN_TTL: Duration = Duration::from_secs(5);

/// A value fetched at some instant and reused while it is younger than the TTL its fetch chose.
#[derive(Debug)]
pub(crate) struct TtlCache<T> {
    slot: std::sync::Mutex<Option<(std::time::Instant, Duration, T)>>,
}

impl<T: Clone> TtlCache<T> {
    pub(crate) const fn new() -> Self {
        Self {
            slot: std::sync::Mutex::new(None),
        }
    }

    /// The cached value, or `fetch()`'s result (kept for the TTL it returns alongside it).
    pub(crate) fn get_or_fetch(
        &self,
        now: std::time::Instant,
        fetch: impl FnOnce() -> (T, Duration),
    ) -> T {
        let mut slot = self
            .slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, ttl, value)) = slot.as_ref()
            && now.saturating_duration_since(*at) < *ttl
        {
            return value.clone();
        }
        let (value, ttl) = fetch();
        *slot = Some((now, ttl, value.clone()));
        value
    }
}

pub(crate) fn models(base: &str) -> Vec<ModelSpec> {
    // Keyed by server, so a changed address is asked at once.
    static CACHE: TtlCache<(String, Vec<ModelSpec>)> = TtlCache::new();
    let now = std::time::Instant::now();
    let fetch = || {
        let found = fetch_models(base);
        let ttl = if found.is_empty() { DOWN_TTL } else { LIST_TTL };
        ((base.to_string(), found), ttl)
    };
    let (asked, found) = CACHE.get_or_fetch(now, fetch);
    if asked == base {
        return found;
    }
    fetch_models(base)
}

fn fetch_models(base: &str) -> Vec<ModelSpec> {
    let agent = new_agent(|config| {
        config
            .timeout_global(Some(DISCOVER_TIMEOUT))
            .timeout_connect(Some(DISCOVER_TIMEOUT))
    });
    let url = format!("{base}/api/tags");
    let Ok(mut resp) = agent.get(&url).call() else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(text) = read_body_text(&mut resp, MAX_MODEL_LIST_BYTES) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut out: Vec<ModelSpec> = Vec::new();
    let Some(list) = value.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    for entry in list {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| entry.get("model").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(name) = name else {
            continue;
        };
        if out.iter().any(|m| m.id == name) {
            continue;
        }
        out.push(ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Ollama".to_string(),
            id: name.to_string(),
            label: name.to_string(),
            efforts: Effort::for_provider(PROVIDER_ID),
            available: true,
            note: String::new(),
            agentic: false,
        });
    }
    out
}

pub(crate) fn send_ollama(
    agent: &ureq::Agent,
    base: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let transport = Transport {
        agent: agent.clone(),
        base: base.to_owned(),
        key: String::new(),
        open: Local::open,
    };
    drive(&transport, request, emit)
}

/// `/api/chat`: one reply without tools, which the agent loop retries and continues.
struct Local<'a> {
    transport: Transport,
    request: &'a ChatRequest,
    messages: Vec<Value>,
}

impl Local<'_> {
    fn open<'a>(
        transport: Transport,
        request: &'a ChatRequest,
        _root: &Path,
    ) -> Box<dyn Wire + 'a> {
        Box::new(Local {
            transport,
            request,
            messages: messages_json(&request.system, &request.messages),
        })
    }
}

impl Wire for Local<'_> {
    fn agentic(&self) -> bool {
        false
    }

    fn limits_provider(&self) -> &'static str {
        PROVIDER_ID
    }

    fn history(&mut self) -> &mut Vec<Value> {
        &mut self.messages
    }

    fn prepare(&mut self, _tools: Vec<Value>) {}

    fn prefix(&self) -> Option<(&Value, &[Value])> {
        None
    }

    fn send(
        &mut self,
        _turn: usize,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Reply, ProviderError> {
        let url = format!("{}/api/chat", self.transport.base);
        let (text, stop) = ask(
            &self.transport.agent,
            &url,
            &self.messages,
            self.request,
            emit,
        )?;
        Ok(Reply {
            text,
            calls: Vec::new(),
            stop,
            used: None,
            echo: Value::Null,
        })
    }

    fn push_cut(&mut self, text: &str) {
        if !text.is_empty() {
            self.messages
                .push(json!({"role": "assistant", "content": text}));
        }
        self.messages
            .push(json!({"role": "user", "content": CONTINUE_PROMPT}));
    }

    // A wire without tools has no stop checks and no calls.
    fn push_feedback(&mut self, _reply: Reply, _feedback: String) {}

    fn push_calls(&mut self, _reply: &Reply) {}

    fn push_results(&mut self, _answers: Vec<Answer>) {}

    fn after_round(&mut self, _start: usize) {}
}

/// One `/api/chat` request.
fn ask(
    agent: &ureq::Agent,
    url: &str,
    messages: &[Value],
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(String, Stop), ProviderError> {
    let body = json!({
        "model": request.model,
        "messages": messages,
        "stream": false,
    });
    let builder = agent.post(url).header("Content-Type", "application/json");
    let mut resp = exchange(
        builder,
        &body,
        &request.cancel,
        MAX_CHAT_RESPONSE_BYTES,
        None,
    )?;
    emit_response_headers(&resp.headers, emit);
    if !is_success(resp.status) {
        return Err(resp.failure());
    }
    let text = resp.text()?;
    let value = parse_event(&text)?;
    if let Some(err) = value.get("error")
        && !err.is_null()
    {
        let message = err
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| extract_api_error(&text));
        return Err(ProviderError::Api(message));
    }
    if value.get("done").and_then(Value::as_bool) == Some(false) {
        return Err(cut_stream("the answer was not finished"));
    }
    let content = value
        .pointer("/message/content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !content.is_empty() {
        emit(ChatEvent::Delta(content.clone()));
    }
    let input_tokens = value
        .get("prompt_eval_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = value.get("eval_count").and_then(Value::as_u64).unwrap_or(0);
    if input_tokens > 0 || output_tokens > 0 {
        emit(ChatEvent::Usage {
            input_tokens,
            output_tokens,
            cached_input_tokens: 0,
            cost_usd: 0.0,
        });
    }
    let stop = stop_of(value.get("done_reason").and_then(Value::as_str));
    Ok((content, stop))
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Instant;

    #[test]
    fn a_value_is_reused_until_its_ttl_and_then_fetched_again() {
        let cache: TtlCache<u32> = TtlCache::new();
        let fetches = Cell::new(0);
        let fetch = |value: u32, ttl_secs: u64| {
            fetches.set(fetches.get() + 1);
            (value, Duration::from_secs(ttl_secs))
        };
        let t0 = Instant::now();
        assert_eq!(cache.get_or_fetch(t0, || fetch(1, 30)), 1);
        assert_eq!(
            cache.get_or_fetch(t0 + Duration::from_secs(29), || fetch(2, 30)),
            1,
            "still fresh"
        );
        assert_eq!(fetches.get(), 1);
        assert_eq!(
            cache.get_or_fetch(t0 + Duration::from_secs(30), || fetch(3, 5)),
            3,
            "expired exactly at the TTL"
        );
        // The TTL belongs to the fetch that produced the value (a down server is retried sooner).
        assert_eq!(
            cache.get_or_fetch(t0 + Duration::from_secs(34), || fetch(4, 5)),
            3
        );
        assert_eq!(
            cache.get_or_fetch(t0 + Duration::from_secs(35), || fetch(4, 5)),
            4
        );
        assert_eq!(fetches.get(), 3);
    }

    #[test]
    fn repeated_discovery_does_not_hit_a_missing_server_every_time() {
        let started = Instant::now();
        for _ in 0..20 {
            let _ = models("http://127.0.0.1:11434");
        }
        // 20 uncached connects to a closed port would each cost up to the connect timeout.
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use lumen_common::testutil::http;

    #[test]
    fn a_server_fault_is_retried_and_a_length_stop_goes_on_once() {
        let answer = |text: &str| {
            let body = json!({"message": {"content": text}, "done": true,
                "done_reason": "length"});
            http::http_reply("200 OK", "application/json", &[], &body.to_string())
        };
        let fault = http::http_reply("503 Service Unavailable", "application/json", &[], "{}");
        let base = http::serve_replies(vec![fault, answer("a"), answer("b")], |_| {});
        let agent = new_agent(|config| config.timeout_global(Some(Duration::from_secs(20))));
        let mut events = Vec::new();
        let result = send_ollama(&agent, &base, &ChatRequest::for_test(), &mut |e| {
            events.push(e);
        });
        assert!(result.is_ok(), "{result:?}");
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ChatEvent::Done { text } if text == "ab"))
        );
    }
}
