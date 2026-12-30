//! Chrome DevTools Protocol client over a local or remote WebSocket.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::emulation::DevicePreset;
use super::events::{ConsoleEntry, EventLog, NetworkEntry};
use super::{target, ws};
use crate::codec::base64_decode;
use crate::error::{IntegrationsError, ResultExt};

const CALL_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_SLICE: Duration = Duration::from_millis(40);
/// Longest single poll while waiting for a page load to go idle.
const IDLE_POLL_SLICE: Duration = Duration::from_millis(80);
/// Upper bound on one `poll_events` call however long the caller asks for.
const MAX_POLL_TIMEOUT: Duration = Duration::from_secs(5);

/// Computed style properties summarised for design annotations.
/// Longest edge of an element screenshot, in CSS px.
const MAX_ELEMENT_SHOT_PX: f64 = 1600.0;
const CAPTURE_ELEMENT_JS: &str = r#"(selector) => {
  let el;
  try { el = document.querySelector(selector); } catch (e) { return 'ERR:' + (e && e.message ? e.message : String(e)); }
  if (!el) return null;
  const cs = window.getComputedStyle(el);
  const keys = ['display','position','color','background-color','background-image','font-family','font-size','font-weight','font-style','line-height','letter-spacing','text-align','margin','padding','border','border-radius','width','height','box-sizing','flex-direction','justify-content','align-items','gap','grid-template-columns','box-shadow','opacity','overflow','z-index','transform','transition','cursor'];
  const css = keys.map(function(k) { return k + ': ' + cs.getPropertyValue(k); }).join('; ');
  return JSON.stringify({ html: el.outerHTML, css: css, selector: selector });
}"#;

/// In-page find: collects text-node matches, selects the active one and exposes
/// highlights through the CSS Custom Highlight API when available.
pub(super) const FIND_JS: &str = r#"(opts) => {
  const q = String(opts.query || '');
  const cs = !!opts.caseSensitive;
  if (!q) return JSON.stringify({ matches: 0, index: null });
  let st = window.__lumenFind;
  if (!st || st.query !== q || st.cs !== cs || !st.nodes || st.nodes.length === 0) {
    const nodes = [];
    const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, {
      acceptNode: function(node) {
        const parent = node.parentElement;
        if (!parent) return NodeFilter.FILTER_REJECT;
        const tag = parent.tagName;
        if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEXTAREA') return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      }
    });
    const needle = cs ? q : q.toLowerCase();
    let node;
    while ((node = walker.nextNode())) {
      const hay = cs ? node.nodeValue : node.nodeValue.toLowerCase();
      let from = 0;
      let at;
      while ((at = hay.indexOf(needle, from)) !== -1) {
        nodes.push({ node: node, start: at, end: at + q.length });
        from = at + q.length;
        if (nodes.length >= 5000) break;
      }
      if (nodes.length >= 5000) break;
    }
    st = { query: q, cs: cs, nodes: nodes, index: -1 };
    window.__lumenFind = st;
  }
  const total = st.nodes.length;
  if (total === 0) { st.index = -1; window.getSelection().removeAllRanges(); return JSON.stringify({ matches: 0, index: null }); }
  if (opts.direction === 'next') st.index = (st.index + 1) % total;
  else if (opts.direction === 'prev') st.index = (st.index - 1 + total) % total;
  else st.index = st.index < 0 || st.index >= total ? 0 : st.index;
  const hit = st.nodes[st.index];
  const range = document.createRange();
  range.setStart(hit.node, hit.start);
  range.setEnd(hit.node, hit.end);
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
  const el = hit.node.parentElement;
  if (el && el.scrollIntoView) el.scrollIntoView({ block: 'center', inline: 'nearest' });
  if (window.CSS && CSS.highlights && typeof Highlight === 'function') {
    try {
      CSS.highlights.set('lumen-find', new Highlight(...st.nodes.map(function(item) {
        const r = document.createRange();
        r.setStart(item.node, item.start);
        r.setEnd(item.node, item.end);
        return r;
      })));
      CSS.highlights.set('lumen-find-active', new Highlight(range));
    } catch (e) {}
  }
  return JSON.stringify({ matches: total, index: st.index });
}"#;

