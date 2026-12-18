//! Console and network logs built from Chrome DevTools Protocol events, capped
//! per log so a chatty page cannot grow memory without bound.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most console entries kept per connection.
pub const MAX_CONSOLE_ENTRIES: usize = 200;
/// Most network requests kept per connection.
pub const MAX_NETWORK_ENTRIES: usize = 200;
/// Longest text kept for one log entry (characters).
pub const MAX_EVENT_TEXT_CHARS: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsoleEntry {
    /// `console`, `exception` or `log`.
    pub kind: String,
    /// `log`, `warning`, `error`, ... or the Log domain level.
    pub level: String,
    pub text: String,
    pub url: String,
    pub line: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkEntry {
    pub request_id: String,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub mime: String,
    pub resource_type: String,
    pub failed: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct EventLog {
    console: VecDeque<ConsoleEntry>,
    network: VecDeque<NetworkEntry>,
}

fn cap_text(text: &str) -> String {
    if text.chars().count() <= MAX_EVENT_TEXT_CHARS {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(MAX_EVENT_TEXT_CHARS).collect();
    out.push('…');
    out
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn u64_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

/// Text of a CDP `RemoteObject`: its string value, else its description.
fn remote_text(value: &Value) -> String {
    if let Some(text) = value.get("value").and_then(Value::as_str) {
        return text.to_owned();
    }
    if let Some(value) = value.get("value")
        && !value.is_null()
    {
        return value.to_string();
    }
    if let Some(description) = value.get("description").and_then(Value::as_str) {
        return description.to_owned();
    }
    str_field(value, "type").to_owned()
}

fn console_entry(params: &Value) -> ConsoleEntry {
    let level = str_field(params, "type");
    let text = params
        .get("args")
        .and_then(Value::as_array)
        .map(|args| args.iter().map(remote_text).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let stack = params
        .get("stackTrace")
        .and_then(|trace| trace.get("callFrames"))
        .and_then(Value::as_array)
        .and_then(|frames| frames.first());
    ConsoleEntry {
        kind: "console".to_owned(),
        level: if level.is_empty() { "log" } else { level }.to_owned(),
        text: cap_text(&text),
        url: stack
            .map(|frame| str_field(frame, "url").to_owned())
            .unwrap_or_default(),
        line: stack.and_then(|frame| u64_field(frame, "lineNumber")),
    }
}

fn exception_entry(params: &Value) -> ConsoleEntry {
    let details = params.get("exceptionDetails").unwrap_or(&Value::Null);
    let text = details
        .get("exception")
        .and_then(|exception| exception.get("description"))
        .and_then(Value::as_str)
        .or_else(|| details.get("text").and_then(Value::as_str))
        .unwrap_or("Uncaught exception");
    ConsoleEntry {
        kind: "exception".to_owned(),
        level: "error".to_owned(),
        text: cap_text(text),
        url: str_field(details, "url").to_owned(),
        line: u64_field(details, "lineNumber"),
    }
}

fn log_entry(params: &Value) -> ConsoleEntry {
    let entry = params.get("entry").unwrap_or(&Value::Null);
    let level = str_field(entry, "level");
    ConsoleEntry {
        kind: "log".to_owned(),
        level: if level.is_empty() { "info" } else { level }.to_owned(),
        text: cap_text(str_field(entry, "text")),
        url: str_field(entry, "url").to_owned(),
        line: u64_field(entry, "lineNumber"),
    }
}

impl EventLog {
    pub(super) fn console(&self) -> &VecDeque<ConsoleEntry> {
        &self.console
    }

    pub(super) fn network(&self) -> &VecDeque<NetworkEntry> {
        &self.network
    }

    pub(super) fn clear_console(&mut self) {
        self.console.clear();
    }

    pub(super) fn clear_network(&mut self) {
        self.network.clear();
    }

    pub(super) fn clear(&mut self) {
        self.console.clear();
        self.network.clear();
    }

    fn push_console(&mut self, entry: ConsoleEntry) {
        self.console.push_back(entry);
        while self.console.len() > MAX_CONSOLE_ENTRIES {
            self.console.pop_front();
        }
    }

    fn upsert_network(&mut self, request_id: &str, edit: impl FnOnce(&mut NetworkEntry)) {
        if let Some(existing) = self
            .network
            .iter_mut()
            .rev()
            .find(|entry| entry.request_id == request_id)
        {
            edit(existing);
            return;
        }
        let mut entry = NetworkEntry {
            request_id: request_id.to_owned(),
            method: String::new(),
            url: String::new(),
            status: None,
            mime: String::new(),
            resource_type: String::new(),
            failed: None,
        };
        edit(&mut entry);
        self.network.push_back(entry);
        while self.network.len() > MAX_NETWORK_ENTRIES {
            self.network.pop_front();
        }
    }

    /// Apply one CDP event. Unknown methods are ignored.
    pub(super) fn apply(&mut self, method: &str, params: &Value) {
        match method {
            "Runtime.consoleAPICalled" => self.push_console(console_entry(params)),
            "Runtime.exceptionThrown" => self.push_console(exception_entry(params)),
            "Log.entryAdded" => self.push_console(log_entry(params)),
            "Network.requestWillBeSent" => {
                let request = params.get("request").unwrap_or(&Value::Null);
                let request_id = str_field(params, "requestId").to_owned();
                if request_id.is_empty() {
                    return;
                }
                self.upsert_network(&request_id, |entry| {
                    entry.method = cap_text(str_field(request, "method"));
                    entry.url = cap_text(str_field(request, "url"));
                    entry.resource_type = str_field(params, "type").to_owned();
                    entry.failed = None;
                });
            }
            "Network.responseReceived" => {
                let response = params.get("response").unwrap_or(&Value::Null);
                let request_id = str_field(params, "requestId").to_owned();
                if request_id.is_empty() {
                    return;
                }
                self.upsert_network(&request_id, |entry| {
                    if entry.url.is_empty() {
                        entry.url = cap_text(str_field(response, "url"));
                    }
                    entry.status = response
                        .get("status")
                        .and_then(Value::as_u64)
                        .and_then(|status| u16::try_from(status).ok());
                    entry.mime = str_field(response, "mimeType").to_owned();
                    entry.resource_type = str_field(params, "type").to_owned();
                });
            }
            "Network.loadingFailed" => {
                let request_id = str_field(params, "requestId").to_owned();
                if request_id.is_empty() {
                    return;
                }
                let error = str_field(params, "errorText");
                let cancelled = params
                    .get("canceled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.upsert_network(&request_id, |entry| {
                    entry.failed = Some(if error.is_empty() {
                        if cancelled { "canceled" } else { "failed" }.to_owned()
                    } else {
                        cap_text(error)
                    });
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn console_events_extract_text_url_and_line() {
        let mut log = EventLog::default();
        log.apply(
            "Runtime.consoleAPICalled",
            &json!({
                "type": "warning",
                "args": [{"type": "string", "value": "count"}, {"type": "number", "value": 3}],
                "stackTrace": {"callFrames": [{"url": "https://app.test/a.js", "lineNumber": 9}]}
            }),
        );
        log.apply(
            "Runtime.exceptionThrown",
            &json!({"exceptionDetails": {
                "text": "Uncaught",
                "lineNumber": 2,
                "exception": {"description": "TypeError: boom"}
            }}),
        );
        log.apply(
            "Log.entryAdded",
            &json!({"entry": {"level": "error", "text": "404", "url": "https://app.test/x", "lineNumber": 1}}),
        );
        let entries: Vec<_> = log.console().iter().cloned().collect();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].kind, "console");
        assert_eq!(entries[0].level, "warning");
        assert_eq!(entries[0].text, "count 3");
        assert_eq!(entries[0].url, "https://app.test/a.js");
        assert_eq!(entries[0].line, Some(9));
        assert_eq!(entries[1].kind, "exception");
        assert_eq!(entries[1].text, "TypeError: boom");
        assert_eq!(entries[2].kind, "log");
        assert_eq!(entries[2].level, "error");
        assert_eq!(entries[2].text, "404");
    }

    #[test]
    fn network_events_merge_request_response_and_failure() {
        let mut log = EventLog::default();
        log.apply(
            "Network.requestWillBeSent",
            &json!({"requestId": "1", "type": "XHR", "request": {"method": "POST", "url": "https://app.test/api"}}),
        );
        log.apply(
            "Network.responseReceived",
            &json!({"requestId": "1", "type": "XHR", "response": {"status": 201, "mimeType": "application/json"}}),
        );
        log.apply(
            "Network.requestWillBeSent",
            &json!({"requestId": "2", "request": {"method": "GET", "url": "https://app.test/gone"}}),
        );
        log.apply(
            "Network.loadingFailed",
            &json!({"requestId": "2", "errorText": "net::ERR_FAILED"}),
        );
        assert_eq!(log.network().len(), 2);
        let first = &log.network()[0];
        assert_eq!(first.method, "POST");
        assert_eq!(first.url, "https://app.test/api");
        assert_eq!(first.status, Some(201));
        assert_eq!(first.mime, "application/json");
        assert_eq!(first.resource_type, "XHR");
        assert_eq!(first.failed, None);
        let second = &log.network()[1];
        assert_eq!(second.failed.as_deref(), Some("net::ERR_FAILED"));
        // Canceled without text is labelled.
        log.apply(
            "Network.loadingFailed",
            &json!({"requestId": "2", "canceled": true}),
        );
        assert_eq!(log.network()[1].failed.as_deref(), Some("canceled"));
        // Missing request ids and unknown methods are ignored.
        log.apply("Network.requestWillBeSent", &json!({"request": {}}));
        log.apply("Page.loadEventFired", &json!({}));
        assert_eq!(log.network().len(), 2);
    }

    #[test]
    fn logs_are_capped_and_text_is_truncated() {
        let mut log = EventLog::default();
        let huge = "x".repeat(MAX_EVENT_TEXT_CHARS * 2);
        for _ in 0..(MAX_CONSOLE_ENTRIES + 5) {
            log.apply(
                "Runtime.consoleAPICalled",
                &json!({"type": "log", "args": [{"type": "string", "value": huge}]}),
            );
        }
        assert_eq!(log.console().len(), MAX_CONSOLE_ENTRIES);
        assert_eq!(
            log.console()[0].text.chars().count(),
            MAX_EVENT_TEXT_CHARS + 1
        );
        for index in 0..(MAX_NETWORK_ENTRIES + 7) {
            log.apply(
                "Network.requestWillBeSent",
                &json!({"requestId": format!("r{index}"), "request": {"method": "GET", "url": "https://x.test"}}),
            );
        }
        assert_eq!(log.network().len(), MAX_NETWORK_ENTRIES);
        assert_eq!(log.network()[0].request_id, "r7");
        log.clear_console();
        assert!(log.console().is_empty());
        log.clear();
        assert!(log.network().is_empty());
    }
}
