//! Chrome DevTools Protocol client over a local or remote WebSocket.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::emulation::{DevicePreset, device_preset};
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
    pub fn enable_observability(&mut self) -> Result<(), IntegrationsError> {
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

    /// Last URL seen from navigation events/calls.
    pub fn cached_url(&self) -> &str {
        &self.url
    }

    /// Console entries recorded so far (oldest first, capped).
    pub fn console_log(&self) -> &std::collections::VecDeque<ConsoleEntry> {
        self.log.console()
    }

    /// Network entries recorded so far (oldest first, capped).
    pub fn network_log(&self) -> &std::collections::VecDeque<NetworkEntry> {
        self.log.network()
    }

    pub fn clear_console(&mut self) {
        self.log.clear_console();
    }

    pub fn clear_network(&mut self) {
        self.log.clear_network();
    }

    pub fn clear_logs(&mut self) {
        self.log.clear();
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
    pub fn navigation_history(&mut self) -> Result<NavigationHistory, IntegrationsError> {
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

    /// Apply a preset looked up by id.
    pub fn emulate_device_by_id(&mut self, id: &str) -> Result<(), IntegrationsError> {
        let preset = device_preset(id).ok_or_else(|| format!("unknown device preset: {id}"))?;
        self.emulate_device(preset)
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
    use crate::browser::emulation::DEVICE_PRESETS;
    use crate::codec::base64_encode;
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
    fn screenshot_base64_decodes_png_header() -> Result<(), IntegrationsError> {
        let png_magic: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let decoded = decode_screenshot_data(&base64_encode(&png_magic))?;
        assert_eq!(decoded, png_magic);
        assert!(decode_screenshot_data("not base64!!").is_err());
        Ok(())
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

    /// Fake server that takes extra raw server frames to write before replies.
    fn fake_browser_frames(
        steps: Vec<(Vec<Vec<u8>>, String)>,
        wait_for_close: bool,
    ) -> (
        u16,
        std::thread::JoinHandle<Result<Vec<Value>, IntegrationsError>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let port = listener.local_addr().expect("local addr").port();
        let handle = std::thread::spawn(move || -> Result<Vec<Value>, IntegrationsError> {
            let (mut http_conn, _) = listener
                .accept()
                .map_err(|err| format!("accept http: {err}"))?;
            let _ = ws::read_http_head(&mut http_conn, 16 * 1024)?;
            let body = format!(
                "[{{\"type\":\"page\",\"url\":\"http://app.invalid/app\",\"id\":\"T1\",\"title\":\"App\",\"webSocketDebuggerUrl\":\"ws://127.0.0.1:{port}/devtools/page/T1\"}}]"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            http_conn
                .write_all(response.as_bytes())
                .map_err(|err| format!("write discovery response: {err}"))?;
            drop(http_conn);
            let (mut ws_conn, _) = listener
                .accept()
                .map_err(|err| format!("accept ws: {err}"))?;
            let _ = ws_conn.set_read_timeout(Some(Duration::from_secs(5)));
            let request = ws::read_http_head(&mut ws_conn, 16 * 1024)?;
            let key = header_value(&request, "sec-websocket-key")
                .ok_or_else(|| "missing Sec-WebSocket-Key".to_owned())?;
            let accept = ws::accept_key(&key);
            ws_conn
                .write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").as_bytes())
                .map_err(|err| format!("write upgrade response: {err}"))?;
            let mut seen = Vec::new();
            for (frames, reply) in steps {
                let (_opcode, payload) = read_client_frame(&mut ws_conn)?;
                let message: Value = serde_json::from_slice(&payload)
                    .map_err(|err| format!("invalid cdp request json: {err}"))?;
                let id = message
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("missing cdp id")?;
                for frame in frames {
                    ws_conn
                        .write_all(&frame)
                        .map_err(|err| format!("write event: {err}"))?;
                }
                let text = reply.replace("$ID", &id.to_string());
                ws_conn
                    .write_all(&server_text_frame(text.as_bytes()))
                    .map_err(|err| format!("write reply: {err}"))?;
                seen.push(message);
            }
            if wait_for_close {
                // Keep the socket open until the client drops it, so a poll times out
                // instead of observing a peer close.
                let _ = read_client_frame(&mut ws_conn);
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

    #[test]
    fn navigate_screenshot_and_capture_element_map_replies() -> Result<(), IntegrationsError> {
        let png = base64_encode(&[0x89, b'P', b'N', b'G']);
        let captured =
            json!({"html": "<b>x</b>", "css": "color: red", "selector": "b"}).to_string();
        let (port, handle) = fake_browser(vec![
            r#"{"id":$ID,"result":{"frameId":"F","errorText":"net::ERR_FAILED"}}"#.to_owned(),
            r#"{"id":$ID,"result":{"frameId":"F"}}"#.to_owned(),
            format!(r#"{{"id":$ID,"result":{{"data":"{png}"}}}}"#),
            r#"{"id":$ID,"result":{}}"#.to_owned(),
            r#"{"id":$ID,"result":{"result":{"value":null}}}"#.to_owned(),
            format!(
                r#"{{"id":$ID,"result":{{"result":{{"value":{}}}}}}}"#,
                serde_json::to_string(&captured).map_err(|err| err.to_string())?
            ),
            r#"{"id":$ID,"error":{"code":-32000,"message":"boom"}}"#.to_owned(),
        ]);
        let mut client = CdpClient::connect(port, None)?;
        let err = client
            .navigate("https://bad.test")
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(
            err,
            "navigation to https://bad.test failed: net::ERR_FAILED"
        );
        client.navigate("https://ok.test")?;
        assert_eq!(client.screenshot_png()?, vec![0x89, b'P', b'N', b'G']);
        let err = client
            .screenshot_png()
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(err, "Page.captureScreenshot response missing data");
        let err = client
            .capture_element("#gone")
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(err, "no element matches selector: #gone");
        assert_eq!(
            client.capture_element("b")?,
            (
                "<b>x</b>".to_owned(),
                "color: red".to_owned(),
                "b".to_owned()
            )
        );
        let err = client
            .call("Page.reload", json!({}))
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(err, "CDP error (-32000) for Page.reload: boom");
        assert!(client.call(" ", json!({})).is_err());
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        assert_eq!(seen.len(), 7);
        assert_eq!(seen[1]["params"]["url"], "https://ok.test");
        let expression = seen[4]["params"]["expression"].as_str().unwrap_or_default();
        assert!(expression.ends_with(")(\"#gone\")"), "{expression}");
        Ok(())
    }

    #[test]
    fn history_back_forward_reload_and_stop_issue_expected_commands()
    -> Result<(), IntegrationsError> {
        let history_mid = r#"{"id":$ID,"result":{"currentIndex":1,"entries":[{"id":10,"url":"http://a.test/","title":"A"},{"id":11,"url":"http://b.test/","title":"B"},{"id":12,"url":"http://c.test/","title":"C"}]}}"#;
        let history_first = r#"{"id":$ID,"result":{"currentIndex":0,"entries":[{"id":10,"url":"http://a.test/","title":"A"},{"id":11,"url":"http://b.test/","title":"B"}]}}"#;
        let history_last = r#"{"id":$ID,"result":{"currentIndex":1,"entries":[{"id":10,"url":"http://a.test/","title":"A"},{"id":11,"url":"http://b.test/","title":"B"}]}}"#;
        let (port, handle) = fake_browser(vec![
            history_mid.to_owned(),                 // page_state
            history_mid.to_owned(),                 // back history
            r#"{"id":$ID,"result":{}}"#.to_owned(), // navigateToHistoryEntry 10? index 0 -> id 10
            history_mid.to_owned(),                 // forward history
            r#"{"id":$ID,"result":{}}"#.to_owned(), // navigateToHistoryEntry 12
            r#"{"id":$ID,"result":{}}"#.to_owned(), // reload
            r#"{"id":$ID,"result":{}}"#.to_owned(), // stopLoading
            history_first.to_owned(),               // back at start -> false
            history_last.to_owned(),                // forward at end -> false
        ]);
        let mut client = CdpClient::connect(port, None)?;
        let state = client.page_state()?;
        assert_eq!(state.url, "http://b.test/");
        assert_eq!(state.title, "B");
        assert!(state.can_back && state.can_forward);
        assert!(client.back()?);
        assert!(client.forward()?);
        client.reload(true)?;
        client.stop_loading()?;
        assert!(!client.back()?);
        assert!(!client.forward()?);
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        assert_eq!(seen.len(), 9);
        assert_eq!(seen[0]["method"], "Page.getNavigationHistory");
        assert_eq!(seen[2]["method"], "Page.navigateToHistoryEntry");
        assert_eq!(seen[2]["params"]["entryId"], 10);
        assert_eq!(seen[4]["params"]["entryId"], 12);
        assert_eq!(seen[5]["method"], "Page.reload");
        assert_eq!(seen[5]["params"]["ignoreCache"], true);
        assert_eq!(seen[6]["method"], "Page.stopLoading");
        Ok(())
    }

    #[test]
    fn events_are_captured_during_calls_and_polling() -> Result<(), IntegrationsError> {
        let event_console = server_text_frame(
            br#"{"method":"Runtime.consoleAPICalled","params":{"type":"error","args":[{"type":"string","value":"boom"}]}}"#,
        );
        let event_request = server_text_frame(
            br#"{"method":"Network.requestWillBeSent","params":{"requestId":"r1","request":{"method":"GET","url":"https://app.test/"}}}"#,
        );
        let event_loading =
            server_text_frame(br#"{"method":"Page.frameStartedLoading","params":{"frameId":"F"}}"#);
        let (port, handle) = fake_browser_frames(
            vec![
                (
                    vec![event_console.clone(), event_request.clone(), event_loading.clone()],
                    r#"{"id":$ID,"result":{}}"#.to_owned(),
                ),
                (
                    vec![server_text_frame(
                        br#"{"method":"Network.responseReceived","params":{"requestId":"r1","response":{"status":200,"mimeType":"text/html","url":"https://app.test/"}}}"#,
                    )],
                    r#"{"id":$ID,"result":{}}"#.to_owned(),
                ),
            ],
            true,
        );
        let mut client = CdpClient::connect(port, None)?;
        client.call("Page.enable", json!({}))?;
        assert_eq!(client.console_log().len(), 1);
        assert_eq!(client.console_log()[0].text, "boom");
        assert_eq!(client.network_log().len(), 1);
        assert!(client.loading());
        // Second event arrives before the next reply.
        client.call("Network.enable", json!({}))?;
        assert_eq!(client.network_log()[0].status, Some(200));
        // No events pending: poll times out cleanly without failing.
        let count = client.poll_events(Duration::from_millis(120))?;
        assert_eq!(count, 0);
        drop(client);
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        assert_eq!(seen.len(), 2);
        Ok(())
    }

    #[test]
    fn find_and_device_emulation_commands_are_wired() -> Result<(), IntegrationsError> {
        let find_reply = json!({"matches": 3, "index": Some(1)}).to_string();
        let find_reply = serde_json::to_string(&find_reply).map_err(|err| err.to_string())?;
        let (port, handle) = fake_browser(vec![
            format!(r#"{{"id":$ID,"result":{{"result":{{"value":{find_reply}}}}}}}"#),
            r#"{"id":$ID,"result":{"result":{"type":"string","value":"Mozilla/5.0 Orig"}}}"#
                .to_owned(),
            r#"{"id":$ID,"result":{}}"#.to_owned(), // setDeviceMetricsOverride
            r#"{"id":$ID,"result":{}}"#.to_owned(), // setTouchEmulationEnabled
            r#"{"id":$ID,"result":{}}"#.to_owned(), // setUserAgentOverride
            r#"{"id":$ID,"result":{}}"#.to_owned(), // clearDeviceMetricsOverride
            r#"{"id":$ID,"result":{}}"#.to_owned(), // setTouchEmulationEnabled false
            r#"{"id":$ID,"result":{}}"#.to_owned(), // setUserAgentOverride original
            r#"{"id":$ID,"result":{}}"#.to_owned(), // clearBrowserCookies
            r#"{"id":$ID,"result":{"result":{"type":"string","value":"cleared"}}}"#.to_owned(), // localStorage clear
            r#"{"id":$ID,"result":{"result":{"type":"string","value":"https://app.test"}}}"#
                .to_owned(), // location.origin
            r#"{"id":$ID,"result":{}}"#.to_owned(), // Storage.clearDataForOrigin
        ]);
        let mut client = CdpClient::connect(port, None)?;
        let found = client.find_in_page("needle", FindDirection::Next, false)?;
        assert_eq!(found.matches, 3);
        assert_eq!(found.index, Some(1));
        let preset = DEVICE_PRESETS.first().ok_or("no preset")?;
        client.emulate_device(preset)?;
        assert_eq!(client.device(), Some(preset.id));
        client.clear_emulation()?;
        assert_eq!(client.device(), None);
        client.clear_cookies()?;
        client.clear_storage()?;
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        let methods: Vec<&str> = seen
            .iter()
            .filter_map(|message| message.get("method").and_then(Value::as_str))
            .collect();
        assert_eq!(methods[0], "Runtime.evaluate");
        let find_expr = seen[0]["params"]["expression"].as_str().unwrap_or_default();
        assert!(
            find_expr.contains("needle") && find_expr.contains("\"next\""),
            "{find_expr}"
        );
        assert_eq!(
            methods,
            vec![
                "Runtime.evaluate",
                "Runtime.evaluate",
                "Emulation.setDeviceMetricsOverride",
                "Emulation.setTouchEmulationEnabled",
                "Emulation.setUserAgentOverride",
                "Emulation.clearDeviceMetricsOverride",
                "Emulation.setTouchEmulationEnabled",
                "Emulation.setUserAgentOverride",
                "Network.clearBrowserCookies",
                "Runtime.evaluate",
                "Runtime.evaluate",
                "Storage.clearDataForOrigin",
            ]
        );
        assert_eq!(seen[2]["params"]["width"], preset.width);
        assert_eq!(seen[2]["params"]["mobile"], preset.mobile);
        assert_eq!(seen[11]["params"]["origin"], "https://app.test");
        assert_eq!(seen[11]["params"]["storageTypes"], "all");
        Ok(())
    }

    #[test]
    fn import_cookies_sends_one_set_cookies_call_with_every_attribute()
    -> Result<(), IntegrationsError> {
        let (port, handle) = fake_browser(vec![r#"{"id":$ID,"result":{}}"#.to_owned()]);
        let mut client = CdpClient::connect(port, None)?;
        let cookie = crate::browser::ImportedCookie {
            name: "sid".to_owned(),
            value: "v".to_owned(),
            domain: ".fixture.test".to_owned(),
            path: "/".to_owned(),
            expires: Some(4_102_444_800.0),
            secure: true,
            http_only: true,
            same_site: Some("Lax".to_owned()),
        };
        client.import_cookies(&[])?;
        client.import_cookies(&[cookie])?;
        let seen = handle
            .join()
            .map_err(|_| "fake server thread panicked".to_owned())??;
        assert_eq!(seen.len(), 1, "an empty import sends nothing");
        assert_eq!(seen[0]["method"], "Network.setCookies");
        let sent = &seen[0]["params"]["cookies"][0];
        assert_eq!(sent["name"], "sid");
        assert_eq!(sent["domain"], ".fixture.test");
        assert_eq!(sent["httpOnly"], true);
        assert_eq!(sent["sameSite"], "Lax");
        Ok(())
    }

    #[test]
    fn unknown_device_preset_is_rejected() -> Result<(), IntegrationsError> {
        let (port, handle) = fake_browser(vec![]);
        let mut client = CdpClient::connect(port, None)?;
        let err = client
            .emulate_device_by_id("nope")
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(err, "unknown device preset: nope");
        drop(client);
        let _ = handle.join();
        Ok(())
    }
}
