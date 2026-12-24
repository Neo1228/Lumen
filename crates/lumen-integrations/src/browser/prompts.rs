//! Blocking page prompts: JavaScript dialogs, HTTP auth and file choosers.
//!
//! Chrome parks the page until each one is answered, so the live worker queues
//! them, shows the head in the panel and sends the matching CDP reply.

use std::collections::VecDeque;

use serde_json::{Value, json};

/// Most prompts kept waiting; a page looping `alert()` cannot grow memory.
pub(super) const MAX_QUEUED_PROMPTS: usize = 16;
/// Longest dialog or realm text kept (characters).
const MAX_PROMPT_CHARS: usize = 1000;
/// Most files forwarded to one file input.
const MAX_CHOSEN_FILES: usize = 64;

/// What the page is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePromptKind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
    /// HTTP auth challenge; `retry` is set when the last credentials were refused.
    HttpAuth {
        retry: bool,
    },
    FileChooser {
        multiple: bool,
    },
}

/// One prompt shown over the page viewport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagePrompt {
    /// Unique per prompt within one connection (set when queued).
    pub id: u64,
    pub kind: PagePromptKind,
    /// Origin (or host) that asks.
    pub origin: String,
    /// Dialog message, or the auth realm.
    pub message: String,
    /// Default text for `prompt()` dialogs.
    pub default_text: String,
}

