//! Native agent tools for browser control (CDP) and desktop computer use (helper processes).
//!
//! Browser tools attach to the workspace browser's DevTools port discovered from the
//! per-workspace profile directory; snapshots are cached per workspace between calls.
//! Computer tools call the helper-process controller in `lumen-computer` after policy
//! switches, the kill switch and per-action approval checks.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use lumen_computer::{
    Button, Computer, ComputerAction, KeyChord, Mapping, Modifiers, Region, TargetOs, ToolSettings,
    kill_switch_engaged, kill_switch_path,
};
use lumen_integrations::browser::{
    AgentBrowser, BrowserPolicy, SnapshotCache, discover_port, endpoint_alive, profile_dir_for,
};
use serde_json::{Value, json};

use super::approval::Effect;
use super::defs::arg_str;
use super::fs_tools::ToolOutcome;
use crate::types::{ChatRequest, HarnessMode, Role};

/// Marker appended to a tool result carrying a base64 image for the model.
pub(crate) const IMAGE_MARKER: &str = "\n[LUMEN_IMAGE:";

/// The browser and computer tools handled by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentTool {
    BrowserNavigate,
    BrowserClick,
    BrowserType,
    BrowserScreenshot,
    BrowserSnapshot,
    BrowserEvaluate,
    BrowserTabs,
    BrowserWait,
    BrowserNetwork,
    BrowserAllowOrigin,
    ComputerActivate,
    ComputerScreenshot,
    ComputerMouseMove,
    ComputerClick,
    ComputerDrag,
    ComputerType,
    ComputerKey,
    ComputerScroll,
}

impl AgentTool {
    const ALL: [Self; 18] = [
        Self::BrowserNavigate,
        Self::BrowserClick,
        Self::BrowserType,
        Self::BrowserScreenshot,
        Self::BrowserSnapshot,
        Self::BrowserEvaluate,
        Self::BrowserTabs,
        Self::BrowserWait,
        Self::BrowserNetwork,
        Self::BrowserAllowOrigin,
        Self::ComputerActivate,
        Self::ComputerScreenshot,
        Self::ComputerMouseMove,
        Self::ComputerClick,
        Self::ComputerDrag,
        Self::ComputerType,
        Self::ComputerKey,
        Self::ComputerScroll,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::BrowserNavigate => "browser_navigate",
            Self::BrowserClick => "browser_click",
            Self::BrowserType => "browser_type",
            Self::BrowserScreenshot => "browser_screenshot",
            Self::BrowserSnapshot => "browser_snapshot",
            Self::BrowserEvaluate => "browser_evaluate",
            Self::BrowserTabs => "browser_tabs",
            Self::BrowserWait => "browser_wait",
            Self::BrowserNetwork => "browser_network",
            Self::BrowserAllowOrigin => "browser_allow_origin",
            Self::ComputerActivate => "computer_activate",
            Self::ComputerScreenshot => "computer_screenshot",
            Self::ComputerMouseMove => "computer_mouse_move",
            Self::ComputerClick => "computer_click",
            Self::ComputerDrag => "computer_drag",
            Self::ComputerType => "computer_type",
            Self::ComputerKey => "computer_key",
            Self::ComputerScroll => "computer_scroll",
        }
    }

    pub(super) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// What this call does; `browser_tabs` depends on its `action`.
    pub(super) fn effect(self, args: &Value) -> Effect {
        match self {
            Self::BrowserSnapshot
            | Self::BrowserScreenshot
            | Self::BrowserNetwork
            | Self::ComputerScreenshot => Effect::Reads,
            Self::BrowserTabs => {
                if arg_str(args, "action").unwrap_or("list") == "list" {
                    Effect::Reads
                } else {
                    Effect::Mutates
                }
            }
            Self::BrowserWait => Effect::Observes,
            Self::BrowserNavigate
            | Self::BrowserClick
            | Self::BrowserType
            | Self::BrowserEvaluate
            | Self::BrowserAllowOrigin
            | Self::ComputerActivate
            | Self::ComputerMouseMove
            | Self::ComputerClick
            | Self::ComputerDrag
            | Self::ComputerType
            | Self::ComputerKey
            | Self::ComputerScroll => Effect::Mutates,
        }
    }
}

