//! Agent-facing browser control: snapshots, clicks, typing, screenshots, tabs, waits,
//! the in-page agent cursor overlay and per-workspace origin policy.
//!
//! Everything here speaks plain CDP through [`CdpClient`]; the overlay is a page DOM
//! element so it appears in the live screencast pane without a second channel.

mod actions;
mod cursor;
mod policy;
mod snapshot_js;

pub use self::cursor::{
    AGENT_CURSOR_INSTALL_JS, AgentCursor, current_agent_cursor, update_agent_cursor,
};
use self::cursor::{cursor_click_expr, cursor_move_expr};

pub use self::policy::{BrowserPolicy, normalize_origin, origin_of, policy_path};
use self::snapshot_js::{
    DOM_SNAPSHOT_JS, ElementEntry, ElementTarget, RESOURCE_TIMING_JS, ax_text, is_interactive_role,
    role_is_password, timing_line, truncate_text,
};
pub use self::snapshot_js::{SnapshotCache, base64_png};

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_common::web_policy::{HostResolver, validate_url, validate_url_with};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::cdp::CdpClient;
use super::target::{PageTarget, list_pages};
use crate::codec::base64_encode;
use crate::error::IntegrationsError;
use crate::http;

/// Longest snapshot text returned to a model (characters).
pub const MAX_SNAPSHOT_CHARS: usize = 12_000;
/// Most elements kept in one snapshot.
pub const MAX_SNAPSHOT_ELEMENTS: usize = 200;
/// Longest screenshot bytes kept (8 MiB).
pub const MAX_SCREENSHOT_BYTES: usize = 8 * 1024 * 1024;
/// Longest wait accepted by [`AgentBrowser::wait`].
pub const MAX_WAIT_MS: u64 = 30_000;

/// Active browser automation session.
#[derive(Debug)]
pub struct AgentBrowser {
    client: CdpClient,
    port: u16,
    policy: BrowserPolicy,
    snapshot: SnapshotCache,
}

impl AgentBrowser {
    /// Connect to the page target on `port` (or the first page when `target_id` is `None`).
    pub fn connect(
        port: u16,
        target_id: Option<&str>,
        policy: BrowserPolicy,
    ) -> Result<Self, IntegrationsError> {
        let client = match target_id {
            Some(id) => CdpClient::connect_target(port, id)?,
            None => CdpClient::connect(port, None)?,
        };
        Ok(Self {
            client,
            port,
            policy,
            snapshot: SnapshotCache::default(),
        })
    }

    /// Wrap an existing client (tests and callers with a direct websocket URL).
    pub fn from_client(client: CdpClient, port: u16, policy: BrowserPolicy) -> Self {
        Self {
            client,
            port,
            policy,
            snapshot: SnapshotCache::default(),
        }
    }

    pub fn policy(&self) -> &BrowserPolicy {
        &self.policy
    }

    /// Replace the cached snapshot (hosts keep it between stateless tool calls).
    pub fn set_snapshot_cache(&mut self, cache: SnapshotCache) {
        self.snapshot = cache;
    }

    /// Navigate after applying the workspace URL policy.
    pub fn navigate(&mut self, url: &str) -> Result<String, String> {
        let checked = self.policy.check_url(url)?;
        self.client
            .navigate(&checked)
            .map_err(|err| err.to_string())?;
        let _ = self.client.poll_events(Duration::from_millis(30));
        Ok(format!("navigated to {checked}"))
    }

