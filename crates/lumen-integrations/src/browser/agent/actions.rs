//! What an agent does on the page.

use super::*;

impl AgentBrowser {
    /// Accessibility-tree snapshot with DOM fallback; indices are 1-based and cached.
    pub fn snapshot(&mut self) -> Result<SnapshotCache, String> {
        self.require_allowed_page()?;
        let mut cache = self.snapshot_from_ax().unwrap_or_default();
        if cache.elements.is_empty() {
            cache = self.snapshot_from_dom()?;
        }
        self.snapshot = cache.clone();
        Ok(cache)
    }

    pub(super) fn snapshot_from_ax(&mut self) -> Result<SnapshotCache, String> {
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

    pub(super) fn snapshot_from_dom(&mut self) -> Result<SnapshotCache, String> {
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

    pub(super) fn resolve_point(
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

    pub(super) fn push_cursor(&mut self, x: f64, y: f64, click: bool) -> Result<(), String> {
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
        self.require_allowed_page()?;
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

    pub(super) fn check_current_origin(&mut self) -> Result<(), String> {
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
        self.require_allowed_page()?;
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
        self.require_allowed_page()?;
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
                let encoded = lumen_common::percent::encode(&checked, b":/");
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
        // Answering "is this text on the page" reads the page.
        if selector.is_some() || text.is_some() {
            self.require_allowed_page()?;
        }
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

    /// Recent network requests of the current page.
    ///
    /// CDP does not replay requests made before this connection, so past ones come from the
    /// page's own Resource Timing buffer (no method; status `-` when the browser hides it).
    /// Events seen on this connection follow.
    pub fn network_log(&mut self, limit: usize) -> String {
        if let Err(refused) = self.require_allowed_page() {
            return refused;
        }
        let _ = self.client.poll_events(Duration::from_millis(30));
        let limit = limit.clamp(1, 200);
        let past = self
            .client
            .evaluate(RESOURCE_TIMING_JS)
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        let mut lines: Vec<String> = past.iter().map(timing_line).collect();
        for entry in self.client.network_log() {
            let status = entry
                .status
                .map(|s| s.to_string())
                .unwrap_or_else(|| "-".to_owned());
            let failure = entry
                .failed
                .as_deref()
                .map(|failed| format!(" failed={failed}"))
                .unwrap_or_default();
            lines.push(format!(
                "{} {} {} [{}]{} {}",
                entry.method, status, entry.url, entry.resource_type, failure, entry.mime
            ));
        }
        if lines.is_empty() {
            return "(no network requests recorded)".to_owned();
        }
        let skip = lines.len().saturating_sub(limit);
        lines.drain(..skip);
        lines.join("\n") + "\n"
    }

    /// Page title and URL for summaries.
    pub fn page_info(&mut self) -> Result<(String, String), String> {
        let url = self.client.current_url().map_err(|err| err.to_string())?;
        let title = self.client.current_title().unwrap_or_default();
        Ok((url, title))
    }
}

pub(super) fn modifier_bits(modifiers: &[String]) -> u32 {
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
