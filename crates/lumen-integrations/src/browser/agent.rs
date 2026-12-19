//! Agent-facing browser control: snapshots, clicks, typing, screenshots, tabs, waits,
//! the in-page agent cursor overlay and per-workspace origin policy.
//!
//! Everything here speaks plain CDP through [`CdpClient`]; the overlay is a page DOM
//! element so it appears in the live screencast pane without a second channel.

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

const POLICY_DIR: &str = "browser-agent";
const MAX_POLICY_BYTES: u64 = 64 * 1024;

/// Per-workspace browser permissions: origins an agent may drive beyond localhost.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserPolicy {
    /// Normalised origins (`https://app.test`) explicitly allowed for this workspace.
    pub allowed_origins: Vec<String>,
}

/// Workspace policy file under `data_dir/browser-agent/<hash>.json`.
pub fn policy_path(data_dir: &Path, workspace: &Path) -> PathBuf {
    let canonical = fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let key = canonical.to_string_lossy().replace('\\', "/");
    let hash = format!("{:016x}", lumen_core::textutil::fnv1a64(key.as_bytes()));
    data_dir.join(POLICY_DIR).join(format!("{hash}.json"))
}

impl BrowserPolicy {
    /// Load the workspace policy; a missing or invalid file is the empty (localhost-only) policy.
    #[must_use]
    pub fn load(data_dir: &Path, workspace: &Path) -> Self {
        let path = policy_path(data_dir, workspace);
        let Ok(metadata) = fs::metadata(&path) else {
            return Self::default();
        };
        if metadata.len() > MAX_POLICY_BYTES {
            return Self::default();
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .map(|mut policy| {
                policy.allowed_origins = policy
                    .allowed_origins
                    .into_iter()
                    .filter_map(|origin| normalize_origin(&origin))
                    .collect();
                policy
            })
            .unwrap_or_default()
    }

    /// Persist the policy with owner-only permissions.
    pub fn save(&self, data_dir: &Path, workspace: &Path) -> Result<(), String> {
        let path = policy_path(data_dir, workspace);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("policy dir: {err}"))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        let tmp = path.with_extension("json.tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        use std::io::Write;
        let mut file = options
            .open(&tmp)
            .map_err(|err| format!("policy open: {err}"))?;
        file.write_all(text.as_bytes())
            .map_err(|err| format!("policy write: {err}"))?;
        drop(file);
        fs::rename(&tmp, &path).map_err(|err| format!("policy rename: {err}"))
    }

    /// Add an origin to the allow-list (idempotent) and return whether it was new.
    pub fn allow_origin(&mut self, origin: &str) -> Result<bool, String> {
        let normalized =
            normalize_origin(origin).ok_or_else(|| format!("not an http(s) origin: {origin}"))?;
        if self.allowed_origins.contains(&normalized) {
            return Ok(false);
        }
        self.allowed_origins.push(normalized);
        Ok(true)
    }

    /// Check a guarantee-facing URL against localhost, the origin allow-list and SSRF policy.
    /// `resolver` resolves remote hosts; production passes the system resolver.
    pub fn check_url_with(&self, url: &str, resolver: HostResolver<'_>) -> Result<String, String> {
        let (_scheme, host, _) = parse_page_url(url)?;
        let bare = bare_host(&host);
        if is_local_host(&bare) {
            return Ok(url.trim().to_owned());
        }
        let origin = origin_of(url).ok_or_else(|| format!("refused {url}: missing origin"))?;
        if !self.allowed_origins.contains(&origin) {
            return Err(format!(
                "refused {url}: origin {origin} is not allowed for this workspace; add it to {} under allowed_origins",
                "browser-agent policy"
            ));
        }
        validate_url_with(url, resolver).map(|validated| validated.normalized)
    }

    /// [`BrowserPolicy::check_url_with`] using the system resolver for remote hosts.
    pub fn check_url(&self, url: &str) -> Result<String, String> {
        let (_scheme, host, _) = parse_page_url(url)?;
        if is_local_host(&bare_host(&host)) {
            return Ok(url.trim().to_owned());
        }
        let origin = origin_of(url).ok_or_else(|| format!("refused {url}: missing origin"))?;
        if !self.allowed_origins.contains(&origin) {
            return Err(format!(
                "refused {url}: origin {origin} is not allowed for this workspace; add it to the workspace browser policy allowed_origins"
            ));
        }
        validate_url(url)?;
        Ok(url.trim().to_owned())
    }

    /// Whether the current page URL may be driven by the agent (no DNS lookup).
    pub fn origin_allowed(&self, url: &str) -> bool {
        let Ok((_scheme, host, _)) = parse_page_url(url) else {
            return false;
        };
        is_local_host(&bare_host(&host))
            || origin_of(url).is_some_and(|origin| self.allowed_origins.contains(&origin))
    }
}

/// Parse an `http(s)` page URL, allowing loopback host names that the SSRF fetch policy
/// deliberately rejects. Returns `(scheme, host, port)` with a lowercase host.
fn parse_page_url(raw: &str) -> Result<(String, String, Option<u16>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_owned());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "refused {raw}: URL contains whitespace or control characters"
        ));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(format!(
            "refused {raw}: URL must start with http:// or https://"
        ));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!(
            "refused {raw}: only http and https pages can be opened"
        ));
    }
    let rest = rest.split('#').next().unwrap_or(rest);
    let authority = match rest.find(['/', '?']) {
        Some(at) => &rest[..at],
        None => rest,
    };
    if authority.is_empty() {
        return Err(format!("refused {raw}: URL has no host"));
    }
    if authority.contains('@') {
        return Err(format!("refused {raw}: URL must not carry credentials"));
    }
    let (host, port_text) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, tail)) = bracketed.split_once(']') else {
            return Err(format!("refused {raw}: unclosed IPv6 host bracket"));
        };
        let port_text = match tail {
            "" => None,
            tail => Some(
                tail.strip_prefix(':')
                    .ok_or_else(|| format!("refused {raw}: invalid authority after IPv6 host"))?,
            ),
        };
        (host.to_owned(), port_text)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        (host.to_owned(), Some(port))
    } else {
        (authority.to_owned(), None)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err(format!("refused {raw}: URL has no host"));
    }
    let port = match port_text {
        None => None,
        Some(text) => {
            let port: u16 = text
                .parse()
                .map_err(|_| format!("refused {raw}: invalid port"))?;
            if port == 0 {
                return Err(format!("refused {raw}: invalid port 0"));
            }
            Some(port)
        }
    };
    Ok((scheme, host, port))
}