    /// Reading and driving a page needs its origin on the allow-list, however the browser got
    /// there: the profile carries the user's sign-ins. Blank and error pages hold nothing.
    fn require_allowed_page(&mut self) -> Result<(), String> {
        let Ok(url) = self.client.current_url() else {
            return Ok(());
        };
        let empty = [
            "about:",
            "chrome-error:",
            "chrome://newtab",
            "chrome://new-tab-page",
        ]
        .iter()
        .any(|prefix| url.starts_with(prefix));
        if empty || self.policy.origin_allowed(&url) {
            return Ok(());
        }
        Err(format!(
            "refused: {url} is outside this workspace's browser allow-list; browser_allow_origin adds it"
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::unwrap_used,
        clippy::panic,
        reason = "tests assert directly"
    )]

    use super::*;

    #[test]
    fn policy_allows_localhost_and_allowlisted_remote_only() {
        let policy = BrowserPolicy::default();
        let resolver: HostResolver<'_> =
            &|_host, port| Ok(vec![std::net::SocketAddr::from(([93, 184, 216, 34], port))]);
        assert!(
            policy
                .check_url_with("http://localhost:3000/app", resolver)
                .is_ok()
        );
        assert!(
            policy
                .check_url_with("http://127.0.0.1:5173", resolver)
                .is_ok()
        );
        let denied = policy
            .check_url_with("https://app.test/page", resolver)
            .unwrap_err();
        assert!(
            denied.contains("not allowed for this workspace"),
            "{denied}"
        );
        assert!(
            policy
                .check_url_with("file:///etc/passwd", resolver)
                .is_err()
        );
        assert!(
            policy
                .check_url_with("javascript:alert(1)", resolver)
                .is_err()
        );
        let mut allowed = policy.clone();
        assert!(allowed.allow_origin("https://app.test").unwrap());
        assert!(!allowed.allow_origin("https://app.test").unwrap());
        assert!(
            allowed
                .check_url_with("https://app.test/page", resolver)
                .is_ok()
        );
        assert!(allowed.origin_allowed("https://app.test/other"));
        // SSRF: an allow-listed origin resolving to loopback is refused.
        let ssrf: HostResolver<'_> =
            &|_host, port| Ok(vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))]);
        let err = allowed
            .check_url_with("https://app.test/page", ssrf)
            .unwrap_err();
        assert!(err.contains("non-public"), "{err}");
    }

    #[test]
    fn policy_file_is_workspace_scoped_and_private() {
        let dir = std::env::temp_dir().join(format!("lumen-agent-policy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let ws_a = dir.join("a");
        let ws_b = dir.join("b");
        fs::create_dir_all(&ws_a).unwrap();
        fs::create_dir_all(&ws_b).unwrap();
        let data = dir.join("data");
        let mut policy = BrowserPolicy::default();
        policy.allow_origin("https://app.test").unwrap();
        policy.save(&data, &ws_a).unwrap();
        let loaded = BrowserPolicy::load(&data, &ws_a);
        assert!(loaded.origin_allowed("https://app.test/x"));
        assert!(BrowserPolicy::load(&data, &ws_b).allowed_origins.is_empty());
        // A damaged list reads as empty but is kept, so allowing an origin cannot erase it.
        let damaged = policy_path(&data, &ws_b);
        fs::write(&damaged, "{oops").unwrap();
        assert!(BrowserPolicy::load(&data, &ws_b).allowed_origins.is_empty());
        let kept = lumen_core::fsutil::corrupt_copy_path(&damaged);
        assert_eq!(fs::read_to_string(kept).unwrap(), "{oops");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = policy_path(&data, &ws_a);
            let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    struct FakeCdp {
        port: u16,
        requests: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    }

    fn fake_cdp<F>(mut handler: F) -> FakeCdp
    where
        F: FnMut(&str, &Value) -> Result<Value, String> + Send + 'static,
    {
        use crate::browser::ws;
        use crate::browser::ws::test_support::{read_client_frame, server_text_frame};
        use std::io::Write;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake cdp");
        let port = listener.local_addr().expect("addr").port();
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = std::sync::Arc::clone(&requests);
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Ok(head) = ws::read_http_head(&mut stream, 16 * 1024) else {
                return;
            };
            let key = head
                .split("\r\n")
                .skip(1)
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("sec-websocket-key")
                        .then(|| v.trim().to_owned())
                })
                .unwrap_or_default();
            let accept = ws::accept_key(&key);
            let upgrade = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if stream.write_all(upgrade.as_bytes()).is_err() {
                return;
            }
            while let Ok((opcode, payload)) = read_client_frame(&mut stream) {
                if opcode != 0x1 {
                    break;
                }
                let Ok(message) = serde_json::from_slice::<Value>(&payload) else {
                    break;
                };
                let id = message.get("id").and_then(Value::as_u64).unwrap_or(0);
                let method = message
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                recorded.lock().expect("lock").push(message);
                let response = match handler(&method, &params) {
                    Ok(result) => json!({"id": id, "result": result}),
                    Err(detail) => json!({"id": id, "error": {"code": -32000, "message": detail}}),
                };
                let frame = server_text_frame(response.to_string().as_bytes());
                if stream.write_all(&frame).is_err() {
                    break;
                }
            }
        });
        FakeCdp { port, requests }
    }

    fn eval_reply(value: Value) -> Value {
        json!({"result": {"type": "boolean", "value": value}})
    }

    fn ax_nodes() -> Value {
        json!({"nodes": [
            {"nodeId": "1", "ignored": false, "role": {"value": "button"}, "name": {"value": "Submit"}, "backendDOMNodeId": 42},
            {"nodeId": "2", "ignored": false, "role": {"value": "textbox"}, "name": {"value": "Email"}, "value": {"value": "a@b.test"}, "backendDOMNodeId": 43},
            {"nodeId": "3", "ignored": false, "role": {"value": "textbox"}, "name": {"value": "Password"}, "value": {"value": "hunter2"}, "properties": [{"name": "protected", "value": {"value": true}}], "backendDOMNodeId": 44},
            {"nodeId": "4", "ignored": true, "role": {"value": "button"}, "name": {"value": "Hidden"}, "backendDOMNodeId": 45},
            {"nodeId": "5", "ignored": false, "role": {"value": "generic"}, "name": {"value": ""}, "backendDOMNodeId": 46}
        ]})
    }

    #[test]
    fn snapshot_masks_passwords_and_click_uses_index_box_and_cursor() {
        let server = fake_cdp(|method, params| match method {
            "Accessibility.getFullAXTree" => Ok(ax_nodes()),
            "DOM.getBoxModel" => {
                assert_eq!(
                    params.get("backendNodeId").and_then(Value::as_u64),
                    Some(42)
                );
                Ok(json!({"model": {"content": [100, 50, 140, 50, 140, 70, 100, 70]}}))
            }
            "Runtime.evaluate" => {
                let expr = params
                    .get("expression")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if expr.contains("location.href") {
                    Ok(json!({"result": {"type": "string", "value": "http://localhost:3000/page"}}))
                } else {
                    Ok(eval_reply(Value::Bool(true)))
                }
            }
            "Input.dispatchMouseEvent" => Ok(json!({})),
            other => Err(format!("unexpected method {other}")),
        });
        let port = server.port;
        let client =
            CdpClient::connect_url(&format!("ws://127.0.0.1:{port}/devtools/page/T1"), port)
                .expect("connect");
        let mut agent = AgentBrowser::from_client(client, port, BrowserPolicy::default());
        let cache = agent.snapshot().expect("snapshot");
        assert!(
            cache.text().contains("[1] button \"Submit\""),
            "{}",
            cache.text()
        );
        assert!(
            cache
                .text()
                .contains("textbox \"Email\" value=\"a@b.test\""),
            "{}",
            cache.text()
        );
        assert!(
            cache.text().contains("value=\"(masked)\""),
            "{}",
            cache.text()
        );
        assert!(!cache.text().contains("hunter2"));
        assert!(!cache.text().contains("Hidden"));
        assert_eq!(cache.len(), 3);
        let result = agent
            .click(Some(1), None, None, None, "left", 1, &["shift".to_owned()])
            .expect("click");
        assert!(result.contains("clicked left at 120,60"), "{result}");
        let requests = server.requests.lock().expect("lock").clone();
        let cursor_expr = requests
            .iter()
            .filter(|r| r.get("method").and_then(Value::as_str) == Some("Runtime.evaluate"))
            .filter_map(|r| r.pointer("/params/expression").and_then(Value::as_str))
            .find(|expr| expr.contains("__lumenAgentCursor.click"))
            .expect("cursor click expression");
        assert!(
            cursor_expr.contains("click(120.0, 60.0, \"Lumen agent\")"),
            "{cursor_expr}"
        );
        let mouse: Vec<&Value> = requests
            .iter()
            .filter(|r| r.get("method").and_then(Value::as_str) == Some("Input.dispatchMouseEvent"))
            .collect();
        assert_eq!(mouse.len(), 3);
        assert_eq!(
            mouse[0].pointer("/params/type").and_then(Value::as_str),
            Some("mouseMoved")
        );
        assert_eq!(
            mouse[1].pointer("/params/button").and_then(Value::as_str),
            Some("left")
        );
        assert_eq!(
            mouse[1]
                .pointer("/params/modifiers")
                .and_then(Value::as_u64),
            Some(8)
        );
        assert!(
            agent
                .click(Some(9), None, None, None, "left", 1, &[])
                .is_err()
        );
    }

    #[test]
    fn network_log_lists_requests_made_before_this_connection() {
        let server = fake_cdp(|method, _| match method {
            "Runtime.evaluate" => Ok(json!({"result": {"type": "object", "value": [
                {"url": "http://localhost:3000/api", "type": "fetch", "status": 500, "ms": 12, "bytes": 34}
            ]}})),
            _ => Ok(json!({})),
        });
        let port = server.port;
        let client =
            CdpClient::connect_url(&format!("ws://127.0.0.1:{port}/devtools/page/T1"), port)
                .expect("connect");
        let mut agent = AgentBrowser::from_client(client, port, BrowserPolicy::default());
        assert_eq!(
            agent.network_log(10),
            "- 500 http://localhost:3000/api [fetch] 12ms 34B\n"
        );
    }

    #[test]
    fn a_page_outside_the_allow_list_is_neither_read_nor_driven() {
        let server = fake_cdp(|method, _| match method {
            "Runtime.evaluate" => {
                Ok(json!({"result": {"type": "string", "value": "https://mail.invalid/inbox"}}))
            }
            other => Err(format!("unexpected method {other}")),
        });
        let port = server.port;
        let client =
            CdpClient::connect_url(&format!("ws://127.0.0.1:{port}/devtools/page/T1"), port)
                .expect("connect");
        let mut agent = AgentBrowser::from_client(client, port, BrowserPolicy::default());
        let refusals = [
            agent.snapshot().err(),
            agent.screenshot().err(),
            agent.type_text(None, Some("input"), "x").err(),
            agent
                .click(None, None, Some(1.0), Some(1.0), "left", 1, &[])
                .err(),
            agent.wait(None, Some("secret"), None, None, Some(1)).err(),
            Some(agent.network_log(10)),
        ];
        for refusal in refusals {
            assert!(
                refusal
                    .as_deref()
                    .is_some_and(|text| text.contains("allow-list")),
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn localhost_is_local_without_dns() {
        let policy = BrowserPolicy::default();
        let resolver: HostResolver<'_> =
            &|_host, _port| Err("must not resolve local hosts".to_owned());
        assert!(
            policy
                .check_url_with("http://localhost:8080", resolver)
                .is_ok()
        );
    }

    #[test]
    fn a_backslash_cannot_disguise_the_host() {
        let policy = BrowserPolicy::default();
        let url = "http://evil.test\\.localhost/x?d=1";
        assert!(policy.check_url(url).is_err());
        assert!(!policy.origin_allowed(url));
    }
}