/// The user's answer to the head prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptReply {
    /// The [`PagePrompt::id`] the user saw; `0` answers whatever is at the head.
    pub id: u64,
    pub accept: bool,
    /// `prompt()` text, or file paths (`;` separated) for a file chooser.
    pub text: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PromptRoute {
    JsDialog,
    Auth { request_id: String },
    File { node: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QueuedPrompt {
    pub prompt: PagePrompt,
    pub route: PromptRoute,
}

fn cap(text: &str) -> String {
    text.chars().take(MAX_PROMPT_CHARS).collect()
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// `Page.javascriptDialogOpening`.
pub(super) fn dialog_from_event(params: &Value) -> QueuedPrompt {
    let kind = match str_of(params, "type") {
        "confirm" => PagePromptKind::Confirm,
        "prompt" => PagePromptKind::Prompt,
        "beforeunload" => PagePromptKind::BeforeUnload,
        _ => PagePromptKind::Alert,
    };
    let url = str_of(params, "url");
    QueuedPrompt {
        prompt: PagePrompt {
            id: 0,
            kind,
            origin: super::agent::origin_of(url).unwrap_or_else(|| cap(url)),
            message: cap(str_of(params, "message")),
            default_text: cap(str_of(params, "defaultPrompt")),
        },
        route: PromptRoute::JsDialog,
    }
}

/// `Fetch.authRequired`. `retry` marks a repeated challenge for the same request.
pub(super) fn auth_from_event(params: &Value, retry: bool) -> Option<QueuedPrompt> {
    let request_id = str_of(params, "requestId");
    if request_id.is_empty() {
        return None;
    }
    let challenge = params.get("authChallenge").unwrap_or(&Value::Null);
    let origin = str_of(challenge, "origin");
    Some(QueuedPrompt {
        prompt: PagePrompt {
            id: 0,
            kind: PagePromptKind::HttpAuth { retry },
            origin: cap(origin),
            message: cap(str_of(challenge, "realm")),
            default_text: String::new(),
        },
        route: PromptRoute::Auth {
            request_id: request_id.to_owned(),
        },
    })
}

/// `Page.fileChooserOpened`. Needs a backend node to attach the files to.
pub(super) fn file_chooser_from_event(params: &Value) -> Option<QueuedPrompt> {
    let node = params.get("backendNodeId").and_then(Value::as_i64)?;
    Some(QueuedPrompt {
        prompt: PagePrompt {
            id: 0,
            kind: PagePromptKind::FileChooser {
                multiple: str_of(params, "mode") == "selectMultiple",
            },
            origin: String::new(),
            message: String::new(),
            default_text: String::new(),
        },
        route: PromptRoute::File { node },
    })
}

/// Paths typed in the chooser: separated by `;` or new lines, `~/` expanded, empties dropped.
pub(super) fn chosen_files(text: &str, multiple: bool, home: Option<&str>) -> Vec<String> {
    let mut files: Vec<String> = text
        .split(if text.contains('\0') {
            &['\0'][..]
        } else {
            &['\n', ';'][..]
        })
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| match (line.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => format!("{}/{rest}", home.trim_end_matches('/')),
            _ => line.to_owned(),
        })
        .take(MAX_CHOSEN_FILES)
        .collect();
    if !multiple {
        files.truncate(1);
    }
    files
}

/// The CDP call that answers `queued`. `None` when nothing needs sending
/// (a cancelled file chooser).
pub(super) fn reply_call(
    queued: &QueuedPrompt,
    reply: &PromptReply,
    home: Option<&str>,
) -> Option<(&'static str, Value)> {
    match &queued.route {
        PromptRoute::JsDialog => Some((
            "Page.handleJavaScriptDialog",
            json!({"accept": reply.accept, "promptText": reply.text}),
        )),
        PromptRoute::Auth { request_id } => {
            let response = if reply.accept {
                json!({
                    "response": "ProvideCredentials",
                    "username": reply.username,
                    "password": reply.password,
                })
            } else {
                json!({"response": "CancelAuth"})
            };
            Some((
                "Fetch.continueWithAuth",
                json!({"requestId": request_id, "authChallengeResponse": response}),
            ))
        }
        PromptRoute::File { node } => {
            if !reply.accept {
                return None;
            }
            let multiple = matches!(
                queued.prompt.kind,
                PagePromptKind::FileChooser { multiple: true }
            );
            let files = chosen_files(&reply.text, multiple, home);
            (!files.is_empty()).then(|| {
                (
                    "DOM.setFileInputFiles",
                    json!({"files": files, "backendNodeId": node}),
                )
            })
        }
    }
}

/// FIFO of prompts; the head is the one on screen.
#[derive(Debug, Default)]
pub(super) struct PromptQueue {
    items: VecDeque<QueuedPrompt>,
    next_id: u64,
    last_auth_request: Option<String>,
}

impl PromptQueue {
    /// Take the head if `reply` answers it: the page may have closed the prompt the user saw,
    /// and a password typed for one origin must not reach another.
    pub(super) fn pop_answered(&mut self, reply: &PromptReply) -> Option<QueuedPrompt> {
        let head = self.items.front()?;
        if reply.id != 0 && reply.id != head.prompt.id {
            return None;
        }
        self.items.pop_front()
    }

    pub(super) fn head(&self) -> Option<&QueuedPrompt> {
        self.items.front()
    }

    /// Whether this auth request id was already challenged (credentials refused).
    pub(super) fn auth_is_retry(&mut self, request_id: &str) -> bool {
        let retry = self.last_auth_request.as_deref() == Some(request_id);
        self.last_auth_request = Some(request_id.to_owned());
        retry
    }

    /// Queue a prompt. Returns the dropped one when the queue is full.
    pub(super) fn push(&mut self, mut prompt: QueuedPrompt) -> Option<QueuedPrompt> {
        self.next_id = self.next_id.wrapping_add(1);
        prompt.prompt.id = self.next_id;
        let dropped = (self.items.len() >= MAX_QUEUED_PROMPTS).then(|| self.items.pop_back());
        self.items.push_back(prompt);
        dropped.flatten()
    }

    /// Drop the head when it is a JS dialog the page already closed.
    pub(super) fn close_dialog(&mut self) {
        if self
            .items
            .front()
            .is_some_and(|queued| queued.route == PromptRoute::JsDialog)
        {
            self.items.pop_front();
        }
    }
}

/// Why a top-level navigation failed, from Chrome's `net::ERR_*` text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadFailureKind {
    NotFound,
    Refused,
    Timeout,
    Offline,
    Reset,
    Certificate,
    Other,
}

impl LoadFailureKind {
    pub fn from_error(error_text: &str) -> Self {
        let code = error_text.trim().trim_start_matches("net::");
        match code {
            "ERR_NAME_NOT_RESOLVED" | "ERR_NAME_RESOLUTION_FAILED" => Self::NotFound,
            "ERR_CONNECTION_REFUSED" | "ERR_ADDRESS_UNREACHABLE" => Self::Refused,
            "ERR_CONNECTION_TIMED_OUT" | "ERR_TIMED_OUT" => Self::Timeout,
            "ERR_INTERNET_DISCONNECTED" | "ERR_NETWORK_CHANGED" => Self::Offline,
            "ERR_CONNECTION_RESET" | "ERR_CONNECTION_CLOSED" | "ERR_EMPTY_RESPONSE" => Self::Reset,
            _ if code.starts_with("ERR_CERT_") || code.starts_with("ERR_SSL_") => Self::Certificate,
            _ => Self::Other,
        }
    }
}

/// A top-level page that failed to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    pub url: String,
    pub error: String,
    pub kind: LoadFailureKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_events_map_kinds_and_origin() {
        let queued = dialog_from_event(&json!({
            "type": "prompt", "url": "https://a.test/x?y", "message": "Name?", "defaultPrompt": "Bob"
        }));
        assert_eq!(queued.prompt.kind, PagePromptKind::Prompt);
        assert_eq!(queued.prompt.origin, "https://a.test");
        assert_eq!(queued.prompt.default_text, "Bob");
        let reply = PromptReply {
            accept: true,
            text: "Al".into(),
            ..PromptReply::default()
        };
        let (method, params) = reply_call(&queued, &reply, None).unwrap_or_default();
        assert_eq!(method, "Page.handleJavaScriptDialog");
        assert_eq!(params["promptText"], "Al");
        let before = dialog_from_event(&json!({"type": "beforeunload"}));
        assert_eq!(before.prompt.kind, PagePromptKind::BeforeUnload);
    }

    #[test]
    fn auth_reply_provides_or_cancels() {
        let queued = auth_from_event(
            &json!({"requestId": "7", "authChallenge": {"origin": "http://h", "realm": "r"}}),
            true,
        )
        .unwrap_or_else(|| dialog_from_event(&Value::Null));
        assert_eq!(queued.prompt.kind, PagePromptKind::HttpAuth { retry: true });
        let ok = PromptReply {
            accept: true,
            username: "u".into(),
            password: "p".into(),
            ..PromptReply::default()
        };
        let (method, params) = reply_call(&queued, &ok, None).unwrap_or_default();
        assert_eq!(method, "Fetch.continueWithAuth");
        assert_eq!(params["authChallengeResponse"]["password"], "p");
        let (_, params) = reply_call(&queued, &PromptReply::default(), None).unwrap_or_default();
        assert_eq!(params["authChallengeResponse"]["response"], "CancelAuth");
        assert!(auth_from_event(&json!({}), false).is_none());
    }

    #[test]
    fn file_chooser_paths_are_expanded_and_bounded() {
        assert_eq!(
            chosen_files("~/a.txt\n\n /b.txt ;/c", true, Some("/home/u/")),
            ["/home/u/a.txt", "/b.txt", "/c"]
        );
        assert_eq!(chosen_files("/a\n/b", false, None), ["/a"]);
        let queued = file_chooser_from_event(&json!({"backendNodeId": 4, "mode": "selectSingle"}))
            .unwrap_or_else(|| dialog_from_event(&Value::Null));
        assert!(reply_call(&queued, &PromptReply::default(), None).is_none());
        assert!(file_chooser_from_event(&json!({"mode": "selectSingle"})).is_none());
    }

    #[test]
    fn queue_is_bounded_and_tracks_auth_retries() {
        let mut queue = PromptQueue::default();
        for _ in 0..MAX_QUEUED_PROMPTS + 3 {
            queue.push(dialog_from_event(&json!({})));
        }
        assert_eq!(queue.items.len(), MAX_QUEUED_PROMPTS);
        queue.close_dialog();
        assert_eq!(queue.items.len(), MAX_QUEUED_PROMPTS - 1);
        assert!(!queue.auth_is_retry("1"));
        assert!(queue.auth_is_retry("1"));
        assert!(!queue.auth_is_retry("2"));
    }

    #[test]
    fn a_late_answer_does_not_reach_the_next_prompt() {
        let mut queue = PromptQueue::default();
        queue.push(dialog_from_event(&json!({})));
        queue.push(dialog_from_event(&json!({})));
        let late = PromptReply {
            id: 1,
            accept: true,
            ..PromptReply::default()
        };
        queue.close_dialog();
        assert!(queue.pop_answered(&late).is_none());
        assert_eq!(queue.head().map(|queued| queued.prompt.id), Some(2));
    }

    #[test]
    fn load_failure_kinds() {
        for (text, kind) in [
            ("net::ERR_NAME_NOT_RESOLVED", LoadFailureKind::NotFound),
            ("net::ERR_CONNECTION_REFUSED", LoadFailureKind::Refused),
            ("net::ERR_CONNECTION_TIMED_OUT", LoadFailureKind::Timeout),
            ("net::ERR_INTERNET_DISCONNECTED", LoadFailureKind::Offline),
            ("net::ERR_CONNECTION_RESET", LoadFailureKind::Reset),
            ("net::ERR_CERT_DATE_INVALID", LoadFailureKind::Certificate),
            ("net::ERR_SSL_PROTOCOL_ERROR", LoadFailureKind::Certificate),
            ("net::ERR_FAILED", LoadFailureKind::Other),
        ] {
            assert_eq!(LoadFailureKind::from_error(text), kind, "{text}");
        }
    }

    /// Fake DevTools endpoint: raises a dialog and an auth challenge, returns the replies it got.
    fn serve_prompts(listener: std::net::TcpListener) -> Vec<(String, Value)> {
        use std::time::{Duration, Instant};
        let Ok((stream, _)) = listener.accept() else {
            return Vec::new();
        };
        let Ok(mut conn) = super::super::WsServerConn::accept(stream) else {
            return Vec::new();
        };
        let mut seen: Vec<(String, Value)> = Vec::new();
        let mut raised = false;
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            let Ok(Some(text)) = conn.recv_timeout(Duration::from_millis(50)) else {
                continue;
            };
            let Ok(message) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let method = str_of(&message, "method").to_owned();
            if method == "Page.enable" && !raised {
                raised = true;
                let _ = conn.send_text(
                    &json!({"method": "Page.javascriptDialogOpening", "params": {
                        "type": "confirm", "url": "https://a.test/p", "message": "Sure?"}})
                    .to_string(),
                );
                let _ = conn.send_text(
                    &json!({"method": "Fetch.authRequired", "params": {
                        "requestId": "r1", "authChallenge": {"origin": "https://b.test", "realm": "x"}}})
                    .to_string(),
                );
            }
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            if method == "Page.handleJavaScriptDialog" || method == "Fetch.continueWithAuth" {
                seen.push((method, params));
                if seen.len() == 2 {
                    break;
                }
            }
        }
        seen
    }

    #[test]
    fn live_worker_queues_prompts_and_answers_in_order() {
        use super::super::{BrowserLive, LiveCommand};
        use std::time::{Duration, Instant};
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let port = listener.local_addr().map(|addr| addr.port()).unwrap_or(0);
        let server = std::thread::spawn(move || serve_prompts(listener));
        let live = BrowserLive::start_direct(
            &format!("ws://127.0.0.1:{port}/devtools/page/x"),
            port,
            800.0,
            600.0,
        );
        let wait_for = |want: PagePromptKind| {
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                if live
                    .shared()
                    .snapshot()
                    .prompt
                    .is_some_and(|p| p.kind == want)
                {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        assert!(wait_for(PagePromptKind::Confirm), "dialog shown first");
        live.send(LiveCommand::PromptReply(PromptReply {
            accept: true,
            ..PromptReply::default()
        }));
        assert!(
            wait_for(PagePromptKind::HttpAuth { retry: false }),
            "auth next"
        );
        live.send(LiveCommand::PromptReply(PromptReply {
            accept: true,
            username: "u".into(),
            password: "p".into(),
            ..PromptReply::default()
        }));
        let seen = server.join().unwrap_or_default();
        live.shutdown();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[0].0, "Page.handleJavaScriptDialog");
        assert_eq!(seen[0].1["accept"], true);
        assert_eq!(seen[1].0, "Fetch.continueWithAuth");
        assert_eq!(seen[1].1["authChallengeResponse"]["username"], "u");
    }

    #[test]
    fn chooser_lines_keep_semicolons() {
        // NUL cannot occur in a path, so the native dialog's answer is separated by it.
        assert_eq!(
            chosen_files("/a;b.png\0/c.png\0", true, None),
            ["/a;b.png", "/c.png"]
        );
    }
}