/// Split a tool result into its text and optional `(mime, base64)` image.
pub(crate) fn split_image_result(result: &str) -> (&str, Option<(&str, &str)>) {
    if let Some(start) = result.rfind(IMAGE_MARKER) {
        let rest = &result[start + IMAGE_MARKER.len()..];
        if let Some((payload, _)) = rest.split_once(']')
            && let Some((mime, data)) = payload.split_once(';')
        {
            return (result[..start].trim_end(), Some((mime, data)));
        }
    }
    (result, None)
}

fn image_result(text: String, mime: &str, encoded: &str) -> ToolOutcome {
    ToolOutcome::Done(format!("{text}{IMAGE_MARKER}{mime};{encoded}]"))
}

/// What computer use remembers between the calls of one workspace.
#[derive(Clone, Default)]
struct DesktopSession {
    /// Application chosen with `computer_activate`.
    target: Option<String>,
    /// Pixels of the latest screenshot to screen coordinates.
    mapping: Mapping,
}

static DESKTOP: Mutex<BTreeMap<String, DesktopSession>> = Mutex::new(BTreeMap::new());

static SNAPSHOTS: Mutex<BTreeMap<String, SnapshotCache>> = Mutex::new(BTreeMap::new());

fn cache_key(root: &Path, port: u16) -> String {
    format!("{}:{port}", root.to_string_lossy().replace('\\', "/"))
}

fn cached_snapshot(key: &str) -> Option<SnapshotCache> {
    SNAPSHOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(key)
        .cloned()
}

fn store_snapshot(key: &str, cache: SnapshotCache) {
    SNAPSHOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key.to_owned(), cache);
}

/// Which tools a turn is offered. Decided once per turn so the request prefix stays stable.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ToolScope {
    pub(crate) plan: bool,
    pub(crate) browser: bool,
    pub(crate) computer: bool,
}

/// Older edit tools: `edit` accepts their input, so only it is offered. Calls still run.
const UNLISTED_TOOLS: [&str; 2] = ["apply_patch", "replace_in_file"];

impl ToolScope {
    /// Browser tools need a running workspace browser or a user who speaks of one; computer
    /// tools need computer use to be on.
    pub(crate) fn detect(root: &Path, request: &ChatRequest) -> Self {
        let data_dir = crate::config::lumen_data_dir();
        let settings = ToolSettings::load(&data_dir);
        let asked = request.messages.iter().any(|message| {
            message.role == Role::User
                && (message.content.to_ascii_lowercase().contains("browser")
                    || message.content.contains("브라우저"))
        });
        let running = || discover_port(&profile_dir_for(root, &data_dir)).is_ok_and(endpoint_alive);
        Self {
            plan: request.mode == HarnessMode::Plan,
            browser: settings.browser_use && (asked || running()),
            computer: settings.computer_use,
        }
    }

    pub(super) fn allows(self, name: &str) -> bool {
        !UNLISTED_TOOLS.contains(&name)
            && (self.browser || !name.starts_with("browser_"))
            && (self.computer || !name.starts_with("computer_"))
            && !(self.plan && super::approval::plan_denied(HarnessMode::Plan, name, &Value::Null))
    }
}

