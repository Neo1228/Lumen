//! Page-target discovery through the DevTools `/json/list` endpoint.

use crate::error::IntegrationsError;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ResultExt;
use crate::http;

/// One entry of `/json/list`; every field is optional on the wire.
#[derive(Deserialize)]
struct Target {
    #[serde(rename = "type")]
    kind: Option<String>,
    url: Option<String>,
    id: Option<String>,
    #[serde(rename = "webSocketDebuggerUrl")]
    ws_url: Option<String>,
    title: Option<String>,
}

struct Page {
    url: String,
    ws_url: String,
    title: String,
}

/// One open page target of the browser.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageTarget {
    pub id: String,
    pub url: String,
    pub title: String,
    pub ws_url: String,
}

/// Every page tab currently open on the browser at `port` (non-devtools pages
/// first, in the browser's order).
pub fn list_pages(port: u16) -> Result<Vec<PageTarget>, IntegrationsError> {
    let list = fetch_list(port)?;
    let mut targets: Vec<PageTarget> = list
        .into_iter()
        .filter_map(|value| serde_json::from_value::<Target>(value).ok())
        .filter(|target| target.kind.as_deref() == Some("page"))
        .filter_map(|target| {
            let id = target.id?;
            let ws_url = target
                .ws_url
                .unwrap_or_else(|| format!("ws://127.0.0.1:{port}/devtools/page/{id}"));
            Some(PageTarget {
                id,
                url: target.url.unwrap_or_default(),
                title: target.title.unwrap_or_default(),
                ws_url,
            })
        })
        .collect();
    targets.sort_by_key(|target| target.url.starts_with("devtools://"));
    Ok(targets)
}

/// WebSocket URL of the page target with `id`.
pub(super) fn page_ws_url(port: u16, id: &str) -> Result<String, IntegrationsError> {
    let id = id.trim();
    if id.is_empty() {
        return Err("page target id must not be empty".to_owned().into());
    }
    list_pages(port)?
        .into_iter()
        .find(|target| target.id == id)
        .map(|target| target.ws_url)
        .ok_or_else(|| format!("no page target {id} on DevTools port {port}"))
        .map_err(IntegrationsError::from)
}

/// Websocket URL of the best page target on `port`: the one whose URL contains
/// `url_hint`, else the first page that is not a `devtools://` window.
/// Overall budget for one DevTools `/json/list` request.
const LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// TCP connect budget for `/json/list` on loopback.
const LIST_CONNECT_TIMEOUT: Duration = Duration::from_millis(800);

pub(super) fn find_page_ws_url(
    port: u16,
    url_hint: Option<&str>,
) -> Result<String, IntegrationsError> {
    select_page(fetch_list(port)?, port, url_hint)
}

/// Title of the page [`find_page_ws_url`] would pick, once the browser has one: Chrome reports
/// the URL itself as the title until the document has loaded, and that is not a title.
pub(super) fn page_title(port: u16, url_hint: Option<&str>) -> Option<String> {
    let list = fetch_list(port).ok()?;
    title_of(list, port, url_hint)
}