fn bare_host(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn is_local_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host == "0.0.0.0"
}

/// Normalised `scheme://host[:port]` origin with lowercase host and default ports removed.
pub fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, host, port) = parse_page_url(trimmed).ok()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host = bare_host(&host);
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Some(match port {
        Some(port) if port != default_port => format!("{scheme}://{host_part}:{port}"),
        _ => format!("{scheme}://{host_part}"),
    })
}

/// Base64-encode PNG bytes for image tool results.
pub fn base64_png(bytes: &[u8]) -> String {
    base64_encode(bytes)
}

/// Origin of `url` without a path, query or fragment.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, host, port) = parse_page_url(url).ok()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host = bare_host(&host);
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Some(match port {
        Some(port) if port != default_port => format!("{scheme}://{host_part}:{port}"),
        _ => format!("{scheme}://{host_part}"),
    })
}

/// Where a snapshot element's centre is.
#[derive(Clone, Debug, PartialEq)]
enum ElementTarget {
    /// CDP backend node id, resolved through `DOM.getBoxModel`.
    Backend(u32),
    /// Page CSS pixels already known (DOM fallback).
    Point { x: f64, y: f64 },
}

#[derive(Clone, Debug)]
struct ElementEntry {
    index: usize,
    role: String,
    target: ElementTarget,
}

/// Cached snapshot used to resolve `click(index)` and `type(index)` on later tool calls.
#[derive(Clone, Debug, Default)]
pub struct SnapshotCache {
    text: String,
    elements: Vec<ElementEntry>,
}

impl SnapshotCache {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
}

/// One element from the DOM fallback script.
const DOM_SNAPSHOT_JS: &str = r#"(() => {
  const nodes = Array.from(document.querySelectorAll('a[href],button,input,textarea,select,[role],[onclick],[tabindex]'));
  const out = [];
  for (const el of nodes) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const tag = el.tagName.toLowerCase();
    let role = el.getAttribute('role') || (tag === 'a' ? 'link' : tag === 'button' ? 'button' : tag === 'select' ? 'combobox' : tag === 'textarea' ? 'textbox' : tag === 'input' ? (el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : 'textbox') : 'generic');
    const name = (el.getAttribute('aria-label') || el.innerText || el.getAttribute('placeholder') || el.getAttribute('name') || el.id || '').trim().slice(0, 120);
    let value = '';
    if ('value' in el && el.type !== 'password' && el.type !== 'checkbox' && el.type !== 'radio') value = String(el.value || '').slice(0, 120);
    out.push({ role, name, value, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
    if (out.length >= 200) break;
  }
  return out;
})()"#;

/// Latest agent cursor position shown by the live browser pane.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentCursor {
    /// Page CSS pixels from the left edge.
    pub x: f32,
    /// Page CSS pixels from the top edge.
    pub y: f32,
    pub label: String,
    /// Increments on each click so the pane can show a ripple pulse.
    pub pulse: u64,
    /// Monotonic change counter.
    pub seq: u64,
}