pub(super) const CLEAR_FIND_JS: &str = r#"() => {
  if (window.CSS && CSS.highlights) {
    CSS.highlights.delete('lumen-find');
    CSS.highlights.delete('lumen-find-active');
  }
  if (window.__lumenFind) window.__lumenFind.index = -1;
  const selection = window.getSelection();
  if (selection) selection.removeAllRanges();
  return true;
}"#;

/// Monotonic CDP command id, kept distinct from other numeric counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallId(u64);

impl CallId {
    const fn new(id: u64) -> Self {
        Self(id)
    }

    const fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for CallId {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

/// Minimal Chrome DevTools Protocol client over a WebSocket connection.
#[derive(Debug)]
pub struct CdpClient {
    stream: ws::WsStream,
    next_id: CallId,
    log: EventLog,
    loading: bool,
    url: String,
    title: String,
    original_ua: Option<String>,
    device: Option<&'static str>,
}

/// Navigation/loading snapshot of the attached page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageState {
    pub url: String,
    pub title: String,
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
}

/// One entry of the session history.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
}

/// Session history returned by `Page.getNavigationHistory`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavigationHistory {
    pub current_index: i64,
    #[serde(default)]
    pub entries: Vec<HistoryEntry>,
}

/// Outcome of a find-in-page step.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FindResult {
    pub matches: usize,
    pub index: Option<usize>,
}

/// Direction of a find-in-page step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindDirection {
    Initial,
    Next,
    Prev,
}

impl FindDirection {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Next => "next",
            Self::Prev => "prev",
        }
    }
}

/// Any message from the browser; events carry no `id`.
#[derive(Deserialize)]
struct Message {
    id: Option<u64>,
    error: Option<ProtocolError>,
    result: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

#[derive(Deserialize)]
struct ProtocolError {
    code: Option<i64>,
    message: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Evaluation {
    exception_details: Option<ExceptionDetails>,
    result: Option<RemoteObject>,
}

#[derive(Deserialize)]
struct ExceptionDetails {
    exception: Option<RemoteObject>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct RemoteObject {
    description: Option<String>,
    value: Option<Value>,
}

#[derive(Deserialize)]
struct Captured {
    html: String,
    css: String,
    selector: Option<String>,
}

/// Outcome of one incoming message for the call with id `id`.
#[cfg(test)]
enum Reply {
    /// An event or a response to another call.
    Unrelated,
    Done(Result<Value, IntegrationsError>),
}

#[cfg(test)]
fn parse_reply(
    data: &[u8],
    id: impl Into<CallId>,
    method: &str,
) -> Result<Reply, IntegrationsError> {
    let id = id.into().get();
    let message: Message = serde_json::from_slice(data).ctx("invalid CDP JSON response")?;
    if message.id != Some(id) {
        return Ok(Reply::Unrelated);
    }
    Ok(Reply::Done(match message.error {
        Some(error) => {
            let detail = error.message.as_deref().unwrap_or("unknown error");
            Err(match error.code {
                Some(code) => format!("CDP error ({code}) for {method}: {detail}").into(),
                None => format!("CDP error for {method}: {detail}").into(),
            })
        }
        None => Ok(message.result.unwrap_or(Value::Null)),
    }))
}

fn from_result<T: DeserializeOwned>(result: Value, what: &str) -> Result<T, IntegrationsError> {
    serde_json::from_value(result).ctx(format_args!("unexpected {what} response"))
}

/// By-value result of a `Runtime.evaluate`, or the JavaScript error text.
fn evaluation_value(result: Value) -> Result<Value, IntegrationsError> {
    let evaluation: Evaluation = from_result(result, "Runtime.evaluate")?;
    if let Some(details) = evaluation.exception_details {
        let detail = details
            .exception
            .and_then(|exception| exception.description)
            .or(details.text)
            .unwrap_or_else(|| "evaluation failed".to_owned());
        return Err(format!("JavaScript evaluation error: {detail}").into());
    }
    Ok(evaluation
        .result
        .and_then(|object| object.value)
        .unwrap_or(Value::Null))
}

fn value_as_string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned).or_else(|| {
        value
            .get("result")
            .and_then(|result| result.get("value"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    })
}

/// Site data group cleared by [`CdpClient::clear_data`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearKind {
    Cookies,
    Storage,
    Cache,
    All,
}

/// Human label of what [`ClearKind`] clears.
pub fn clear_data_summary(kind: ClearKind) -> &'static str {
    match kind {
        ClearKind::Cookies => "cookies",
        ClearKind::Storage => "site storage",
        ClearKind::Cache => "HTTP cache",
        ClearKind::All => "cookies, cache and site storage",
    }
}

/// Decode base64 screenshot payload returned by `Page.captureScreenshot`.
pub fn decode_screenshot_data(data: &str) -> Result<Vec<u8>, IntegrationsError> {
    base64_decode(data)
        .map_err(|err| format!("invalid screenshot base64: {err}"))
        .map_err(IntegrationsError::from)
}

impl CdpClient {
    /// Connect to the browser's page target on `127.0.0.1:port`.
    pub fn connect(port: u16, url_hint: Option<&str>) -> Result<Self, IntegrationsError> {
        let ws_url = target::find_page_ws_url(port, url_hint)?;
        Self::connect_url(&ws_url, port)
    }