/// Browser-level WebSocket URL from `/json/version`: the endpoint that owns `Target.createTarget`
/// and `Target.closeTarget`.
fn browser_ws_url(port: u16) -> Result<String, IntegrationsError> {
    let url = format!("http://127.0.0.1:{port}/json/version");
    let agent = http::agent(LIST_TIMEOUT, LIST_CONNECT_TIMEOUT);
    let mut response = agent
        .get(&url)
        .call()
        .ctx(format_args!("failed to query {url}"))?;
    let status = response.status().as_u16();
    let body = http::read_text(&mut response).ctx(format_args!("failed to read {url}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("DevTools endpoint {url} returned HTTP {status}: {body}").into());
    }
    let version: Value =
        serde_json::from_str(&body).ctx(format_args!("invalid DevTools version from {url}"))?;
    version
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)
        .filter(|ws| !ws.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{url} has no browser WebSocket URL").into())
}

/// A URL a new tab may open: a web address or the blank page. Anything else (a `javascript:` or
/// `file:` URL, control characters) is refused before it reaches the browser.
fn tab_url_allowed(url: &str) -> bool {
    let url = url.trim();
    !url.is_empty()
        && !url.chars().any(char::is_control)
        && (url == "about:blank" || url.starts_with("http://") || url.starts_with("https://"))
}

/// `Target.createTarget` parameters.
fn create_target_params(url: &str, background: bool, new_window: bool) -> Value {
    let mut params = serde_json::json!({"url": url.trim(), "newWindow": new_window});
    if background && !new_window {
        params["background"] = Value::Bool(true);
    }
    params
}

/// Open a new tab (or window) on the browser at `port` through CDP `Target.createTarget` and
/// return its target id. `background` keeps the browser's focus on the current tab.
pub fn create_tab(
    port: u16,
    url: &str,
    background: bool,
    new_window: bool,
) -> Result<String, IntegrationsError> {
    if !tab_url_allowed(url) {
        return Err(format!("refusing to open {url:?} in a new tab").into());
    }
    let ws_url = browser_ws_url(port)?;
    let mut client = super::cdp::CdpClient::connect_url(&ws_url, port)?;
    let result = client.call(
        "Target.createTarget",
        create_target_params(url, background, new_window),
    )?;
    result
        .get("targetId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Target.createTarget returned no targetId".to_owned().into())
}

/// Close the tab `id` through CDP `Target.closeTarget`. False when the browser reports it was not
/// closed (already gone).
pub fn close_tab(port: u16, id: &str) -> Result<bool, IntegrationsError> {
    let id = id.trim();
    if id.is_empty() || id.chars().any(char::is_control) {
        return Err("tab id must not be empty".to_owned().into());
    }
    let ws_url = browser_ws_url(port)?;
    let mut client = super::cdp::CdpClient::connect_url(&ws_url, port)?;
    let result = client.call("Target.closeTarget", serde_json::json!({"targetId": id}))?;
    Ok(result
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(true))
}

/// True when the page holds something the user typed or changed that a reload would lose: the
/// flag the live view's observer sets on any input, or a form field that no longer has its
/// default value (same-origin frames included).
const TYPED_INPUT_JS: &str = r#"(() => {
  const typed = (w) => {
    if (w.__lumenTyped) return true;
    for (const el of w.document.querySelectorAll('input,textarea,select')) {
      const kind = el.type;
      if (el.tagName === 'SELECT') {
        const options = [...el.options];
        if (options.some((o) => o.defaultSelected)
            && options.some((o) => o.selected !== o.defaultSelected)) return true;
      } else if (kind === 'checkbox' || kind === 'radio') {
        if (el.checked !== el.defaultChecked) return true;
      } else if (kind === 'file') {
        if (el.value) return true;
      } else if (kind !== 'range' && kind !== 'color' && el.value !== el.defaultValue) {
        return true;
      }
    }
    for (const frame of w.document.querySelectorAll('iframe')) {
      try { if (frame.contentWindow && typed(frame.contentWindow)) return true; } catch (e) {}
    }
    return false;
  };
  return typed(window);
})()"#;

/// Close the tab `id` to free its memory, unless that would lose typed input. False when the tab
/// was kept: it holds input, or the page could not say that it holds none.
pub fn discard_tab(port: u16, id: &str) -> Result<bool, IntegrationsError> {
    let answer = super::cdp::CdpClient::connect_url(&page_ws_url(port, id)?, port)?.call(
        "Runtime.evaluate",
        serde_json::json!({"expression": TYPED_INPUT_JS, "returnByValue": true}),
    )?;
    if answer.pointer("/result/value").and_then(Value::as_bool) != Some(false) {
        return Ok(false);
    }
    close_tab(port, id)
}

fn fetch_list(port: u16) -> Result<Vec<Value>, IntegrationsError> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    let agent = http::agent(LIST_TIMEOUT, LIST_CONNECT_TIMEOUT);
    let mut response = agent
        .get(&url)
        .call()
        .ctx(format_args!("failed to query {url}"))?;
    let status = response.status().as_u16();
    let body = http::read_text(&mut response).ctx(format_args!("failed to read {url}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("DevTools endpoint {url} returned HTTP {status}: {body}").into());
    }
    serde_json::from_str(&body).ctx(format_args!("invalid DevTools target list from {url}"))
}

fn select_page(
    list: Vec<Value>,
    port: u16,
    url_hint: Option<&str>,
) -> Result<String, IntegrationsError> {
    chosen_page(list, port, url_hint).map(|page| page.ws_url)
}

fn title_of(list: Vec<Value>, port: u16, url_hint: Option<&str>) -> Option<String> {
    let page = chosen_page(list, port, url_hint).ok()?;
    let title = page.title.trim();
    (!title.is_empty() && title != page.url).then(|| title.to_owned())
}