/// Tool definitions appended to the native tool list.
pub(super) fn definitions() -> Vec<Value> {
    let function = |name: &str, description: &str, parameters: Value| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": description,
                "parameters": parameters
            }
        })
    };
    vec![
        function(
            "browser_navigate",
            "Open a URL in the workspace browser pane (same browser and cookies as the user). Localhost is allowed by default; other origins need this workspace's browser allow-list.",
            json!({
                "type": "object",
                "properties": {"url": {"type": "string", "description": "http or https URL to open."}},
                "required": ["url"]
            }),
        ),
        function(
            "browser_snapshot",
            "Return a compact accessibility-tree text snapshot of the current page with 1-based element indices, e.g. `[3] button \"Sign in\"`. Password field values are masked. Use the indices with browser_click and browser_type.",
            json!({"type": "object", "properties": {}}),
        ),
        function(
            "browser_click",
            "Click an element from the last snapshot by index, a CSS selector, or page coordinates. Shows the agent cursor and click ripple in the pane.",
            json!({
                "type": "object",
                "properties": {
                    "index": {"type": "integer", "description": "1-based element index from browser_snapshot."},
                    "selector": {"type": "string", "description": "CSS selector alternative to index."},
                    "x": {"type": "number"},
                    "y": {"type": "number"},
                    "button": {"type": "string", "enum": ["left", "right", "middle"], "description": "Defaults to left."},
                    "count": {"type": "integer", "description": "Click count 1-3. Defaults to 1."},
                    "modifiers": {"type": "array", "items": {"type": "string"}, "description": "alt, ctrl, meta, shift."}
                }
            }),
        ),
        function(
            "browser_type",
            "Focus a field (snapshot index or CSS selector) and insert text into it.",
            json!({
                "type": "object",
                "properties": {
                    "index": {"type": "integer", "description": "1-based element index from browser_snapshot."},
                    "selector": {"type": "string", "description": "CSS selector alternative to index."},
                    "text": {"type": "string", "description": "Text to insert."}
                },
                "required": ["text"]
            }),
        ),
        function(
            "browser_screenshot",
            "Capture the current page viewport as PNG and return the image to you.",
            json!({"type": "object", "properties": {}}),
        ),
        function(
            "browser_evaluate",
            "Run a JavaScript expression in the page and return its JSON value (gated: needs approval and an allowed origin). Use for debugging and reading state a snapshot cannot show.",
            json!({
                "type": "object",
                "properties": {"expression": {"type": "string", "description": "JavaScript expression evaluated in the page."}},
                "required": ["expression"]
            }),
        ),
        function(
            "browser_tabs",
            "List the browser tabs, open a new tab, activate a tab, or close a tab.",
            json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "new", "activate", "close"], "description": "Defaults to list."},
                    "id": {"type": "string", "description": "Tab id for activate or close."},
                    "url": {"type": "string", "description": "URL for a new tab. Defaults to about:blank."}
                }
            }),
        ),
        function(
            "browser_wait",
            "Wait until a CSS selector exists, page text appears, the URL contains a fragment, the document finishes loading, or a fixed number of milliseconds passes.",
            json!({
                "type": "object",
                "properties": {
                    "selector": {"type": "string"},
                    "text": {"type": "string"},
                    "url_contains": {"type": "string"},
                    "ms": {"type": "integer", "description": "Fixed wait in milliseconds (max 30000)."},
                    "timeout_ms": {"type": "integer", "description": "Condition timeout (default 5000, max 30000)."}
                }
            }),
        ),
        function(
            "browser_network",
            "Show the recent network requests recorded by the workspace browser page (method, status, URL, resource type, MIME, failure).",
            json!({
                "type": "object",
                "properties": {"limit": {"type": "integer", "description": "Most recent entries to show (1-200, default 50)."}}
            }),
        ),
        function(
            "browser_allow_origin",
            "Allow an http(s) origin for agent browser use in this workspace (stored in the workspace browser policy).",
            json!({
                "type": "object",
                "properties": {"origin": {"type": "string", "description": "Origin such as https://app.test."}},
                "required": ["origin"]
            }),
        ),
        function(
            "computer_activate",
            "Bring a macOS application to the front and make it the target of mouse and keyboard input. Required before any computer input; call it again to switch apps.",
            json!({"type": "object", "properties": {"app": {"type": "string", "description": "Application name or bundle id."}}, "required": ["app"]}),
        ),
        function(
            "computer_screenshot",
            "Take a desktop screenshot with the platform helper and return the PNG to you. Coordinates for the other computer tools are pixels of the latest screenshot. Screenshots can contain secrets; review before sharing.",
            json!({
                "type": "object",
                "properties": {
                    "region": {
                        "type": "object",
                        "description": "Optional region to zoom into, in pixels of the latest screenshot.",
                        "properties": {
                            "x": {"type": "number"},
                            "y": {"type": "number"},
                            "width": {"type": "number"},
                            "height": {"type": "number"}
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "display": {"type": "integer", "description": "1-based display number; 1 is the main display. Ignored with region."}
                }
            }),
        ),
        function(
            "computer_mouse_move",
            "Move the desktop pointer to a pixel of the latest screenshot.",
            json!({
                "type": "object",
                "properties": {"x": {"type": "number"}, "y": {"type": "number"}},
                "required": ["x", "y"]
            }),
        ),
        function(
            "computer_click",
            "Click the desktop pointer at a pixel of the latest screenshot.",
            json!({
                "type": "object",
                "properties": {
                    "x": {"type": "number"},
                    "y": {"type": "number"},
                    "button": {"type": "string", "enum": ["left", "right", "middle"], "description": "Defaults to left."},
                    "count": {"type": "integer", "description": "1-3, defaults to 1."},
                    "modifiers": {"type": "array", "items": {"type": "string"}}
                },
                "required": ["x", "y"]
            }),
        ),
        function(
            "computer_drag",
            "Drag from one screenshot pixel to another with the mouse button held.",
            json!({
                "type": "object",
                "properties": {
                    "from_x": {"type": "number"},
                    "from_y": {"type": "number"},
                    "to_x": {"type": "number"},
                    "to_y": {"type": "number"},
                    "button": {"type": "string", "enum": ["left", "right", "middle"]},
                    "modifiers": {"type": "array", "items": {"type": "string"}}
                },
                "required": ["from_x", "from_y", "to_x", "to_y"]
            }),
        ),
        function(
            "computer_type",
            "Type text into the application chosen with computer_activate.",
            json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }),
        ),
        function(
            "computer_key",
            "Press a key or chord such as `cmd+c`, `ctrl+shift+t` or `enter`. Dangerous OS shortcuts (lock, logout, force quit) are refused.",
            json!({
                "type": "object",
                "properties": {"chord": {"type": "string", "description": "Key chord like cmd+c or enter."}},
                "required": ["chord"]
            }),
        ),
        function(
            "computer_scroll",
            "Scroll at a pixel of the latest screenshot. Positive delta_y scrolls down; positive delta_x scrolls right.",
            json!({
                "type": "object",
                "properties": {
                    "x": {"type": "number"},
                    "y": {"type": "number"},
                    "delta_x": {"type": "integer"},
                    "delta_y": {"type": "integer"}
                },
                "required": ["x", "y"]
            }),
        ),
    ]
}