    /// Connect to a specific page target id on `port`.
    pub fn connect_target(port: u16, target_id: &str) -> Result<Self, IntegrationsError> {
        let ws_url = target::page_ws_url(port, target_id)?;
        Self::connect_url(&ws_url, port)
    }

    /// Connect to a `ws://` or `wss://` DevTools endpoint directly. `default_port`
    /// applies only to URLs without a port.
    pub fn connect_url(ws_url: &str, default_port: u16) -> Result<Self, IntegrationsError> {
        Ok(Self {
            stream: ws::connect(ws_url, default_port)?,
            next_id: CallId::new(1),
            log: EventLog::default(),
            loading: false,
            url: String::new(),
            title: String::new(),
            original_ua: None,
            device: None,
        })
    }

    /// Enable the page/runtime/log/network domains so events flow into the logs.
    pub(crate) fn enable_observability(&mut self) -> Result<(), IntegrationsError> {
        self.call("Page.enable", json!({}))?;
        self.call("Runtime.enable", json!({}))?;
        self.call("Log.enable", json!({}))?;
        self.call("Network.enable", json!({}))?;
        Ok(())
    }

    /// Send a CDP command and return its `result` object. Events that arrive
    /// while waiting are recorded in the console/network logs.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, IntegrationsError> {
        if method.trim().is_empty() {
            return Err("CDP method must not be empty".to_owned().into());
        }
        let id = self.next_id.get();
        self.next_id = CallId::new(id.wrapping_add(1));
        let request = json!({"id": id, "method": method, "params": params}).to_string();
        ws::send_text(&mut self.stream, &request)
            .map_err(|err| format!("CDP send failed for {method}: {err}"))?;
        let deadline = Instant::now() + CALL_TIMEOUT;
        loop {
            if Instant::now() >= deadline {
                return Err(format!("CDP call {method} timed out").into());
            }
            let data = ws::read_message(&mut self.stream)
                .map_err(|err| format!("CDP receive failed for {method}: {err}"))?;
            let message: Message =
                serde_json::from_slice(&data).ctx("invalid CDP JSON response")?;
            if message.id == Some(id) {
                if let Some(method_name) = message.method {
                    self.record_event(&method_name, message.params.unwrap_or(Value::Null));
                }
                return match message.error {
                    Some(error) => {
                        let detail = error.message.as_deref().unwrap_or("unknown error");
                        Err(match error.code {
                            Some(code) => {
                                format!("CDP error ({code}) for {method}: {detail}").into()
                            }
                            None => format!("CDP error for {method}: {detail}").into(),
                        })
                    }
                    None => Ok(message.result.unwrap_or(Value::Null)),
                };
            }
            if let Some(method_name) = message.method {
                self.record_event(&method_name, message.params.unwrap_or(Value::Null));
            }
        }
    }