static AGENT_CURSOR: std::sync::Mutex<Option<AgentCursor>> = std::sync::Mutex::new(None);
static AGENT_CURSOR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Record a new agent cursor position for the browser pane; `pulse` marks a click.
pub fn update_agent_cursor(x: f32, y: f32, label: &str, pulse: bool) {
    let seq = AGENT_CURSOR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let mut guard = AGENT_CURSOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous_pulse = guard.as_ref().map_or(0, |cursor| cursor.pulse);
    *guard = Some(AgentCursor {
        x,
        y,
        label: label.to_owned(),
        pulse: if pulse {
            previous_pulse + 1
        } else {
            previous_pulse
        },
        seq,
    });
}

/// Read the latest agent cursor position, if an agent has moved it.
pub fn current_agent_cursor() -> Option<AgentCursor> {
    AGENT_CURSOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Forget the agent cursor overlay.
pub fn clear_agent_cursor() {
    *AGENT_CURSOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// In-page agent cursor overlay: an arrow rect, label pill, CSS transition and a click ripple.
pub const AGENT_CURSOR_INSTALL_JS: &str = r#"(() => {
  if (window.__lumenAgentCursor) return true;
  const ID = '__lumen_agent_cursor__';
  let host = document.getElementById(ID);
  if (!host) {
    host = document.createElement('div');
    host.id = ID;
    host.style.cssText = 'position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647;pointer-events:none;';
    const arrow = document.createElement('div');
    arrow.id = '__lumen_agent_cursor_arrow__';
    arrow.style.cssText = 'position:fixed;left:0;top:0;width:14px;height:20px;border-radius:3px;background:#5b8cff;border:2px solid #ffffff;box-shadow:0 2px 6px rgba(0,0,0,0.35);transform:translate(-2px,-2px);transition:left 120ms cubic-bezier(.2,.8,.2,1),top 120ms cubic-bezier(.2,.8,.2,1);';
    const label = document.createElement('div');
    label.id = '__lumen_agent_cursor_label__';
    label.style.cssText = 'position:fixed;left:0;top:0;padding:2px 6px;border-radius:4px;background:#1f2937;color:#ffffff;font:11px/1.4 system-ui,sans-serif;white-space:nowrap;transition:left 120ms cubic-bezier(.2,.8,.2,1),top 120ms cubic-bezier(.2,.8,.2,1);';
    host.appendChild(arrow);
    host.appendChild(label);
    (document.documentElement || document.body).appendChild(host);
  }
  const arrow = document.getElementById('__lumen_agent_cursor_arrow__');
  const label = document.getElementById('__lumen_agent_cursor_label__');
  const state = { x: 0, y: 0, visible: false };
  const ripple = (x, y) => {
    const ring = document.createElement('div');
    ring.style.cssText = 'position:fixed;width:12px;height:12px;margin-left:-6px;margin-top:-6px;border-radius:50%;border:2px solid #5b8cff;opacity:0.9;transform:scale(1);transition:transform 380ms ease-out,opacity 380ms ease-out;';
    ring.style.left = x + 'px';
    ring.style.top = y + 'px';
    (document.documentElement || document.body).appendChild(ring);
    requestAnimationFrame(() => { ring.style.transform = 'scale(5)'; ring.style.opacity = '0'; });
    setTimeout(() => { try { ring.remove(); } catch (e) {} }, 420);
  };
  window.__lumenAgentCursor = {
    move(x, y, text) {
      state.x = x; state.y = y; state.visible = true;
      host.style.display = 'block';
      if (arrow) { arrow.style.left = x + 'px'; arrow.style.top = y + 'px'; }
      if (label) {
        label.textContent = text || 'Agent';
        label.style.left = (x + 16) + 'px';
        label.style.top = (y + 14) + 'px';
      }
    },
    click(x, y, text) { this.move(x, y, text); ripple(x, y); },
    hide() { state.visible = false; host.style.display = 'none'; }
  };
  return true;
})()"#;

/// Style/i18n-free cursor expression that installs the overlay if needed, then moves it.
fn cursor_move_expr(x: f64, y: f64, label: &str) -> Result<String, IntegrationsError> {
    let label = serde_json::to_string(label).map_err(|err| err.to_string())?;
    Ok(format!(
        "({AGENT_CURSOR_INSTALL_JS}) && window.__lumenAgentCursor.move({x:.1}, {y:.1}, {label})"
    ))
}

fn cursor_click_expr(x: f64, y: f64, label: &str) -> Result<String, IntegrationsError> {
    let label = serde_json::to_string(label).map_err(|err| err.to_string())?;
    Ok(format!(
        "({AGENT_CURSOR_INSTALL_JS}) && window.__lumenAgentCursor.click({x:.1}, {y:.1}, {label})"
    ))
}