/// Execute a browser or computer tool using the runtime data directory.
pub(crate) fn execute(root: &Path, name: &str, args: &Value) -> ToolOutcome {
    execute_at(root, &crate::config::lumen_data_dir(), name, args)
}

/// Execute with an explicit data directory (tests and hosts with custom folders).
pub(crate) fn execute_at(root: &Path, data_dir: &Path, name: &str, args: &Value) -> ToolOutcome {
    if let Err(reason) = lumen_common::admin_policy::current().check_tool(name, None) {
        return ToolOutcome::Denied(reason);
    }
    let settings = ToolSettings::load(data_dir);
    if name.starts_with("browser_") {
        if !settings.browser_use {
            return ToolOutcome::Denied(
                "Agent browser use is off. Turn it on in Settings > Browser & computer use."
                    .to_owned(),
            );
        }
        browser_tool(root, data_dir, name, args)
    } else if name.starts_with("computer_") {
        if !settings.computer_use {
            return ToolOutcome::Denied(
                "Computer use is off. Turn it on in Settings > Browser & computer use.".to_owned(),
            );
        }
        if kill_switch_engaged(data_dir) {
            return ToolOutcome::Denied(
                "Computer use is stopped by the kill switch. Release it in Settings > Browser & computer use."
                    .to_owned(),
            );
        }
        computer_tool(root, data_dir, &settings, name, args)
    } else {
        ToolOutcome::Error(format!("unknown agent tool: {name}"))
    }
}

fn open_browser(root: &Path, data_dir: &Path) -> Result<AgentBrowser, String> {
    let profile_dir = profile_dir_for(root, data_dir);
    let port = discover_port(&profile_dir).map_err(|err| {
        format!("no browser is open for this workspace ({err}); open the Browser panel first")
    })?;
    if !endpoint_alive(port) {
        return Err(
            "the workspace browser is not running; open the Browser panel first".to_owned(),
        );
    }
    let policy = BrowserPolicy::load(data_dir, root);
    AgentBrowser::connect(port, None, policy)
        .map_err(|err| format!("browser connection failed: {err}"))
}

fn number(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}

fn integer(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

fn modifiers_from(args: &Value) -> Result<Modifiers, String> {
    match args.get("modifiers") {
        None | Some(Value::Null) => Ok(Modifiers::NONE),
        Some(Value::String(raw)) => Modifiers::parse(raw),
        Some(Value::Array(items)) => {
            let joined: Vec<String> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Modifiers::parse(&joined.join(","))
        }
        Some(_) => Err("modifiers must be a string or an array of strings".to_owned()),
    }
}

fn button_from(args: &Value) -> Result<Button, String> {
    match arg_str(args, "button")
        .unwrap_or("left")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "left" | "" => Ok(Button::Left),
        "right" => Ok(Button::Right),
        "middle" => Ok(Button::Middle),
        other => Err(format!("unknown mouse button: {other}")),
    }
}