fn chosen_page(
    list: Vec<Value>,
    port: u16,
    url_hint: Option<&str>,
) -> Result<Page, IntegrationsError> {
    let pages: Vec<Page> = list
        .into_iter()
        .filter_map(|value| serde_json::from_value::<Target>(value).ok())
        .filter(|target| target.kind.as_deref() == Some("page"))
        .filter_map(|target| {
            let ws_url = target.ws_url.or_else(|| {
                target
                    .id
                    .map(|id| format!("ws://127.0.0.1:{port}/devtools/page/{id}"))
            })?;
            Some(Page {
                url: target.url.unwrap_or_default(),
                ws_url,
                title: target.title.unwrap_or_default(),
            })
        })
        .collect();
    let hinted = url_hint
        .map(str::trim)
        .filter(|hint| !hint.is_empty())
        .and_then(|hint| pages.iter().find(|page| page.url.contains(hint)));
    let chosen = hinted
        .or_else(|| {
            pages
                .iter()
                .find(|page| !page.url.starts_with("devtools://"))
        })
        .or(pages.first())
        .ok_or_else(|| format!("no page target found on DevTools port {port}"))?;
    Ok(Page {
        url: chosen.url.clone(),
        ws_url: chosen.ws_url.clone(),
        title: chosen.title.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DevTools port with one page whose typed-input check answers `typed`. Returns the port
    /// and the methods the browser was asked to run.
    fn fake_devtools(typed: Value) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use crate::browser::ws;
        use crate::browser::ws::test_support::{read_client_frame, server_text_frame};
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let methods = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = std::sync::Arc::clone(&methods);
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let Ok(head) = ws::read_http_head(&mut stream, 16 * 1024) else {
                    continue;
                };
                let key = head.split("\r\n").find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("sec-websocket-key")
                        .then(|| value.trim().to_owned())
                });
                let Some(key) = key else {
                    let body = if head.starts_with("GET /json/list") {
                        format!(
                            r#"[{{"type":"page","id":"T1","url":"https://app.invalid/","webSocketDebuggerUrl":"ws://127.0.0.1:{port}/page"}}]"#
                        )
                    } else {
                        format!(r#"{{"webSocketDebuggerUrl":"ws://127.0.0.1:{port}/browser"}}"#)
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    continue;
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                    ws::accept_key(&key)
                );
                while let Ok((0x1, payload)) = read_client_frame(&mut stream) {
                    let Ok(message) = serde_json::from_slice::<Value>(&payload) else {
                        break;
                    };
                    let method = message["method"].as_str().unwrap_or_default().to_owned();
                    let result = if method == "Runtime.evaluate" {
                        serde_json::json!({"result": {"value": typed}})
                    } else {
                        serde_json::json!({"success": true})
                    };
                    recorded.lock().expect("lock").push(method);
                    let reply = serde_json::json!({"id": message["id"], "result": result});
                    let _ = stream.write_all(&server_text_frame(reply.to_string().as_bytes()));
                }
            }
        });
        (port, methods)
    }

    #[test]
    fn discarding_keeps_a_tab_with_typed_input() {
        for (typed, closes) in [
            (Value::Bool(false), true),
            (Value::Bool(true), false),
            (Value::Null, false),
        ] {
            let (port, methods) = fake_devtools(typed.clone());
            assert_eq!(discard_tab(port, "T1").expect("discard"), closes, "{typed}");
            assert_eq!(
                methods
                    .lock()
                    .expect("lock")
                    .iter()
                    .any(|method| method == "Target.closeTarget"),
                closes,
                "{typed}"
            );
        }
    }

    /// `select_page` on a JSON document; a non-array document is an error.
    fn select(body: &str, port: u16, hint: Option<&str>) -> Result<String, String> {
        let list: Vec<Value> = serde_json::from_str(body).map_err(|err| err.to_string())?;
        Ok(select_page(list, port, hint)?)
    }

    const LIST: &str = r#"[
        {"type":"background_page","url":"chrome-extension://x","webSocketDebuggerUrl":"ws://h:1/ext"},
        {"type":"page","url":"devtools://devtools/bundled/inspector.html","id":"D1"},
        {"type":"page","url":"http://app.invalid/app","title":"App","webSocketDebuggerUrl":"ws://h:1/app"},
        {"type":"page","url":"http://other.test/","id":"O1"},
        null, "junk", {"type":"page","url":"no-socket-no-id"}
    ]"#;

    /// Against a real headless browser: a tab created through `Target.createTarget` is listed,
    /// and `Target.closeTarget` removes it. Run with `LUMEN_CHROME_E2E=1 cargo test -- --ignored
    /// real_browser_creates_and_closes_tabs`.
    #[test]
    #[ignore = "needs an installed Chrome and LUMEN_CHROME_E2E=1"]
    fn real_browser_creates_and_closes_tabs() {
        if lumen_common::proc::login_env::var("LUMEN_CHROME_E2E").as_deref() != Ok("1") {
            return;
        }
        let browser = super::super::discover::find_browser().expect("a Chrome-family browser");
        let dir = std::env::temp_dir().join(format!("lumen-tab-e2e-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut child = lumen_common::proc::command(browser)
            .arg(format!("--user-data-dir={}", dir.display()))
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "about:blank",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("start browser");
        let port_file = dir.join("DevToolsActivePort");
        let mut port = None;
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(&port_file)
                && let Some(first) = text.lines().next()
                && let Ok(found) = first.trim().parse::<u16>()
            {
                port = Some(found);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let outcome = port.map(|port| {
            let before = list_pages(port).expect("list").len();
            let id = create_tab(port, "about:blank", true, false).expect("create");
            let listed = list_pages(port).expect("list");
            let created = listed.iter().any(|tab| tab.id == id);
            assert!(close_tab(port, &id).expect("close"));
            std::thread::sleep(Duration::from_millis(300));
            let after = list_pages(port).expect("list").len();
            (before, listed.len(), created, after)
        });
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        let (before, during, created, after) = outcome.expect("DevToolsActivePort");
        assert!(created, "the new tab is listed");
        assert_eq!(during, before + 1);
        assert_eq!(after, before);
    }

    #[test]
    fn new_tab_urls_are_limited_to_web_pages() {
        assert!(tab_url_allowed("https://a.test/x"));
        assert!(tab_url_allowed(" http://localhost:3000 "));
        assert!(tab_url_allowed("about:blank"));
        for bad in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://a\n.test",
        ] {
            assert!(!tab_url_allowed(bad), "{bad:?}");
        }
    }

    #[test]
    fn create_target_params_background_only_without_a_new_window() {
        let tab = create_target_params(" https://a.test ", true, false);
        assert_eq!(tab["url"], "https://a.test");
        assert_eq!(tab["background"], true);
        assert_eq!(tab["newWindow"], false);
        let window = create_target_params("https://a.test", true, true);
        assert_eq!(window["newWindow"], true);
        assert!(window.get("background").is_none());
        assert!(
            create_target_params("https://a.test", false, false)
                .get("background")
                .is_none()
        );
    }

    #[test]
    fn hint_selects_matching_page_else_first_non_devtools_page() {
        assert_eq!(
            select(LIST, 9, Some("other.test")).as_deref(),
            Ok("ws://127.0.0.1:9/devtools/page/O1")
        );
        assert_eq!(
            select(LIST, 9, Some(" app.invalid ")).as_deref(),
            Ok("ws://h:1/app")
        );
        // Unmatched or blank hints fall back to the first non-devtools page.
        for hint in [None, Some(""), Some("nope.test")] {
            assert_eq!(select(LIST, 9, hint).as_deref(), Ok("ws://h:1/app"));
        }
    }

    #[test]
    fn page_targets_parse_from_the_devtools_list() {
        let list: Vec<Value> = serde_json::from_str(
            r#"[
                {"type":"background_page","url":"chrome-extension://x","id":"B1"},
                {"type":"page","url":"devtools://x","id":"D1","title":"DevTools","webSocketDebuggerUrl":"ws://h:1/d"},
                {"type":"page","url":"http://app.invalid/app","id":"A1","title":"App","webSocketDebuggerUrl":"ws://h:1/app"},
                {"type":"page","url":"http://other.test/","id":"O1"},
                null, "junk", {"type":"page","url":"no-socket-no-id"}
            ]"#,
        )
        .unwrap_or_default();
        let pages: Vec<PageTarget> = list
            .into_iter()
            .filter_map(|value| serde_json::from_value::<Target>(value).ok())
            .filter(|target| target.kind.as_deref() == Some("page"))
            .filter_map(|target| {
                let id = target.id?;
                Some(PageTarget {
                    id,
                    url: target.url.unwrap_or_default(),
                    title: target.title.unwrap_or_default(),
                    ws_url: target.ws_url.unwrap_or_else(|| "ws://fallback".to_owned()),
                })
            })
            .collect();
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[1].id, "A1");
        assert_eq!(pages[1].title, "App");
        assert_eq!(pages[1].url, "http://app.invalid/app");
        assert_eq!(pages[2].ws_url, "ws://fallback");
    }

    #[test]
    fn devtools_only_lists_still_resolve_and_empty_lists_fail() {
        let only = r#"[{"type":"page","url":"devtools://x","id":"D1"}]"#;
        assert_eq!(
            select(only, 5, None).as_deref(),
            Ok("ws://127.0.0.1:5/devtools/page/D1")
        );
        let err = select(r#"[{"type":"worker","id":"W"}]"#, 5, None);
        assert_eq!(
            err,
            Err("no page target found on DevTools port 5".to_owned())
        );
        assert!(select("{}", 5, None).is_err());
        assert!(select("not json", 5, None).is_err());
    }
}