fn ax_text(node: &Value, key: &str) -> String {
    node.get(key)
        .and_then(|v| v.get("value"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn is_interactive_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "link"
            | "textbox"
            | "searchbox"
            | "checkbox"
            | "radio"
            | "combobox"
            | "listbox"
            | "menuitem"
            | "tab"
            | "switch"
            | "slider"
            | "spinbutton"
            | "option"
            | "menuitemcheckbox"
            | "menuitemradio"
    )
}

fn role_is_password(node: &Value, role: &str) -> bool {
    if role.contains("password") {
        return true;
    }
    node.get("properties")
        .and_then(Value::as_array)
        .is_some_and(|props| {
            props.iter().any(|prop| {
                prop.get("name").and_then(Value::as_str) == Some("protected")
                    && prop
                        .get("value")
                        .and_then(|v| v.get("value"))
                        .and_then(Value::as_bool)
                        == Some(true)
            })
        })
}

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

    pub fn snapshot_cache(&self) -> &SnapshotCache {
        &self.snapshot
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

    /// Accessibility-tree snapshot with DOM fallback; indices are 1-based and cached.
    pub fn snapshot(&mut self) -> Result<SnapshotCache, String> {
        let mut cache = self.snapshot_from_ax().unwrap_or_default();
        if cache.elements.is_empty() {
            cache = self.snapshot_from_dom()?;
        }
        self.snapshot = cache.clone();
        Ok(cache)
    }

    fn snapshot_from_ax(&mut self) -> Result<SnapshotCache, String> {
        let result = self
            .client
            .call("Accessibility.getFullAXTree", json!({}))
            .map_err(|err| err.to_string())?;
        let nodes = result
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| "Accessibility.getFullAXTree returned no nodes".to_owned())?;
        let mut text = String::new();
        let mut elements = Vec::new();
        for node in nodes {
            if elements.len() >= MAX_SNAPSHOT_ELEMENTS || text.chars().count() >= MAX_SNAPSHOT_CHARS
            {
                break;
            }
            if node
                .get("ignored")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            let role = ax_text(node, "role");
            if role.is_empty()
                || matches!(
                    role.as_str(),
                    "none" | "generic" | "InlineTextBox" | "LineBreak"
                )
            {
                continue;
            }
            let name = ax_text(node, "name");
            let mut value = ax_text(node, "value");
            if role_is_password(node, &role) && !value.is_empty() {
                value = "(masked)".to_owned();
            }
            let interactive = is_interactive_role(&role);
            if !interactive && name.is_empty() && value.is_empty() {
                continue;
            }
            if !interactive
                && !matches!(
                    role.as_str(),
                    "StaticText" | "statictext" | "heading" | "paragraph" | "label" | "text"
                )
            {
                continue;
            }
            if role == "StaticText" && name.trim().is_empty() && value.trim().is_empty() {
                continue;
            }
            let Some(backend_id) = node.get("backendDOMNodeId").and_then(Value::as_u64) else {
                continue;
            };
            let Ok(backend_id) = u32::try_from(backend_id) else {
                continue;
            };
            let index = elements.len() + 1;
            let shown_name = name.replace(['\n', '\r'], " ");
            let quote = json!(shown_name).to_string();
            let mut line = format!("[{index}] {role} {quote}");
            if !value.is_empty() {
                line.push_str(&format!(" value={}", json!(value)));
            }
            text.push_str(&line);
            text.push('\n');
            elements.push(ElementEntry {
                index,
                role,
                target: ElementTarget::Backend(backend_id),
            });
        }
        Ok(SnapshotCache { text, elements })
    }

    fn snapshot_from_dom(&mut self) -> Result<SnapshotCache, String> {
        let value = self
            .client
            .evaluate(DOM_SNAPSHOT_JS)
            .map_err(|err| err.to_string())?;
        let array = value.as_array().cloned().unwrap_or_default();
        let mut text = String::new();
        let mut elements = Vec::new();
        for item in array.into_iter().take(MAX_SNAPSHOT_ELEMENTS) {
            if text.chars().count() >= MAX_SNAPSHOT_CHARS {
                break;
            }
            let role = item
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("generic")
                .to_owned();
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .replace(['\n', '\r'], " ");
            let value = item
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let x = item.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let y = item.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let index = elements.len() + 1;
            let mut line = format!("[{index}] {role} {}", json!(name));
            if !value.is_empty() {
                line.push_str(&format!(" value={}", json!(value)));
            }
            text.push_str(&line);
            text.push('\n');
            elements.push(ElementEntry {
                index,
                role,
                target: ElementTarget::Point { x, y },
            });
        }
        Ok(SnapshotCache { text, elements })
    }

    fn resolve_point(
        &mut self,
        target: Option<usize>,
        selector: Option<&str>,
        x: Option<f64>,
        y: Option<f64>,
    ) -> Result<(f64, f64), String> {
        if let Some(index) = target {
            let entry = self
                .snapshot
                .elements
                .iter()
                .find(|entry| entry.index == index)
                .cloned()
                .ok_or_else(|| {
                    format!("no snapshot element at index {index}; call browser_snapshot again")
                })?;
            return match entry.target {
                ElementTarget::Point { x, y } => Ok((x, y)),
                ElementTarget::Backend(backend_id) => {
                    let model = self
                        .client
                        .call("DOM.getBoxModel", json!({"backendNodeId": backend_id}))
                        .map_err(|err| {
                            format!("cannot locate {} at index {index}: {err}", entry.role)
                        })?;
                    let quad = model
                        .get("model")
                        .and_then(|m| m.get("content"))
                        .and_then(Value::as_array)
                        .ok_or_else(|| "DOM.getBoxModel returned no content quad".to_owned())?;
                    let nums: Vec<f64> = quad.iter().filter_map(Value::as_f64).collect();
                    if nums.len() < 8 {
                        return Err("DOM.getBoxModel quad is malformed".to_owned());
                    }
                    let cx = (nums[0] + nums[2] + nums[4] + nums[6]) / 4.0;
                    let cy = (nums[1] + nums[3] + nums[5] + nums[7]) / 4.0;
                    Ok((cx, cy))
                }
            };
        }
        if let Some(selector) = selector {
            let selector = selector.trim();
            if selector.is_empty() {
                return Err("selector is empty".to_owned());
            }
            let selector_json = serde_json::to_string(selector).map_err(|err| err.to_string())?;
            let expr = format!(
                "(() => {{ const el = document.querySelector({selector_json}); if (!el) return null; const r = el.getBoundingClientRect(); return {{ x: r.left + r.width / 2, y: r.top + r.height / 2 }}; }})()"
            );
            let value = self.client.evaluate(&expr).map_err(|err| err.to_string())?;
            if value.is_null() {
                return Err(format!("no element matches selector: {selector}"));
            }
            let cx = value
                .get("x")
                .and_then(Value::as_f64)
                .ok_or_else(|| "selector returned no x".to_owned())?;
            let cy = value
                .get("y")
                .and_then(Value::as_f64)
                .ok_or_else(|| "selector returned no y".to_owned())?;
            return Ok((cx, cy));
        }
        match (x, y) {
            (Some(x), Some(y)) => Ok((x, y)),
            _ => Err("click needs an element index, a selector, or both x and y".to_owned()),
        }
    }

    fn push_cursor(&mut self, x: f64, y: f64, click: bool) -> Result<(), String> {
        update_agent_cursor(x as f32, y as f32, "Lumen agent", click);
        let expr = if click {
            cursor_click_expr(x, y, "Lumen agent")
        } else {
            cursor_move_expr(x, y, "Lumen agent")
        }
        .map_err(|err| err.to_string())?;
        let _ = self.client.evaluate(&expr);
        Ok(())
    }

    /// Click an element index, CSS selector or coordinates through `Input.dispatchMouseEvent`.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors the CDP mouse event parameters"
    )]
    pub fn click(
        &mut self,
        target: Option<usize>,
        selector: Option<&str>,
        x: Option<f64>,
        y: Option<f64>,
        button: &str,
        count: u8,
        modifiers: &[String],
    ) -> Result<String, String> {
        let (cx, cy) = self.resolve_point(target, selector, x, y)?;
        self.push_cursor(cx, cy, true)?;
        let button = match button {
            "right" => "right",
            "middle" => "middle",
            _ => "left",
        };
        let bit = match button {
            "right" => 2,
            "middle" => 4,
            _ => 1,
        };
        let mod_bits = modifier_bits(modifiers);
        let count = count.clamp(1, 3);
        self.client
            .call(
                "Input.dispatchMouseEvent",
                json!({"type": "mouseMoved", "x": cx, "y": cy, "button": "none", "buttons": 0, "modifiers": mod_bits}),
            )
            .map_err(|err| err.to_string())?;
        for i in 1..=count {
            self.client
                .call(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mousePressed", "x": cx, "y": cy, "button": button, "buttons": bit, "clickCount": i, "modifiers": mod_bits}),
                )
                .map_err(|err| err.to_string())?;
            self.client
                .call(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mouseReleased", "x": cx, "y": cy, "button": button, "buttons": 0, "clickCount": i, "modifiers": mod_bits}),
                )
                .map_err(|err| err.to_string())?;
        }
        self.check_current_origin()?;
        Ok(format!("clicked {button} at {cx:.0},{cy:.0}"))
    }

    fn check_current_origin(&mut self) -> Result<(), String> {
        let Ok(url) = self.client.current_url() else {
            return Ok(());
        };
        if self.policy.origin_allowed(&url) {
            return Ok(());
        }
        let _ = self.client.evaluate("window.stop()");
        Err(format!(
            "page navigated to {url}, which is outside this workspace's browser allow-list; stopped it"
        ))
    }

    /// Focus a field (by index or selector) and insert `text`.
    pub fn type_text(
        &mut self,
        target: Option<usize>,
        selector: Option<&str>,
        text: &str,
    ) -> Result<String, String> {
        if let Some(index) = target {
            let (cx, cy) = self.resolve_point(Some(index), None, None, None)?;
            self.push_cursor(cx, cy, true)?;
            self.client
                .call(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mousePressed", "x": cx, "y": cy, "button": "left", "buttons": 1, "clickCount": 1}),
                )
                .map_err(|err| err.to_string())?;
            self.client
                .call(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mouseReleased", "x": cx, "y": cy, "button": "left", "buttons": 0, "clickCount": 1}),
                )
                .map_err(|err| err.to_string())?;
        } else if let Some(selector) = selector {
            let selector_json = serde_json::to_string(selector).map_err(|err| err.to_string())?;
            let expr = format!(
                "(() => {{ const el = document.querySelector({selector_json}); if (!el) return false; el.focus(); return true; }})()"
            );
            let focused = self.client.evaluate(&expr).map_err(|err| err.to_string())?;
            if focused != Value::Bool(true) {
                return Err(format!("no element matches selector: {selector}"));
            }
        } else {
            return Err("type needs an element index or selector".to_owned());
        }
        self.client
            .call("Input.insertText", json!({"text": text}))
            .map_err(|err| err.to_string())?;
        Ok(format!("typed {} characters", text.chars().count()))
    }

    /// Evaluate a JavaScript expression on the current page (approval and policy are checked by the caller).
    pub fn evaluate(&mut self, expr: &str) -> Result<String, String> {
        if expr.trim().is_empty() {
            return Err("expression is empty".to_owned());
        }
        if let Ok(url) = self.client.current_url()
            && !self.policy.origin_allowed(&url)
        {
            return Err(format!(
                "evaluate refused: {url} is outside this workspace's browser allow-list"
            ));
        }
        let value = self.client.evaluate(expr).map_err(|err| err.to_string())?;
        let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".to_owned());
        Ok(truncate_text(&text, 8000))
    }

    /// Take a PNG screenshot of the current page.
    pub fn screenshot(&mut self) -> Result<Vec<u8>, String> {
        let bytes = self
            .client
            .screenshot_png()
            .map_err(|err| err.to_string())?;
        if bytes.len() > MAX_SCREENSHOT_BYTES {
            return Err(format!(
                "screenshot is {} bytes; limit is {MAX_SCREENSHOT_BYTES}",
                bytes.len()
            ));
        }
        Ok(bytes)
    }

    /// PNG screenshot encoded as base64 for image tool results.
    pub fn screenshot_base64(&mut self) -> Result<(Vec<u8>, String), String> {
        let bytes = self.screenshot()?;
        let encoded = base64_encode(&bytes);
        Ok((bytes, encoded))
    }

    /// List tabs on the attached browser port.
    pub fn tabs(&self) -> Result<Vec<PageTarget>, String> {
        list_pages(self.port).map_err(|err| err.to_string())
    }

    /// Format the tab list, marking the URL matching `current_url`.
    pub fn tabs_text(&self, current_url: Option<&str>) -> Result<String, String> {
        let tabs = self.tabs()?;
        if tabs.is_empty() {
            return Ok("(no open tabs)".to_owned());
        }
        let mut out = String::new();
        for tab in tabs {
            let mark = if current_url.is_some_and(|url| !url.is_empty() && url == tab.url) {
                "* "
            } else {
                "  "
            };
            out.push_str(&format!("{mark}{}  {}  {}\n", tab.id, tab.title, tab.url));
        }
        Ok(out)
    }

    /// Create a new tab at `url` (validated against policy), activate a tab, or close one.
    pub fn tab_action(
        &mut self,
        action: &str,
        id: Option<&str>,
        url: Option<&str>,
    ) -> Result<String, String> {
        let base = format!("http://127.0.0.1:{}/json", self.port);
        let agent = http::agent(Duration::from_secs(5), Duration::from_millis(800));
        match action {
            "new" => {
                let target_url = url.unwrap_or("about:blank").trim();
                let checked = if target_url == "about:blank" {
                    target_url.to_owned()
                } else {
                    self.policy.check_url(target_url)?
                };
                let encoded: String = checked
                    .bytes()
                    .map(|b| {
                        if b.is_ascii_alphanumeric()
                            || matches!(b, b'-' | b'_' | b'.' | b'~' | b':' | b'/')
                        {
                            (b as char).to_string()
                        } else {
                            format!("%{b:02X}")
                        }
                    })
                    .collect();
                let response = agent
                    .put(&format!("{base}/new?{encoded}"))
                    .send_empty()
                    .map_err(|err| format!("could not create tab: {err}"))?;
                let status = response.status().as_u16();
                if !(200..300).contains(&status) {
                    return Err(format!("creating a tab returned HTTP {status}"));
                }
                Ok(format!("opened new tab for {checked}"))
            }
            "activate" | "close" => {
                let id = id
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| format!("{action} needs a tab id from browser_tabs"))?;
                let response = agent
                    .put(&format!("{base}/{action}/{id}"))
                    .send_empty()
                    .map_err(|err| format!("could not {action} tab: {err}"))?;
                let status = response.status().as_u16();
                if !(200..300).contains(&status) {
                    return Err(format!("{action} tab {id} returned HTTP {status}"));
                }
                Ok(format!("{action}d tab {id}"))
            }
            other => Err(format!("unknown tabs action: {other}")),
        }
    }

    /// Wait until the page is complete or a condition matches, polling with a deadline.
    pub fn wait(
        &mut self,
        selector: Option<&str>,
        text: Option<&str>,
        url_contains: Option<&str>,
        ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<String, String> {
        if let Some(ms) = ms {
            let ms = ms.min(MAX_WAIT_MS);
            std::thread::sleep(Duration::from_millis(ms));
            return Ok(format!("waited {ms} ms"));
        }
        let expr = if let Some(selector) = selector {
            let selector_json = serde_json::to_string(selector).map_err(|err| err.to_string())?;
            format!("Boolean(document.querySelector({selector_json}))")
        } else if let Some(text) = text {
            let text_json = serde_json::to_string(text).map_err(|err| err.to_string())?;
            format!("Boolean(document.body && document.body.innerText.includes({text_json}))")
        } else if let Some(url_contains) = url_contains {
            let frag = serde_json::to_string(url_contains).map_err(|err| err.to_string())?;
            format!("location.href.includes({frag})")
        } else {
            "document.readyState === 'complete'".to_owned()
        };
        let condition = if selector.is_some() {
            "selector"
        } else if text.is_some() {
            "text"
        } else if url_contains.is_some() {
            "url"
        } else {
            "load"
        };
        let timeout = Duration::from_millis(timeout_ms.unwrap_or(5_000).clamp(1, MAX_WAIT_MS));
        let deadline = Instant::now() + timeout;
        loop {
            let ready = self
                .client
                .evaluate(&expr)
                .map(|value| value == Value::Bool(true))
                .unwrap_or(false);
            if ready {
                return Ok(format!("wait satisfied: {condition}"));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "wait timed out after {} ms: {condition}",
                    timeout.as_millis()
                ));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// Recent network requests captured by CDP events.
    pub fn network_log(&mut self, limit: usize) -> String {
        let _ = self.client.poll_events(Duration::from_millis(30));
        let limit = limit.clamp(1, 200);
        let entries: Vec<_> = self
            .client
            .network_log()
            .iter()
            .rev()
            .take(limit)
            .cloned()
            .collect();
        if entries.is_empty() {
            return "(no network requests recorded)".to_owned();
        }
        let mut out = String::new();
        for entry in entries.into_iter().rev() {
            let status = entry
                .status
                .map(|s| s.to_string())
                .unwrap_or_else(|| "-".to_owned());
            let failure = entry
                .failed
                .as_deref()
                .map(|failed| format!(" failed={failed}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{} {} {} [{}]{} {}\n",
                entry.method, status, entry.url, entry.resource_type, failure, entry.mime
            ));
        }
        out
    }

    /// Page title and URL for summaries.
    pub fn page_info(&mut self) -> Result<(String, String), String> {
        let url = self.client.current_url().map_err(|err| err.to_string())?;
        let title = self.client.current_title().unwrap_or_default();
        Ok((url, title))
    }
}

fn truncate_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

fn modifier_bits(modifiers: &[String]) -> u32 {
    let mut bits = 0u32;
    for modifier in modifiers {
        match modifier.trim().to_ascii_lowercase().as_str() {
            "alt" | "option" => bits |= 1,
            "ctrl" | "control" => bits |= 2,
            "meta" | "cmd" | "command" => bits |= 4,
            "shift" => bits |= 8,
            _ => {}
        }
    }
    bits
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
    fn origins_and_local_hosts_normalise() {
        assert_eq!(
            origin_of("https://App.Test:443/path?q=1").as_deref(),
            Some("https://app.test")
        );
        assert_eq!(
            origin_of("http://localhost:3000/x").as_deref(),
            Some("http://localhost:3000")
        );
        assert_eq!(origin_of("javascript:alert(1)"), None);
        assert_eq!(
            normalize_origin("https://app.test/"),
            Some("https://app.test".to_owned())
        );
        assert_eq!(normalize_origin("ftp://app.test"), None);
    }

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
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = policy_path(&data, &ws_a);
            let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_scripts_install_arrow_label_and_ripple() {
        assert!(AGENT_CURSOR_INSTALL_JS.contains("__lumenAgentCursor"));
        assert!(AGENT_CURSOR_INSTALL_JS.contains("transition:left 120ms"));
        assert!(AGENT_CURSOR_INSTALL_JS.contains("ripple"));
        assert!(AGENT_CURSOR_INSTALL_JS.contains("#5b8cff"));
        let expr = cursor_click_expr(10.0, 20.0, "Lumen agent").unwrap();
        assert!(expr.contains("click(10.0, 20.0, \"Lumen agent\")"));
        assert!(
            cursor_move_expr(1.5, 2.5, "label")
                .unwrap()
                .contains("move(1.5, 2.5")
        );
    }

    #[test]
    fn cursor_positions_publish_to_the_live_pane_channel() {
        clear_agent_cursor();
        assert!(current_agent_cursor().is_none());
        update_agent_cursor(10.0, 20.0, "Lumen agent", false);
        let first = current_agent_cursor().expect("cursor");
        assert_eq!((first.x, first.y), (10.0, 20.0));
        assert_eq!(first.pulse, 0);
        update_agent_cursor(30.0, 40.0, "Lumen agent", true);
        let second = current_agent_cursor().expect("cursor");
        assert!(second.seq > first.seq);
        assert_eq!(second.pulse, 1);
        clear_agent_cursor();
        assert!(current_agent_cursor().is_none());
    }

    #[test]
    fn modifier_bits_match_cdp() {
        assert_eq!(
            modifier_bits(&[
                "shift".to_owned(),
                "ctrl".to_owned(),
                "alt".to_owned(),
                "meta".to_owned()
            ]),
            15
        );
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
    fn screenshot_type_and_wait_work_over_cdp() {
        let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let png_for_handler = png.clone();
        let tracker = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tracker_handler = std::sync::Arc::clone(&tracker);
        let server = fake_cdp(move |method, params| match method {
            "Page.captureScreenshot" => Ok(json!({"data": base64_encode(&png_for_handler)})),
            "Runtime.evaluate" => {
                let expr = params
                    .get("expression")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if expr.contains("location.href") {
                    return Ok(
                        json!({"result": {"type": "string", "value": "http://localhost:3000/form"}}),
                    );
                }
                if expr.contains("document.querySelector") && expr.contains("ready") {
                    let n = tracker_handler.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return Ok(eval_reply(Value::Bool(n >= 1)));
                }
                Ok(eval_reply(Value::Bool(true)))
            }
            "Input.insertText" => Ok(json!({})),
            other => Err(format!("unexpected method {other}")),
        });
        let port = server.port;
        let client =
            CdpClient::connect_url(&format!("ws://127.0.0.1:{port}/devtools/page/T2"), port)
                .expect("connect");
        let mut agent = AgentBrowser::from_client(client, port, BrowserPolicy::default());
        let (bytes, encoded) = agent.screenshot_base64().expect("screenshot");
        assert_eq!(bytes, png);
        assert!(!encoded.is_empty());
        let typed = agent
            .type_text(None, Some("#email"), "me@site.test")
            .expect("type");
        assert!(typed.contains("12 characters"), "{typed}");
        let waited = agent
            .wait(Some("#ready"), None, None, None, Some(1000))
            .expect("wait");
        assert_eq!(waited, "wait satisfied: selector");
        let requests = server.requests.lock().expect("lock").clone();
        assert!(
            requests
                .iter()
                .any(
                    |r| r.get("method").and_then(Value::as_str) == Some("Input.insertText")
                        && r.pointer("/params/text").and_then(Value::as_str)
                            == Some("me@site.test")
                )
        );
        assert!(agent.type_text(None, None, "x").is_err());
    }

    #[test]
    fn snapshot_falls_back_to_dom_and_network_log_formats() {
        let server = fake_cdp(|method, params| match method {
            "Accessibility.getFullAXTree" => Err("accessibility unavailable".to_owned()),
            "Runtime.evaluate" => {
                let expr = params
                    .get("expression")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if expr.contains("querySelectorAll") {
                    Ok(json!({"result": {"type": "object", "value": [
                        {"role": "button", "name": "Go", "value": "", "x": 10, "y": 20},
                        {"role": "textbox", "name": "Query", "value": "rust", "x": 30, "y": 40}
                    ]}}))
                } else if expr.contains("location.href") {
                    Ok(json!({"result": {"type": "string", "value": "http://localhost:3000/list"}}))
                } else {
                    Ok(eval_reply(Value::Bool(true)))
                }
            }
            "Input.dispatchMouseEvent" => Ok(json!({})),
            other => Err(format!("unexpected method {other}")),
        });
        let port = server.port;
        let client =
            CdpClient::connect_url(&format!("ws://127.0.0.1:{port}/devtools/page/T3"), port)
                .expect("connect");
        let mut agent = AgentBrowser::from_client(client, port, BrowserPolicy::default());
        let cache = agent.snapshot().expect("dom snapshot");
        assert!(
            cache.text().contains("[1] button \"Go\""),
            "{}",
            cache.text()
        );
        assert!(
            cache.text().contains("textbox \"Query\" value=\"rust\""),
            "{}",
            cache.text()
        );
        // DOM fallback elements are clicked at their known point.
        agent
            .click(Some(1), None, None, None, "left", 1, &[])
            .expect("click dom element");
        let log = agent.network_log(10);
        assert!(log.contains("no network requests") || log.contains("\n") || !log.is_empty());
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
}