fn browser_tool(root: &Path, data_dir: &Path, name: &str, args: &Value) -> ToolOutcome {
    if name == "browser_allow_origin" {
        let Some(origin) = arg_str(args, "origin") else {
            return ToolOutcome::Error("browser_allow_origin requires origin".to_owned());
        };
        let mut policy = BrowserPolicy::load(data_dir, root);
        return match policy.allow_origin(origin).and_then(|added| {
            policy.save(data_dir, root)?;
            Ok(added)
        }) {
            Ok(true) => ToolOutcome::Done(format!("allowed origin in this workspace: {origin}")),
            Ok(false) => ToolOutcome::Done(format!("origin already allowed: {origin}")),
            Err(err) => ToolOutcome::Error(err),
        };
    }
    let mut browser = match open_browser(root, data_dir) {
        Ok(browser) => browser,
        Err(err) => return ToolOutcome::Error(err),
    };
    let port = match discover_port(&profile_dir_for(root, data_dir)) {
        Ok(port) => port,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let key = cache_key(root, port);
    if let Some(cache) = cached_snapshot(&key) {
        browser.set_snapshot_cache(cache);
    }
    match name {
        "browser_navigate" => {
            let Some(url) = arg_str(args, "url") else {
                return ToolOutcome::Error("browser_navigate requires url".to_owned());
            };
            match browser.navigate(url) {
                Ok(text) => ToolOutcome::Done(text),
                Err(err) => ToolOutcome::Error(err),
            }
        }
        "browser_snapshot" => match browser.snapshot() {
            Ok(cache) => {
                let text = if cache.text().trim().is_empty() {
                    "(no interactive elements found)".to_owned()
                } else {
                    cache.text().to_owned()
                };
                store_snapshot(&key, cache);
                ToolOutcome::Done(text)
            }
            Err(err) => ToolOutcome::Error(err),
        },
        "browser_click" => {
            let target = integer(args, "index").and_then(|value| usize::try_from(value).ok());
            let selector = arg_str(args, "selector");
            let (x, y) = (number(args, "x"), number(args, "y"));
            let button = match arg_str(args, "button") {
                Some(button) => button.to_owned(),
                None => "left".to_owned(),
            };
            let count = integer(args, "count")
                .and_then(|value| u8::try_from(value).ok())
                .unwrap_or(1);
            let modifiers = match modifiers_from(args) {
                Ok(modifiers) => modifiers,
                Err(err) => return ToolOutcome::Error(err),
            };
            let mut names: Vec<String> = Vec::new();
            if modifiers.alt {
                names.push("alt".to_owned());
            }
            if modifiers.control {
                names.push("ctrl".to_owned());
            }
            if modifiers.meta {
                names.push("meta".to_owned());
            }
            if modifiers.shift {
                names.push("shift".to_owned());
            }
            if target.is_none() && selector.is_none() && (x.is_none() || y.is_none()) {
                return ToolOutcome::Error(
                    "browser_click needs index, selector, or x and y".to_owned(),
                );
            }
            match browser.click(target, selector, x, y, &button, count, &names) {
                Ok(text) => ToolOutcome::Done(text),
                Err(err) => ToolOutcome::Error(err),
            }
        }
        "browser_type" => {
            let Some(text) = arg_str(args, "text") else {
                return ToolOutcome::Error("browser_type requires text".to_owned());
            };
            let target = integer(args, "index").and_then(|value| usize::try_from(value).ok());
            let selector = arg_str(args, "selector");
            if target.is_none() && selector.is_none() {
                return ToolOutcome::Error("browser_type needs index or selector".to_owned());
            }
            match browser.type_text(target, selector, text) {
                Ok(text) => ToolOutcome::Done(text),
                Err(err) => ToolOutcome::Error(err),
            }
        }
        "browser_screenshot" => match browser.screenshot_base64() {
            Ok((bytes, encoded)) => image_result(
                format!("browser screenshot: PNG {} bytes", bytes.len()),
                "image/png",
                &encoded,
            ),
            Err(err) => ToolOutcome::Error(err),
        },
        "browser_evaluate" => {
            let Some(expr) = arg_str(args, "expression") else {
                return ToolOutcome::Error("browser_evaluate requires expression".to_owned());
            };
            match browser.evaluate(expr) {
                Ok(text) => ToolOutcome::Done(text),
                Err(err) => ToolOutcome::Error(err),
            }
        }
        "browser_tabs" => {
            let action = arg_str(args, "action").unwrap_or("list");
            if action == "list" {
                let current = browser.page_info().ok().map(|(url, _)| url);
                match browser.tabs_text(current.as_deref()) {
                    Ok(text) => ToolOutcome::Done(text),
                    Err(err) => ToolOutcome::Error(err),
                }
            } else {
                match browser.tab_action(action, arg_str(args, "id"), arg_str(args, "url")) {
                    Ok(text) => ToolOutcome::Done(text),
                    Err(err) => ToolOutcome::Error(err),
                }
            }
        }
        "browser_wait" => {
            let selector = arg_str(args, "selector");
            let text = arg_str(args, "text");
            let url_contains = arg_str(args, "url_contains");
            let ms = integer(args, "ms");
            let timeout_ms = integer(args, "timeout_ms");
            match browser.wait(selector, text, url_contains, ms, timeout_ms) {
                Ok(text) => ToolOutcome::Done(text),
                Err(err) => ToolOutcome::Error(err),
            }
        }
        "browser_network" => {
            let limit = integer(args, "limit")
                .and_then(|value| usize::try_from(value).ok())
                .unwrap_or(50);
            ToolOutcome::Done(browser.network_log(limit))
        }
        other => ToolOutcome::Error(format!("unknown browser tool: {other}")),
    }
}

fn computer_tool(
    root: &Path,
    data_dir: &Path,
    settings: &ToolSettings,
    name: &str,
    args: &Value,
) -> ToolOutcome {
    let action = match computer_action(name, args) {
        Ok(action) => action,
        Err(err) => return ToolOutcome::Error(err),
    };
    let key = root.to_string_lossy().into_owned();
    let session = DESKTOP
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let kill_file = kill_switch_path(data_dir);
    // The stop chord must work while another application has the keyboard.
    let hotkey = lumen_computer::watch_kill_chord(&settings.computer_kill_chord, &kill_file);
    let mut computer = Computer::new(TargetOs::current())
        .with_kill_file(kill_file)
        .with_target(session.target.clone());
    if let Some(cancel) = super::cancel::current() {
        computer = computer.with_cancel(cancel);
    }
    let action = action.mapped(&session.mapping);
    let output = match computer.execute(&action) {
        Ok(output) => output,
        Err(err) => return ToolOutcome::Error(err),
    };
    {
        let mut sessions = DESKTOP.lock().unwrap_or_else(PoisonError::into_inner);
        let session = sessions.entry(key).or_default();
        match &action {
            ComputerAction::Activate { app } => session.target = Some(app.clone()),
            ComputerAction::Screenshot { .. } => session.mapping = output.mapping,
            _ => {}
        }
    }
    let Some(image) = output.image else {
        return ToolOutcome::Done(output.text);
    };
    let encoded = lumen_integrations::browser::base64_png(&image);
    let warning = lumen_computer::SCREENSHOT_SECRET_WARNING;
    let stop = hotkey.map_or_else(
        |err| format!(" (global stop hotkey unavailable: {err})"),
        |()| String::new(),
    );
    image_result(
        format!("{}{stop} — {warning}", output.text),
        output.mime,
        &encoded,
    )
}

fn computer_action(name: &str, args: &Value) -> Result<ComputerAction, String> {
    let x = || number(args, "x").ok_or_else(|| format!("{name} requires numeric x"));
    let y = || number(args, "y").ok_or_else(|| format!("{name} requires numeric y"));
    match name {
        "computer_screenshot" => {
            let region = match args.get("region").filter(|value| !value.is_null()) {
                None => None,
                Some(region) => Some(Region {
                    x: number(region, "x").ok_or("region requires x")?,
                    y: number(region, "y").ok_or("region requires y")?,
                    width: number(region, "width").ok_or("region requires width")?,
                    height: number(region, "height").ok_or("region requires height")?,
                }),
            };
            Ok(ComputerAction::Screenshot {
                region,
                display: integer(args, "display").and_then(|value| u32::try_from(value).ok()),
            })
        }
        "computer_activate" => Ok(ComputerAction::Activate {
            app: arg_str(args, "app")
                .ok_or("computer_activate requires app")?
                .to_owned(),
        }),
        "computer_mouse_move" => Ok(ComputerAction::MouseMove { x: x()?, y: y()? }),
        "computer_click" => Ok(ComputerAction::Click {
            x: x()?,
            y: y()?,
            button: button_from(args)?,
            count: integer(args, "count")
                .and_then(|value| u8::try_from(value).ok())
                .unwrap_or(1),
            modifiers: modifiers_from(args)?,
        }),
        "computer_drag" => Ok(ComputerAction::Drag {
            from_x: number(args, "from_x").ok_or("computer_drag requires from_x")?,
            from_y: number(args, "from_y").ok_or("computer_drag requires from_y")?,
            to_x: number(args, "to_x").ok_or("computer_drag requires to_x")?,
            to_y: number(args, "to_y").ok_or("computer_drag requires to_y")?,
            button: button_from(args)?,
            modifiers: modifiers_from(args)?,
        }),
        "computer_type" => {
            let text = arg_str(args, "text").ok_or("computer_type requires text")?;
            Ok(ComputerAction::Type {
                text: text.to_owned(),
            })
        }
        "computer_key" => {
            let chord = arg_str(args, "chord")
                .or_else(|| arg_str(args, "key"))
                .ok_or("computer_key requires chord")?;
            Ok(ComputerAction::Key {
                chord: KeyChord::parse(chord)?,
            })
        }
        "computer_scroll" => {
            let delta_y = args.get("delta_y").and_then(Value::as_i64).unwrap_or(0);
            let delta_x = args.get("delta_x").and_then(Value::as_i64).unwrap_or(0);
            Ok(ComputerAction::Scroll {
                x: x()?,
                y: y()?,
                delta_x: i32::try_from(delta_x).unwrap_or(i32::MAX),
                delta_y: i32::try_from(delta_y).unwrap_or(i32::MAX),
            })
        }
        other => Err(format!("unknown computer tool: {other}")),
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
    use std::fs;

    fn temp(label: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-agent-tools", label)
    }

    #[test]
    fn definitions_cover_the_required_tools() {
        let names: Vec<String> = definitions()
            .iter()
            .filter_map(|def| def.pointer("/function/name").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        for required in [
            "browser_navigate",
            "browser_click",
            "browser_type",
            "browser_screenshot",
            "browser_snapshot",
            "browser_evaluate",
            "browser_tabs",
            "browser_wait",
            "browser_network",
            "computer_screenshot",
            "computer_mouse_move",
            "computer_click",
            "computer_drag",
            "computer_type",
            "computer_key",
            "computer_scroll",
        ] {
            assert!(
                names.iter().any(|name| name == required),
                "missing {required}"
            );
            assert!(
                AgentTool::parse(required).is_some(),
                "{required} not a tool"
            );
        }
        let effect =
            |name: &str, args: Value| AgentTool::parse(name).map(|tool| tool.effect(&args));
        assert_eq!(effect("browser_evaluate", json!({})), Some(Effect::Mutates));
        assert_eq!(effect("computer_click", json!({})), Some(Effect::Mutates));
        assert_eq!(effect("browser_snapshot", json!({})), Some(Effect::Reads));
        assert_eq!(
            effect("computer_screenshot", json!({})),
            Some(Effect::Reads)
        );
        assert_eq!(effect("browser_tabs", json!({})), Some(Effect::Reads));
        for action in ["new", "close", "switch"] {
            let args = json!({"action": action});
            assert_eq!(
                effect("browser_tabs", args),
                Some(Effect::Mutates),
                "{action}"
            );
        }
    }

    #[test]
    fn image_marker_round_trips() {
        let outcome = image_result("shot ok".to_owned(), "image/jpeg", "AAAA");
        let ToolOutcome::Done(result) = outcome else {
            panic!("expected done");
        };
        let (text, image) = split_image_result(&result);
        assert_eq!(text, "shot ok");
        assert_eq!(image, Some(("image/jpeg", "AAAA")));
        let (plain, none) = split_image_result("just text");
        assert_eq!(plain, "just text");
        assert_eq!(none, None);
    }

    #[test]
    fn switches_gate_browser_and_computer_tools() {
        let dir = temp("gates");
        let root = dir.join("ws");
        fs::create_dir_all(&root).unwrap();
        let data = dir.join("data");
        fs::create_dir_all(&data).unwrap();
        // Defaults: browser on (but no browser running), computer off.
        let ToolOutcome::Error(browser_err) =
            execute_at(&root, &data, "browser_snapshot", &json!({}))
        else {
            panic!("expected browser error");
        };
        assert!(browser_err.contains("no browser is open"), "{browser_err}");
        let ToolOutcome::Denied(computer_denied) =
            execute_at(&root, &data, "computer_screenshot", &json!({}))
        else {
            panic!("expected computer denial");
        };
        assert!(
            computer_denied.contains("Computer use is off"),
            "{computer_denied}"
        );
        ToolSettings {
            browser_use: false,
            computer_use: true,
            computer_ask_each_action: true,
            computer_kill_chord: "esc".to_owned(),
        }
        .save(&data)
        .unwrap();
        let ToolOutcome::Denied(browser_off) =
            execute_at(&root, &data, "browser_snapshot", &json!({}))
        else {
            panic!("expected browser disabled");
        };
        assert!(
            browser_off.contains("Agent browser use is off"),
            "{browser_off}"
        );
        // The kill switch refuses before anything touches the desktop.
        lumen_computer::engage_kill_switch(&data).unwrap();
        let ToolOutcome::Denied(stopped) = execute_at(
            &root,
            &data,
            "computer_mouse_move",
            &json!({"x": 1, "y": 2}),
        ) else {
            panic!("expected kill switch denial");
        };
        assert!(stopped.contains("kill switch"), "{stopped}");
        // Unknown tool error path.
        assert!(matches!(
            execute_at(&root, &data, "other_tool", &json!({})),
            ToolOutcome::Error(_)
        ));
    }

    #[test]
    fn computer_action_parses_arguments() {
        let action = computer_action("computer_click", &json!({"x": 10, "y": 20, "button": "right", "count": 2, "modifiers": ["shift", "ctrl"]})).unwrap();
        match action {
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => {
                assert_eq!((x, y), (10.0, 20.0));
                assert_eq!(button, Button::Right);
                assert_eq!(count, 2);
                assert!(modifiers.shift && modifiers.control && !modifiers.meta);
            }
            _ => panic!("expected click"),
        }
        let drag = computer_action(
            "computer_drag",
            &json!({"from_x": 1, "from_y": 2, "to_x": 3, "to_y": 4}),
        )
        .unwrap();
        assert!(matches!(drag, ComputerAction::Drag { .. }));
        let key = computer_action("computer_key", &json!({"chord": "ctrl+c"})).unwrap();
        assert!(matches!(key, ComputerAction::Key { .. }));
        assert!(computer_action("computer_click", &json!({"x": 1})).is_err());
        assert!(computer_action("computer_key", &json!({"chord": "nope+nope"})).is_err());
        assert!(
            computer_action("computer_click", &json!({"x": 1, "y": 2, "button": "side"})).is_err()
        );
    }

    #[test]
    fn origin_allow_list_tool_saves_policy() {
        let dir = temp("origin");
        let root = dir.join("ws");
        fs::create_dir_all(&root).unwrap();
        let data = dir.join("data");
        fs::create_dir_all(&data).unwrap();
        let ToolOutcome::Done(text) = execute_at(
            &root,
            &data,
            "browser_allow_origin",
            &json!({"origin": "https://app.test"}),
        ) else {
            panic!("expected done");
        };
        assert!(text.contains("https://app.test"), "{text}");
        let policy = BrowserPolicy::load(&data, &root);
        assert!(policy.origin_allowed("https://app.test/page"));
        let ToolOutcome::Done(again) = execute_at(
            &root,
            &data,
            "browser_allow_origin",
            &json!({"origin": "https://app.test/"}),
        ) else {
            panic!("expected already allowed");
        };
        assert!(again.contains("already allowed"), "{again}");
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    fn offered(plan: bool, browser: bool, computer: bool) -> Vec<String> {
        let scope = ToolScope {
            plan,
            browser,
            computer,
        };
        let defs = super::super::defs::tool_definitions_for(&[], true, scope);
        defs.as_array()
            .into_iter()
            .flatten()
            .filter_map(|def| def["function"]["name"].as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn a_turn_is_offered_only_the_tools_it_can_use() {
        let bare = offered(false, false, false);
        assert!(bare.iter().all(|name| !name.starts_with("browser_")));
        assert!(bare.iter().all(|name| !name.starts_with("computer_")));
        assert!(bare.iter().any(|name| name == "edit"));
        assert!(
            !bare
                .iter()
                .any(|name| UNLISTED_TOOLS.contains(&name.as_str()))
        );
        let plan = offered(true, true, true);
        for name in ["write_file", "edit", "run_command", "browser_click"] {
            assert!(!plan.iter().any(|offered| offered == name), "{name}");
        }
        assert!(plan.iter().any(|name| name == "browser_snapshot"));
    }
}