    /// Wait for an in-flight page load to finish, polling events as it goes.
    /// Returns after `timeout` even if no load event arrives (pages that never
    /// fire one must not block the command forever).
    pub fn wait_until_idle(&mut self, timeout: Duration) -> Result<(), IntegrationsError> {
        let deadline = Instant::now() + timeout;
        while self.loading && Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            self.poll_events(remaining.min(IDLE_POLL_SLICE))?;
        }
        Ok(())
    }

    /// Read events for up to `timeout`, returning how many were recorded.
    pub fn poll_events(&mut self, timeout: Duration) -> Result<usize, IntegrationsError> {
        let deadline = Instant::now() + timeout.min(MAX_POLL_TIMEOUT);
        self.stream.set_read_timeout(Some(POLL_SLICE))?;
        let mut count = 0usize;
        let outcome = loop {
            if Instant::now() >= deadline {
                break Ok(count);
            }
            match ws::read_message_timeout(&mut self.stream, POLL_SLICE) {
                Ok(Some(data)) => {
                    let message: Message = match serde_json::from_slice(&data) {
                        Ok(message) => message,
                        Err(err) => break Err(format!("invalid CDP JSON response: {err}")),
                    };
                    if let Some(method) = message.method {
                        self.record_event(&method, message.params.unwrap_or(Value::Null));
                        count += 1;
                    }
                }
                // A quiet slice: no frame began yet, keep waiting until the deadline.
                Ok(None) => {}
                Err(err) => break Err(format!("CDP receive failed while polling: {err}")),
            }
        };
        let restore = self.stream.set_read_timeout(Some(DEFAULT_READ_TIMEOUT));
        outcome
            .and_then(|count| Ok(restore.map(|()| count)?))
            .map_err(IntegrationsError::from)
    }

    fn record_event(&mut self, method: &str, params: Value) {
        match method {
            "Page.frameStartedLoading" => self.loading = true,
            "Page.frameStoppedLoading" | "Page.loadEventFired" => {
                self.loading = false;
            }
            "Page.frameNavigated" => {
                if let Some(frame) = params.get("frame")
                    && frame.get("parentId").is_none()
                {
                    if let Some(url) = frame.get("url").and_then(Value::as_str) {
                        self.url = url.to_owned();
                    }
                    if let Some(name) = frame.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        self.title = name.to_owned();
                    }
                    self.loading = false;
                }
            }
            "Page.navigatedWithinDocument" => {
                if let Some(url) = params.get("url").and_then(Value::as_str) {
                    self.url = url.to_owned();
                }
            }
            "Page.frameNameUpdated" => {
                if let Some(name) = params.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    self.title = name.to_owned();
                }
            }
            _ => {}
        }
        self.log.apply(method, &params);
    }

    /// Whether the page has reported an in-flight load event.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Console entries recorded so far (oldest first, capped).
    pub fn console_log(&self) -> &std::collections::VecDeque<ConsoleEntry> {
        self.log.console()
    }

    /// Network entries recorded so far (oldest first, capped).
    pub fn network_log(&self) -> &std::collections::VecDeque<NetworkEntry> {
        self.log.network()
    }

    /// Navigate the page target to `url`.
    pub fn navigate(&mut self, url: &str) -> Result<(), IntegrationsError> {
        let result = self.call("Page.navigate", json!({"url": url}))?;
        match result.get("errorText").and_then(Value::as_str) {
            Some(error_text) if !error_text.is_empty() => {
                Err(format!("navigation to {url} failed: {error_text}").into())
            }
            _ => {
                self.url = url.to_owned();
                self.loading = true;
                Ok(())
            }
        }
    }

    /// Evaluate a JavaScript expression and return its by-value result.
    pub fn evaluate(&mut self, expr: &str) -> Result<Value, IntegrationsError> {
        let result = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expr,
                "returnByValue": true,
                "awaitPromise": true
            }),
        )?;
        evaluation_value(result)
    }

    /// Session history of the attached page.
    pub(crate) fn navigation_history(&mut self) -> Result<NavigationHistory, IntegrationsError> {
        let result = self.call("Page.getNavigationHistory", json!({}))?;
        from_result(result, "Page.getNavigationHistory")
    }

    /// Go back one entry in the session history. False when already at the start.
    pub fn back(&mut self) -> Result<bool, IntegrationsError> {
        let history = self.navigation_history()?;
        let Some(entry) = history
            .entries
            .get(usize::try_from(history.current_index.saturating_sub(1)).unwrap_or(0))
            .filter(|_| history.current_index > 0)
        else {
            return Ok(false);
        };
        let entry_id = entry.id;
        let url = entry.url.clone();
        self.call("Page.navigateToHistoryEntry", json!({"entryId": entry_id}))?;
        if !url.is_empty() {
            self.url = url;
        }
        self.loading = true;
        Ok(true)
    }

    /// Go forward one entry in the session history. False at the end.
    pub fn forward(&mut self) -> Result<bool, IntegrationsError> {
        let history = self.navigation_history()?;
        let next_index = history.current_index.saturating_add(1);
        let next_index = usize::try_from(next_index).unwrap_or(usize::MAX);
        if history.current_index < 0 || next_index >= history.entries.len() {
            return Ok(false);
        }
        let entry = &history.entries[next_index];
        let (entry_id, url) = (entry.id, entry.url.clone());
        self.call("Page.navigateToHistoryEntry", json!({"entryId": entry_id}))?;
        if !url.is_empty() {
            self.url = url;
        }
        self.loading = true;
        Ok(true)
    }

    /// Reload the page, optionally bypassing the cache.
    pub fn reload(&mut self, ignore_cache: bool) -> Result<(), IntegrationsError> {
        self.call("Page.reload", json!({"ignoreCache": ignore_cache}))?;
        self.loading = true;
        Ok(())
    }

    /// Stop loading the page.
    pub fn stop_loading(&mut self) -> Result<(), IntegrationsError> {
        self.call("Page.stopLoading", json!({}))?;
        self.loading = false;
        Ok(())
    }

    /// URL, title and back/forward availability from the session history.
    pub fn page_state(&mut self) -> Result<PageState, IntegrationsError> {
        let history = self.navigation_history()?;
        let current = usize::try_from(history.current_index)
            .ok()
            .and_then(|index| history.entries.get(index));
        let url = current
            .map(|entry| entry.url.clone())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| self.url.clone());
        let title = current
            .map(|entry| entry.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.title.clone());
        Ok(PageState {
            url,
            title,
            can_back: history.current_index > 0,
            can_forward: history.current_index >= 0
                && usize::try_from(history.current_index)
                    .ok()
                    .is_some_and(|index| index + 1 < history.entries.len()),
            loading: self.loading,
        })
    }

    /// Current document URL (`location.href`).
    pub fn current_url(&mut self) -> Result<String, IntegrationsError> {
        let value = self.evaluate("location.href")?;
        value_as_string(&value)
            .ok_or_else(|| "location.href returned no string".to_owned())
            .map_err(IntegrationsError::from)
    }

    /// Current document title.
    pub fn current_title(&mut self) -> Result<String, IntegrationsError> {
        let value = self.evaluate("document.title")?;
        value_as_string(&value)
            .ok_or_else(|| "document.title returned no string".to_owned())
            .map_err(IntegrationsError::from)
    }

    /// Find `query` on the page and select the first/next/previous match.
    pub fn find_in_page(
        &mut self,
        query: &str,
        direction: FindDirection,
        case_sensitive: bool,
    ) -> Result<FindResult, IntegrationsError> {
        if query.is_empty() {
            return Ok(FindResult {
                matches: 0,
                index: None,
            });
        }
        let options = json!({
            "query": query,
            "direction": direction.as_str(),
            "caseSensitive": case_sensitive,
        });
        let value = self.evaluate(&format!("({FIND_JS})({options})"))?;
        let text = value
            .as_str()
            .ok_or_else(|| "find_in_page returned no result".to_owned())?;
        serde_json::from_str(text).ctx("invalid find_in_page result")
    }

    /// Clear find highlights and selection.
    pub fn clear_find(&mut self) -> Result<(), IntegrationsError> {
        self.evaluate(&format!("({CLEAR_FIND_JS})()")).map(|_| ())
    }

    /// Apply a device emulation preset (view metrics, touch, user agent).
    pub fn emulate_device(&mut self, preset: &DevicePreset) -> Result<(), IntegrationsError> {
        if self.original_ua.is_none() {
            self.original_ua = self
                .evaluate("navigator.userAgent")
                .ok()
                .and_then(|value| value_as_string(&value));
        }
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": preset.width,
                "height": preset.height,
                "deviceScaleFactor": preset.device_scale_factor,
                "mobile": preset.mobile,
                "screenWidth": preset.width,
                "screenHeight": preset.height,
            }),
        )?;
        self.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled": preset.mobile}),
        )?;
        self.call(
            "Emulation.setUserAgentOverride",
            json!({
                "userAgent": preset.user_agent,
                "acceptLanguage": "en-US,en;q=0.9",
            }),
        )?;
        self.device = Some(preset.id);
        Ok(())
    }

    /// Drop viewport/touch/user-agent overrides.
    pub fn clear_emulation(&mut self) -> Result<(), IntegrationsError> {
        self.call("Emulation.clearDeviceMetricsOverride", json!({}))?;
        self.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled": false}),
        )?;
        if let Some(ua) = self.original_ua.clone() {
            self.call("Emulation.setUserAgentOverride", json!({"userAgent": ua}))?;
        }
        self.device = None;
        Ok(())
    }

    /// Active device preset id, if emulation was applied on this connection.
    pub fn device(&self) -> Option<&'static str> {
        self.device
    }

    /// Clear all cookies in the browser profile.
    pub fn clear_cookies(&mut self) -> Result<(), IntegrationsError> {
        self.call("Network.clearBrowserCookies", json!({}))
            .map(|_| ())
    }

    /// Set imported cookies in the browser profile with `Network.setCookies`.
    pub fn import_cookies(
        &mut self,
        cookies: &[super::cookies::ImportedCookie],
    ) -> Result<(), IntegrationsError> {
        if cookies.is_empty() {
            return Ok(());
        }
        self.call(
            "Network.setCookies",
            super::cookies::set_cookies_params(cookies),
        )
        .map(|_| ())
    }

    /// Clear localStorage/sessionStorage and origin storage for the current page.
    pub fn clear_storage(&mut self) -> Result<(), IntegrationsError> {
        let _ = self.evaluate(
            "(() => { try { localStorage.clear(); sessionStorage.clear(); } catch (e) {} return true; })()",
        );
        let origin = self
            .evaluate("location.origin")
            .ok()
            .and_then(|value| value_as_string(&value))
            .unwrap_or_default();
        if origin.is_empty() || origin == "null" {
            return Ok(());
        }
        self.call(
            "Storage.clearDataForOrigin",
            json!({"origin": origin, "storageTypes": "all"}),
        )
        .map(|_| ())
    }

    /// Clear the HTTP cache.
    pub fn clear_cache(&mut self) -> Result<(), IntegrationsError> {
        self.call("Network.clearBrowserCache", json!({}))
            .map(|_| ())
    }

    /// Clear cookies, cache and site storage.
    pub fn clear_browsing_data(&mut self) -> Result<(), IntegrationsError> {
        self.clear_cookies()?;
        self.clear_cache()?;
        self.clear_storage()
    }

    /// Clear one group of browsing data.
    pub fn clear_data(&mut self, kind: ClearKind) -> Result<(), IntegrationsError> {
        match kind {
            ClearKind::Cookies => self.clear_cookies(),
            ClearKind::Storage => self.clear_storage(),
            ClearKind::Cache => self.clear_cache(),
            ClearKind::All => self.clear_browsing_data(),
        }
    }

    /// Capture the current page as PNG bytes.
    pub fn screenshot_png(&mut self) -> Result<Vec<u8>, IntegrationsError> {
        #[derive(Deserialize)]
        struct Screenshot {
            data: String,
        }
        let result = self.call("Page.captureScreenshot", json!({"format": "png"}))?;
        let shot: Screenshot = from_result(result, "Page.captureScreenshot")
            .map_err(|_| "Page.captureScreenshot response missing data".to_owned())?;
        decode_screenshot_data(&shot.data)
    }

    /// PNG of the element `selector` alone, clipped from the page (large elements are cut to
    /// their top-left 1600 CSS px).
    pub fn element_screenshot(&mut self, selector: &str) -> Result<Vec<u8>, IntegrationsError> {
        let selector_json = serde_json::to_string(selector).ctx("failed to encode selector")?;
        let value = self.evaluate(&format!(
            "((s)=>{{const e=document.querySelector(s);if(!e)return null;\
e.scrollIntoView({{block:'nearest',inline:'nearest'}});const r=e.getBoundingClientRect();\
return JSON.stringify([r.left+window.scrollX,r.top+window.scrollY,r.width,r.height]);}})({selector_json})"
        ))?;
        let rect: [f64; 4] = value
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .ok_or_else(|| format!("no element matches selector: {selector}"))?;
        let [x, y, width, height] = rect;
        if !(width >= 1.0 && height >= 1.0) {
            return Err("the element has no visible area".to_owned().into());
        }
        #[derive(Deserialize)]
        struct Screenshot {
            data: String,
        }
        let clip = json!({
            "x": x, "y": y,
            "width": width.min(MAX_ELEMENT_SHOT_PX), "height": height.min(MAX_ELEMENT_SHOT_PX),
            "scale": 1,
        });
        let result = self.call(
            "Page.captureScreenshot",
            json!({"format": "png", "clip": clip, "captureBeyondViewport": true}),
        )?;
        let shot: Screenshot = from_result(result, "Page.captureScreenshot")
            .map_err(|_| "Page.captureScreenshot response missing data".to_owned())?;
        decode_screenshot_data(&shot.data)
    }

    /// Capture outer HTML, computed CSS summary and selector for `selector`.
    pub fn capture_element(
        &mut self,
        selector: &str,
    ) -> Result<(String, String, String), IntegrationsError> {
        let selector = selector.trim();
        if selector.is_empty() {
            return Err("selector must not be empty".to_owned().into());
        }
        let selector_json = serde_json::to_string(selector).ctx("failed to encode selector")?;
        let value = self.evaluate(&format!("({CAPTURE_ELEMENT_JS})({selector_json})"))?;
        if value.is_null() {
            return Err(format!("no element matches selector: {selector}").into());
        }
        let text = value
            .as_str()
            .ok_or_else(|| format!("unexpected capture_element result for selector: {selector}"))?;
        if let Some(detail) = text.strip_prefix("ERR:") {
            return Err(format!("invalid selector `{selector}`: {detail}").into());
        }
        let captured: Captured = serde_json::from_str(text).ctx("invalid capture_element JSON")?;
        Ok((
            captured.html,
            captured.css,
            captured.selector.unwrap_or_else(|| selector.to_owned()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Write;
    use std::net::TcpListener;
    use ws::test_support::{read_client_frame, server_text_frame};

    fn header_value(request: &str, name: &str) -> Option<String> {
        request.split("\r\n").skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    }

    #[test]
    fn replies_match_by_id_and_map_protocol_errors() -> Result<(), IntegrationsError> {
        let reply = |text: &str| parse_reply(text.as_bytes(), 7, "Page.navigate");
        assert!(matches!(
            reply(r#"{"method":"Page.loadEventFired","params":{}}"#)?,
            Reply::Unrelated
        ));
        assert!(matches!(
            reply(r#"{"id":6,"result":{}}"#)?,
            Reply::Unrelated
        ));
        match reply(r#"{"id":7,"result":{"frameId":"F"}}"#)? {
            Reply::Done(Ok(value)) => assert_eq!(value, json!({"frameId": "F"})),
            _ => return Err(IntegrationsError::Message("expected result".to_owned())),
        }
        match reply(r#"{"id":7}"#)? {
            Reply::Done(Ok(value)) => assert!(value.is_null()),
            _ => {
                return Err(IntegrationsError::Message(
                    "expected null result".to_owned(),
                ));
            }
        }
        match reply(r#"{"id":7,"error":{"code":-32601,"message":"nope"}}"#)? {
            Reply::Done(Err(err)) => {
                assert_eq!(err, "CDP error (-32601) for Page.navigate: nope");
            }
            _ => return Err(IntegrationsError::Message("expected error".to_owned())),
        }
        match reply(r#"{"id":7,"error":{}}"#)? {
            Reply::Done(Err(err)) => {
                assert_eq!(err, "CDP error for Page.navigate: unknown error");
            }
            _ => return Err(IntegrationsError::Message("expected error".to_owned())),
        }
        assert!(reply("not json").is_err());
        Ok(())
    }

    #[test]
    fn evaluation_value_extracts_values_and_exceptions() {
        assert_eq!(
            evaluation_value(json!({"result": {"type": "number", "value": 42}})),
            Ok(json!(42))
        );
        assert_eq!(
            evaluation_value(json!({"result": {"type": "undefined"}})),
            Ok(Value::Null)
        );
        assert_eq!(evaluation_value(json!({})), Ok(Value::Null));
        // A null `exceptionDetails` is not an exception.
        assert_eq!(
            evaluation_value(json!({"exceptionDetails": null, "result": {"value": "ok"}})),
            Ok(json!("ok"))
        );
        let described = json!({"exceptionDetails": {"text": "Uncaught", "exception": {"description": "ReferenceError: x"}}});
        assert_eq!(
            evaluation_value(described),
            Err("JavaScript evaluation error: ReferenceError: x"
                .to_owned()
                .into())
        );
        let text_only = json!({"exceptionDetails": {"text": "Uncaught"}});
        assert_eq!(
            evaluation_value(text_only),
            Err("JavaScript evaluation error: Uncaught".to_owned().into())
        );
        assert_eq!(
            evaluation_value(json!({"exceptionDetails": {}})),
            Err("JavaScript evaluation error: evaluation failed"
                .to_owned()
                .into())
        );
    }

    /// Fake browser: answers `/json/list`, upgrades one websocket and replies
    /// to each queued CDP request with the paired JSON text (`$ID` = request id).
    fn fake_browser(
        replies: Vec<String>,
    ) -> (
        u16,
        std::thread::JoinHandle<Result<Vec<Value>, IntegrationsError>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let port = listener.local_addr().expect("local addr").port();
        let handle = std::thread::spawn(move || -> Result<Vec<Value>, IntegrationsError> {
            // First connection: HTTP /json/list discovery.
            let (mut http_conn, _) = listener
                .accept()
                .map_err(|err| format!("accept http: {err}"))?;
            let request = ws::read_http_head(&mut http_conn, 16 * 1024)?;
            if !request.starts_with("GET /json/list") {
                return Err(format!("unexpected discovery request: {request}").into());
            }
            let body = format!(
                "[{{\"type\":\"page\",\"url\":\"http://app.invalid/app\",\"title\":\"App\",\"webSocketDebuggerUrl\":\"ws://127.0.0.1:{port}/devtools/page/T1\"}}]"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            http_conn
                .write_all(response.as_bytes())
                .map_err(|err| format!("write discovery response: {err}"))?;
            drop(http_conn);

            // Second connection: WebSocket upgrade, then request/reply pairs.
            let (mut ws_conn, _) = listener
                .accept()
                .map_err(|err| format!("accept ws: {err}"))?;
            let _ = ws_conn.set_read_timeout(Some(Duration::from_secs(5)));
            let request = ws::read_http_head(&mut ws_conn, 16 * 1024)?;
            if !request.starts_with("GET /devtools/page/T1") {
                return Err(format!("unexpected ws request: {request}").into());
            }
            let key = header_value(&request, "sec-websocket-key")
                .ok_or_else(|| "missing Sec-WebSocket-Key".to_owned())?;
            let accept = ws::accept_key(&key);
            ws_conn
                .write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").as_bytes())
                .map_err(|err| format!("write upgrade response: {err}"))?;
            let mut seen = Vec::new();
            for reply in replies {
                let (opcode, payload) = read_client_frame(&mut ws_conn)?;
                if opcode != 0x1 {
                    return Err(format!("expected text frame, got {opcode}").into());
                }
                let message: Value = serde_json::from_slice(&payload)
                    .map_err(|err| format!("invalid cdp request json: {err}"))?;
                let id = message
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("missing cdp id")?;
                // An unrelated event first: the client must skip it.
                let event = server_text_frame(br#"{"method":"Page.frameNavigated","params":{}}"#);
                ws_conn
                    .write_all(&event)
                    .map_err(|err| format!("write event: {err}"))?;
                let text = reply.replace("$ID", &id.to_string());
                ws_conn
                    .write_all(&server_text_frame(text.as_bytes()))
                    .map_err(|err| format!("write reply: {err}"))?;
                seen.push(message);
            }
            Ok(seen)
        });
        (port, handle)
    }

    #[test]
    fn cdp_connect_and_evaluate_against_fake_websocket_server() -> Result<(), IntegrationsError> {
        let (port, handle) = fake_browser(vec![
            r#"{"id":$ID,"result":{"result":{"type":"number","value":42}}}"#.to_owned(),
        ]);
        let mut client = CdpClient::connect(port, Some("app.invalid"))?;
        let value = client.evaluate("6 * 7")?;
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        assert_eq!(value, json!(42));
        assert_eq!(seen[0]["method"], "Runtime.evaluate");
        assert_eq!(seen[0]["params"]["expression"], "6 * 7");
        assert_eq!(seen[0]["params"]["returnByValue"], true);
        Ok(())
    }
}
