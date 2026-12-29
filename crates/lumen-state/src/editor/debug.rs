//! Debugging the open file: breakpoints in the gutter, a debug-adapter session, the stopped
//! position, stack frames and a lazy variables tree, and an evaluate console.
//! Adapter I/O is [`lumen_editor::debug::Client`]; this module owns what the UI shows.

mod config;
pub(crate) use config::strip_jsonc;
mod reverse;
mod shell_line;
mod store;

pub(crate) use shell_line::Dialect;

use crate::os::find_program;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use lumen_editor::debug::{
    ADAPTERS, AdapterSpec, Client, Message, adapter_for_extension, adapter_for_type,
    attach_arguments, launch_arguments,
};
use lumen_input::KeyInput;
use serde_json::{Value, json};

use crate::status::StatusMessage;
use crate::{PickerKind, State};

const CONSOLE_LINES: usize = 500;
const HISTORY_LINES: usize = 50;

/// Why a request was sent: what its answer is for.
#[derive(Clone, Debug)]
enum Purpose {
    Initialize,
    Launch,
    /// The answer to `setBreakpoints` for this file.
    Breakpoints(PathBuf),
    FunctionBreakpoints,
    ExceptionBreakpoints,
    ConfigurationDone,
    Threads,
    Stack,
    Scopes,
    Variables(u64),
    Evaluate,
    /// A watch expression (by watch id).
    Watch(u64),
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    Stopped,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub line: usize,
}

/// One row of the variables tree (scopes are depth 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarRow {
    pub id: u64,
    pub depth: usize,
    pub name: String,
    pub value: String,
    pub kind: String,
    pub reference: i64,
    pub expanded: bool,
}

/// What makes a breakpoint more than a stop: a condition, a hit count, a message to log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BpSpec {
    pub condition: Option<String>,
    /// DAP `hitCondition`, such as `3` or `>= 3`.
    pub hit_count: Option<String>,
    /// A log point prints this instead of stopping.
    pub log_message: Option<String>,
}

impl BpSpec {
    fn mark(&self) -> BpMark {
        if self.log_message.is_some() {
            BpMark::Log
        } else if self.condition.is_some() || self.hit_count.is_some() {
            BpMark::Conditional
        } else {
            BpMark::Plain
        }
    }

    fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(c) = &self.condition {
            parts.push(format!("if {c}"));
        }
        if let Some(h) = &self.hit_count {
            parts.push(format!("hit {h}"));
        }
        if let Some(l) = &self.log_message {
            parts.push(format!("log {l}"));
        }
        parts.join(" · ")
    }

    fn request_item(&self, line: usize) -> Value {
        let mut item = json!({"line": line + 1});
        if let Some(c) = &self.condition {
            item["condition"] = json!(c);
        }
        if let Some(h) = &self.hit_count {
            item["hitCondition"] = json!(h);
        }
        if let Some(l) = &self.log_message {
            item["logMessage"] = json!(l);
        }
        item
    }
}

/// A breakpoint on a function name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionBp {
    pub name: String,
    pub condition: Option<String>,
}

/// How the gutter draws a breakpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BpMark {
    Plain,
    Conditional,
    Log,
    /// The adapter could not place it (yet).
    Unverified,
}

/// Where a console line came from; the panel colours by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// The debugger's own notes.
    Console,
    Stdout,
    Stderr,
    /// Adapter output that deserves attention.
    Important,
    /// An expression the user entered.
    Input,
    /// The value of an evaluated expression.
    Result,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub category: Category,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchRow {
    pub id: u64,
    pub expr: String,
    pub value: String,
    pub error: bool,
}

/// The list the Debug panel shows under the controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Variables,
    Watch,
    Stack,
    Threads,
    Breakpoints,
}

impl Section {
    /// Every section, in tab order.
    pub const ALL: [Self; 5] = [
        Self::Variables,
        Self::Watch,
        Self::Stack,
        Self::Threads,
        Self::Breakpoints,
    ];

    /// The tab label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Variables => "Variables",
            Self::Watch => "Watch",
            Self::Stack => "Call stack",
            Self::Threads => "Threads",
            Self::Breakpoints => "Breakpoints",
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Variables => "variables",
            Self::Watch => "watch",
            Self::Stack => "stack",
            Self::Threads => "threads",
            Self::Breakpoints => "breakpoints",
        }
    }
}

/// One row of the Breakpoints list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BpRow {
    pub label: String,
    pub detail: String,
    pub mark: BpMark,
    /// Exception filters toggle; the others open or are removed.
    pub exception: Option<bool>,
}

/// What a debug session was asked to do; kept for `restart`.
#[derive(Clone, Debug)]
struct Session {
    /// An [`ADAPTERS`] name (or `stub` for the test hook).
    adapter: String,
    /// `launch` or `attach`.
    request: String,
    arguments: Value,
    label: String,
    /// Connect this session to a running DAP server instead of spawning an adapter.
    connect: Option<(String, u16)>,
}

/// A session that is not the active one: its adapter, phase and panel state, swapped in when
/// the user picks it in the session switcher.
#[derive(Default)]
struct Parked {
    client: Option<Client>,
    session: Option<Session>,
    /// TCP endpoint of the adapter (a child session connects to the same server).
    tcp_port: Option<u16>,
    adapter: String,
    program: String,
    phase: Option<Phase>,
    requests: HashMap<u64, Purpose>,
    next_token: u64,
    thread: i64,
    threads: Vec<ThreadRow>,
    frames: Vec<Frame>,
    frame: usize,
    vars: Vec<VarRow>,
    next_var: u64,
    console: Vec<ConsoleLine>,
    inline_values: Vec<(usize, String)>,
}

impl Parked {
    fn send(&mut self, command: &str, arguments: Value, purpose: Purpose) {
        self.next_token += 1;
        let token = self.next_token;
        let sent = self
            .client
            .as_mut()
            .and_then(|c| c.request(command, arguments, token));
        if sent.is_some() {
            self.requests.insert(token, purpose);
        }
    }
}

/// Why a session could not start: an unknown adapter name (information) or a failed start.
enum StartError {
    UnknownAdapter(String),
    Failed(String),
}

/// A `preLaunchTask` running in the terminal; its sessions start when the marker line appears.
struct Prelaunch {
    name: String,
    marker: String,
    sessions: Vec<Session>,
}

impl Session {
    fn detaches(&self) -> bool {
        self.request == "attach"
    }
}

/// Where `line` of `before` sits in `after`: unchanged lines around the edit keep their place
/// relative to it; a line inside it follows its own text, else stays where the edit is.
fn follow_line(before: &[&str], after: &[&str], line: usize) -> usize {
    let shared = before.len().min(after.len());
    let head = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let tail = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(shared - head)
        .take_while(|(a, b)| a == b)
        .count();
    if line < head {
        return line;
    }
    if line + tail >= before.len() {
        return (line + after.len()).saturating_sub(before.len());
    }
    let end = after.len() - tail;
    let text = before.get(line);
    (head..end)
        .filter(|at| after.get(*at) == text)
        .min_by_key(|at| at.abs_diff(line))
        .unwrap_or_else(|| line.min(end.saturating_sub(1).max(head)))
        .min(after.len().saturating_sub(1))
}

#[cfg(test)]
mod follow_line_tests {
    use super::follow_line;

    #[test]
    fn lines_follow_the_edits_around_them() {
        let before = ["a = 1", "b = 2", "charge(card)", "done()"];
        let pushed = ["", "a = 1", "b = 2", "charge(card)", "done()"];
        assert_eq!(follow_line(&before, &pushed, 2), 3);
        assert_eq!(follow_line(&before, &before[1..], 2), 1);
        let typed = ["a = 1", "b = 2", "charge(card, 1)", "done()"];
        assert_eq!(follow_line(&before, &typed, 2), 2);
        // Two separate edits at once, as multi-cursor typing makes them.
        let both = ["", "a = 1", "b = 2", "charge(card)", "", "done()"];
        assert_eq!(follow_line(&before, &both, 2), 3);
    }
}

#[derive(Default)]
pub(crate) struct DebugState {
    /// Absolute file path → zero-based line → what the breakpoint does.
    pub(crate) breakpoints: BTreeMap<PathBuf, BTreeMap<usize, BpSpec>>,
    pub(crate) function_bps: Vec<FunctionBp>,
    /// Exception filter ids (from the adapter's capabilities) that stop the program.
    pub(crate) exception_filters: BTreeSet<String>,
    exception_options: Vec<(String, String)>,
    pub(crate) watches: Vec<WatchRow>,
    next_watch: u64,
    /// Breakpoints the adapter could not verify: file and zero-based line.
    unverified: BTreeSet<(PathBuf, usize)>,
    bp_ids: HashMap<i64, (PathBuf, usize)>,
    /// Buffer text the breakpoint lines of each file were last placed against.
    placed_in: BTreeMap<PathBuf, String>,
    /// The workspace whose breakpoints are loaded (they are saved per workspace).
    loaded_for: Option<PathBuf>,
    client: Option<Client>,
    pub(crate) open: bool,
    adapter: String,
    program: String,
    phase: Option<Phase>,
    requests: HashMap<u64, Purpose>,
    next_token: u64,
    thread: i64,
    pub(crate) threads: Vec<ThreadRow>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) frame: usize,
    pub(crate) vars: Vec<VarRow>,
    next_var: u64,
    pub(crate) console: Vec<ConsoleLine>,
    pub(crate) console_input: String,
    pub(crate) console_focus: bool,
    history: Vec<String>,
    history_at: Option<usize>,
    pub(crate) section: Section,
    pub(crate) scroll: usize,
    session: Option<Session>,
    /// TCP port of the active adapter, when it was started in TCP mode.
    tcp_port: Option<u16>,
    /// Other sessions of a multi-session run, by slot; `parked[active]` is `None`.
    parked: Vec<Option<Parked>>,
    /// Slot index whose state the active fields above hold.
    active: usize,
    /// Child sessions requested by `startDebugging`, started after the current poll ends.
    pending_children: Vec<Session>,
    /// A pre-launch task running in the terminal before its sessions start.
    prelaunch: Option<Prelaunch>,
    next_task: u64,
    /// Locals of the stopped frame placed at their assignment lines in the open file.
    pub(crate) inline_values: Vec<(usize, String)>,
    /// True while polling sessions, so ending a session does not switch the active slot.
    polling: bool,
    /// Test hook: the adapter command line to use instead of a PATH lookup.
    pub(crate) adapter_override: Option<(PathBuf, Vec<String>)>,
}

impl DebugState {
    pub(crate) fn live(&self) -> bool {
        self.client.is_some()
    }

    pub(crate) fn phase(&self) -> Option<Phase> {
        self.phase
    }

    fn send(&mut self, command: &str, arguments: Value, purpose: Purpose) {
        self.next_token += 1;
        let token = self.next_token;
        let sent = self
            .client
            .as_mut()
            .and_then(|c| c.request(command, arguments, token));
        if sent.is_some() {
            self.requests.insert(token, purpose);
        }
    }

    fn log(&mut self, line: impl Into<String>) {
        self.log_as(Category::Console, line);
    }

    fn log_as(&mut self, category: Category, text: impl Into<String>) {
        self.console.push(ConsoleLine {
            category,
            text: text.into(),
        });
        if self.console.len() > CONSOLE_LINES {
            self.console.remove(0);
        }
    }

    /// The row index of the variable `id`.
    fn row_of(&self, id: u64) -> Option<usize> {
        self.vars.iter().position(|row| row.id == id)
    }

    fn make_row(&mut self, depth: usize, v: &Value, expanded: bool) -> VarRow {
        self.next_var += 1;
        let text = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        VarRow {
            id: self.next_var,
            depth,
            name: text("name"),
            value: text("value"),
            kind: text("type"),
            reference: v
                .get("variablesReference")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            expanded,
        }
    }

    fn saved(&self) -> store::Saved {
        store::Saved {
            breakpoints: self.breakpoints.clone(),
            functions: self.function_bps.clone(),
            exceptions: self.exception_filters.clone(),
            watches: self.watches.iter().map(|w| w.expr.clone()).collect(),
        }
    }

    fn add_watch(&mut self, expr: &str) -> u64 {
        self.next_watch += 1;
        self.watches.push(WatchRow {
            id: self.next_watch,
            expr: expr.to_owned(),
            value: String::new(),
            error: false,
        });
        self.next_watch
    }

    /// Note which breakpoints of `path` the adapter could not place, and their ids. A
    /// breakpoint the adapter reports on another line moves to that line. Returns whether a
    /// line moved.
    fn record_breakpoints(&mut self, path: &Path, body: &Value) -> bool {
        let lines: Vec<usize> = self
            .breakpoints
            .get(path)
            .map(|set| set.keys().copied().collect())
            .unwrap_or_default();
        self.unverified.retain(|(p, _)| p != path);
        let mut moved: Vec<(usize, usize)> = Vec::new();
        for (line, reported) in lines
            .iter()
            .zip(body["breakpoints"].as_array().into_iter().flatten())
        {
            let actual = reported["line"]
                .as_u64()
                .map_or(*line, |l| (l.saturating_sub(1)) as usize);
            if reported["verified"].as_bool() == Some(false) {
                self.unverified.insert((path.to_path_buf(), actual));
            }
            if let Some(id) = reported["id"].as_i64() {
                self.bp_ids.insert(id, (path.to_path_buf(), actual));
            }
            if actual != *line {
                moved.push((*line, actual));
            }
        }
        if moved.is_empty() {
            return false;
        }
        if let Some(old) = self.breakpoints.remove(path) {
            let mut rebuilt = BTreeMap::new();
            for (line, spec) in old {
                let target = moved
                    .iter()
                    .rev()
                    .find(|(from, _)| *from == line)
                    .map_or(line, |(_, to)| *to);
                rebuilt.entry(target).or_insert(spec);
            }
            self.breakpoints.insert(path.to_path_buf(), rebuilt);
        }
        true
    }

    /// Move the breakpoint the adapter reports at a new line (a `breakpoint` event).
    fn adjust_breakpoint(&mut self, path: &Path, from: usize, to: usize) {
        if from == to {
            return;
        }
        let was_unverified = self.unverified.remove(&(path.to_path_buf(), from));
        if let Some(lines) = self.breakpoints.get_mut(path)
            && let Some(spec) = lines.remove(&from)
        {
            lines.entry(to).or_insert(spec);
        }
        if was_unverified {
            self.unverified.insert((path.to_path_buf(), to));
        }
    }

    /// The breakpoints, function breakpoints and exception filters as one list.
    fn flat_breakpoints(&self) -> Vec<BpEntry> {
        let mut out = Vec::new();
        for (path, lines) in &self.breakpoints {
            for (line, spec) in lines {
                out.push(BpEntry::Source(path.clone(), *line, spec.clone()));
            }
        }
        for (index, _) in self.function_bps.iter().enumerate() {
            out.push(BpEntry::Function(index));
        }
        for (id, _) in &self.exception_options {
            out.push(BpEntry::Exception(id.clone()));
        }
        out
    }

    fn park_active(&mut self) -> Parked {
        Parked {
            client: self.client.take(),
            session: self.session.take(),
            tcp_port: self.tcp_port.take(),
            adapter: std::mem::take(&mut self.adapter),
            program: std::mem::take(&mut self.program),
            phase: self.phase.take(),
            requests: std::mem::take(&mut self.requests),
            next_token: std::mem::take(&mut self.next_token),
            thread: std::mem::take(&mut self.thread),
            threads: std::mem::take(&mut self.threads),
            frames: std::mem::take(&mut self.frames),
            frame: std::mem::take(&mut self.frame),
            vars: std::mem::take(&mut self.vars),
            next_var: std::mem::take(&mut self.next_var),
            console: std::mem::take(&mut self.console),
            inline_values: std::mem::take(&mut self.inline_values),
        }
    }

    fn restore_active(&mut self, parked: Parked) {
        self.client = parked.client;
        self.session = parked.session;
        self.tcp_port = parked.tcp_port;
        self.adapter = parked.adapter;
        self.program = parked.program;
        self.phase = parked.phase;
        self.requests = parked.requests;
        self.next_token = parked.next_token;
        self.thread = parked.thread;
        self.threads = parked.threads;
        self.frames = parked.frames;
        self.frame = parked.frame;
        self.vars = parked.vars;
        self.next_var = parked.next_var;
        self.console = parked.console;
        self.inline_values = parked.inline_values;
    }

    /// Make slot `index` the active session, parking the current one in its slot.
    fn switch_to(&mut self, index: usize) {
        if index >= self.parked.len() || index == self.active {
            return;
        }
        let old = self.active;
        let current = self.park_active();
        let next = self.parked[index].take().unwrap_or_default();
        self.restore_active(next);
        self.parked[old] = Some(current);
        self.active = index;
    }

    /// The sessions in switcher order: label, phase, live flag.
    fn session_rows(&self) -> Vec<(String, Option<Phase>, bool)> {
        let mut out = Vec::with_capacity(self.parked.len());
        for index in 0..self.parked.len() {
            if index == self.active {
                out.push((self.program.clone(), self.phase, self.client.is_some()));
            } else if let Some(slot) = &self.parked[index] {
                out.push((slot.program.clone(), slot.phase, slot.client.is_some()));
            }
        }
        out
    }

    /// Ask the adapter for the value of watch `id` (or of every watch).
    fn refresh_watches(&mut self) {
        let frame = self.frames.get(self.frame).map(|f| f.id);
        let items: Vec<(u64, String)> = self
            .watches
            .iter()
            .map(|w| (w.id, w.expr.clone()))
            .collect();
        for (id, expr) in items {
            self.send(
                "evaluate",
                json!({"expression": expr, "frameId": frame, "context": "watch"}),
                Purpose::Watch(id),
            );
        }
    }
}

#[derive(Clone, Debug)]
enum BpEntry {
    Source(PathBuf, usize, BpSpec),
    Function(usize),
    Exception(String),
}

/// What the Debug panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugView {
    pub phase: Option<Phase>,
    pub adapter: String,
    pub frames: Vec<Frame>,
    pub frame: usize,
    pub vars: Vec<VarRow>,
    pub console: Vec<ConsoleLine>,
    pub breakpoints: usize,
    pub threads: Vec<ThreadRow>,
    /// The thread the stack belongs to.
    pub thread: i64,
    pub watches: Vec<WatchRow>,
    pub breakpoint_rows: Vec<BpRow>,
    pub section: Section,
    /// Rows of the active list scrolled off the top.
    pub scroll: usize,
    pub console_input: String,
    pub console_focus: bool,
    /// Whether a session is running (controls are live).
    pub live: bool,
    /// All sessions of the run (label, phase, live), in switcher order.
    pub sessions: Vec<(String, Option<Phase>, bool)>,
    /// Index of the active session in `sessions`.
    pub active_session: usize,
}

/// The exception filters (id, label) an adapter offers.
fn parse_exception_filters(body: &Value) -> Vec<(String, String)> {
    body["exceptionBreakpointFilters"]
        .as_array()
        .map(|filters| {
            filters
                .iter()
                .filter_map(|f| {
                    let id = f["filter"].as_str()?.to_owned();
                    let label = f["label"].as_str().unwrap_or(&id).to_owned();
                    Some((id, label))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_threads(body: &Value) -> Vec<ThreadRow> {
    body["threads"]
        .as_array()
        .map(|threads| {
            threads
                .iter()
                .map(|t| ThreadRow {
                    id: t["id"].as_i64().unwrap_or(0),
                    name: t["name"].as_str().unwrap_or_default().to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_frames(body: &Value) -> Vec<Frame> {
    body["stackFrames"]
        .as_array()
        .map(|frames| {
            frames
                .iter()
                .map(|f| Frame {
                    id: f["id"].as_i64().unwrap_or(0),
                    name: f["name"].as_str().unwrap_or_default().to_owned(),
                    path: f["source"]["path"].as_str().unwrap_or_default().to_owned(),
                    line: f["line"].as_u64().unwrap_or(1) as usize,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What `/debug break` arguments mean.
fn parse_bp_tail(tail: &str) -> (Option<usize>, BpSpec) {
    let mut spec = BpSpec::default();
    let mut line = None;
    let words: Vec<&str> = tail.split_whitespace().collect();
    let mut i = 0;
    if let Some(n) = words.first().and_then(|w| w.parse::<usize>().ok()) {
        line = Some(n.saturating_sub(1));
        i = 1;
    }
    // `if`, `hit` and `log` each take the words up to the next keyword.
    let keyword = |w: &str| matches!(w, "if" | "hit" | "log");
    while i < words.len() {
        let key = words[i];
        let mut j = i + 1;
        while j < words.len() && !keyword(words[j]) {
            j += 1;
        }
        let value = words[i + 1..j].join(" ");
        if !value.is_empty() {
            match key {
                "if" => spec.condition = Some(value),
                "hit" => spec.hit_count = Some(value),
                "log" => spec.log_message = Some(value),
                _ => {}
            }
        }
        i = j.max(i + 1);
    }
    (line, spec)
}

/// A DAP variable name usable as a plain identifier in source.
fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether `line` assigns to `name` (`name = …`, `name: Type = …`), not comparing or reading it.
fn assigned_on(line: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = line[from..].find(name) {
        let start = from + pos;
        let end = start + name.len();
        let before_ok = start == 0
            || line[..start]
                .chars()
                .next_back()
                .is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_' || ch == '.'));
        let after = line[end..].trim_start();
        let assign =
            (after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>"))
                || ["+=", "-=", "*=", "/=", "%=", "&=", "|=", "^="]
                    .iter()
                    .any(|op| after.starts_with(op));
        let annotated = after.starts_with(':')
            && !after.starts_with("::")
            && after
                .split(';')
                .next()
                .is_some_and(|rest| rest.contains('='));
        if before_ok && (assign || annotated) {
            return true;
        }
        from = end;
        if from >= line.len() {
            break;
        }
    }
    false
}

impl State {
    fn absolute_of(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.ws.cwd.join(p)
        }
    }

    /// Load the saved breakpoints of the workspace once (and again when the workspace changes).
    fn ensure_debug_loaded(&mut self) {
        if self.code.tools.debug.loaded_for.as_deref() == Some(self.ws.cwd.as_path()) {
            return;
        }
        let saved = store::load(&self.host.data_dir, &self.ws.cwd);
        let dbg = &mut self.code.tools.debug;
        dbg.loaded_for = Some(self.ws.cwd.clone());
        dbg.breakpoints = saved.breakpoints;
        dbg.function_bps = saved.functions;
        dbg.exception_filters = saved.exceptions;
        dbg.watches.clear();
        dbg.placed_in.clear();
        for expr in saved.watches {
            dbg.add_watch(&expr);
        }
    }

    fn save_debug_state(&mut self) {
        let saved = self.code.tools.debug.saved();
        if let Err(err) = store::save(&self.host.data_dir, &self.ws.cwd, &saved) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.breakpoints_were_not_saved_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
        }
    }

    /// Move the open file's breakpoints with the lines edits pushed up or down.
    fn follow_breakpoint_edits(&mut self) -> bool {
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let path = self.absolute_of(&editor.path);
        let debug = &mut self.code.tools.debug;
        if !debug.breakpoints.contains_key(&path) {
            debug.placed_in.remove(&path);
            return false;
        }
        let Some(old) = debug.placed_in.get(&path) else {
            debug.placed_in.insert(path, editor.text.clone());
            return false;
        };
        if old == &editor.text {
            return false;
        }
        let before: Vec<&str> = old.split('\n').collect();
        let after: Vec<&str> = editor.text.split('\n').collect();
        let Some(lines) = debug.breakpoints.get_mut(&path) else {
            return false;
        };
        let mut moved = false;
        let mut placed = BTreeMap::new();
        for (line, spec) in std::mem::take(lines) {
            let to = follow_line(&before, &after, line);
            moved |= to != line;
            if to != line && debug.unverified.remove(&(path.clone(), line)) {
                debug.unverified.insert((path.clone(), to));
            }
            for (at, placed_at) in debug.bp_ids.values_mut() {
                if *at == path && *placed_at == line {
                    *placed_at = to;
                }
            }
            placed.entry(to).or_insert(spec);
        }
        *lines = placed;
        debug.placed_in.insert(path, editor.text.clone());
        if moved {
            self.save_debug_state();
        }
        moved
    }

    /// Zero-based breakpoint lines of the open file.
    pub fn editor_breakpoints(&self) -> Vec<usize> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let path = self.absolute_of(&editor.path);
        self.code
            .tools
            .debug
            .breakpoints
            .get(&path)
            .map(|lines| lines.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Breakpoints of the open file with the mark the gutter draws for each.
    pub fn editor_breakpoint_marks(&self) -> Vec<(usize, BpMark)> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let path = self.absolute_of(&editor.path);
        let dbg = &self.code.tools.debug;
        dbg.breakpoints
            .get(&path)
            .map(|lines| {
                lines
                    .iter()
                    .map(|(line, spec)| {
                        let mark = if dbg.unverified.contains(&(path.clone(), *line)) {
                            BpMark::Unverified
                        } else {
                            spec.mark()
                        };
                        (*line, mark)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The zero-based line the debuggee is stopped at, when it is in the open file.
    pub fn editor_debug_line(&self) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        let dbg = &self.code.tools.debug;
        if dbg.phase != Some(Phase::Stopped) {
            return None;
        }
        let frame = dbg.frames.get(dbg.frame)?;
        let (open, stopped) = (
            self.absolute_of(&editor.path),
            self.absolute_of(&frame.path),
        );
        // Adapters report real paths (debugpy: `/private/var/...`), the editor may hold a link.
        let same = open == stopped
            || lumen_common::paths::canonicalize(&open).is_ok_and(|open| {
                lumen_common::paths::canonicalize(&stopped).is_ok_and(|s| s == open)
            });
        same.then_some(frame.line.saturating_sub(1))
    }

    pub fn debug_view(&self) -> Option<DebugView> {
        let dbg = &self.code.tools.debug;
        dbg.open.then(|| DebugView {
            phase: dbg.phase(),
            adapter: dbg.adapter.clone(),
            frames: dbg.frames.clone(),
            frame: dbg.frame,
            vars: dbg.vars.clone(),
            console: dbg.console.clone(),
            breakpoints: dbg.breakpoints.values().map(BTreeMap::len).sum::<usize>()
                + dbg.function_bps.len(),
            threads: dbg.threads.clone(),
            thread: dbg.thread,
            watches: dbg.watches.clone(),
            breakpoint_rows: self.breakpoint_rows(),
            section: dbg.section,
            scroll: dbg.scroll,
            console_input: dbg.console_input.clone(),
            console_focus: dbg.console_focus,
            live: dbg.live(),
            sessions: dbg.session_rows(),
            active_session: dbg.active,
        })
    }

    fn breakpoint_rows(&self) -> Vec<BpRow> {
        let dbg = &self.code.tools.debug;
        dbg.flat_breakpoints()
            .into_iter()
            .map(|entry| match entry {
                BpEntry::Source(path, line, spec) => {
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let mark = if dbg.unverified.contains(&(path, line)) {
                        BpMark::Unverified
                    } else {
                        spec.mark()
                    };
                    BpRow {
                        label: format!("{name}:{}", line + 1),
                        detail: spec.describe(),
                        mark,
                        exception: None,
                    }
                }
                BpEntry::Function(index) => {
                    let f = &dbg.function_bps[index];
                    BpRow {
                        label: format!("{}()", f.name),
                        detail: f
                            .condition
                            .as_ref()
                            .map_or_else(String::new, |c| format!("if {c}")),
                        mark: if f.condition.is_some() {
                            BpMark::Conditional
                        } else {
                            BpMark::Plain
                        },
                        exception: None,
                    }
                }
                BpEntry::Exception(id) => {
                    let label = dbg
                        .exception_options
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map_or(id.clone(), |(_, l)| l.clone());
                    BpRow {
                        label,
                        detail: "exception".into(),
                        mark: BpMark::Plain,
                        exception: Some(dbg.exception_filters.contains(&id)),
                    }
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn set_debug_adapter_for_test(&mut self, command: PathBuf, args: Vec<String>) {
        self.code.tools.debug.adapter_override = Some((command, args));
    }

    pub fn debug_panel_open(&self) -> bool {
        self.code.tools.debug.open
    }

    /// Breakpoint lines of `path` (the gutter and the debug panel both draw these).
    pub fn breakpoints_in(&self, path: &Path) -> Vec<usize> {
        self.code
            .tools
            .debug
            .breakpoints
            .get(path)
            .map(|lines| lines.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Toggle the breakpoint on a zero-based line of the open file (gutter click, Cmd+Opt+B).
    pub fn toggle_breakpoint(&mut self, line: usize) {
        self.ensure_debug_loaded();
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let path = self.absolute_of(&editor.path);
        // Lines shift under edits made since the last tick.
        self.follow_breakpoint_edits();
        let lines = self
            .code
            .tools
            .debug
            .breakpoints
            .entry(path.clone())
            .or_default();
        let added = lines.remove(&line).is_none();
        if added {
            lines.insert(line, BpSpec::default());
        }
        if lines.is_empty() {
            self.code.tools.debug.breakpoints.remove(&path);
        }
        // Remember the text the line number refers to.
        self.follow_breakpoint_edits();
        self.status = if added {
            StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.breakpoint_set_on_line_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                )],
            ))
        } else {
            StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.breakpoint_removed_from_line_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                )],
            ))
        };
        self.breakpoints_changed(&path);
    }

    /// Set (or replace) the breakpoint on a line with its condition, hit count and log message.
    fn set_breakpoint_with(&mut self, line: usize, spec: BpSpec) {
        self.ensure_debug_loaded();
        let Some(editor) = self.code.editor.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
            ));
            return;
        };
        let path = self.absolute_of(&editor.path);
        let kind = match spec.mark() {
            BpMark::Log => "Log point",
            BpMark::Conditional => "Conditional breakpoint",
            _ => "Breakpoint",
        };
        self.follow_breakpoint_edits();
        self.code
            .tools
            .debug
            .breakpoints
            .entry(path.clone())
            .or_default()
            .insert(line, spec);
        self.follow_breakpoint_edits();
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.kind_set_on_line_arg0",
            &[
                (
                    "kind",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&kind)),
                ),
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                ),
            ],
        ));
        self.breakpoints_changed(&path);
    }

    /// Persist and, with a live session, send the breakpoints of `path`.
    fn breakpoints_changed(&mut self, path: &Path) {
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_breakpoints(path);
        }
    }

    pub(crate) fn toggle_breakpoint_at_caret(&mut self) {
        let Some(line) = self.caret_line() else {
            return;
        };
        self.toggle_breakpoint(line);
    }

    fn caret_line(&self) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        Some(
            editor.text[..editor.cursor.min(editor.text.len())]
                .matches('\n')
                .count(),
        )
    }

    fn send_breakpoints(&mut self, path: &Path) {
        let items: Vec<Value> = self
            .code
            .tools
            .debug
            .breakpoints
            .get(path)
            .map(|set| set.iter().map(|(l, spec)| spec.request_item(*l)).collect())
            .unwrap_or_default();
        let arguments = json!({"source": {"path": path.to_string_lossy()}, "breakpoints": items});
        self.code.tools.debug.send(
            "setBreakpoints",
            arguments,
            Purpose::Breakpoints(path.to_path_buf()),
        );
    }

    fn send_function_breakpoints(&mut self) {
        let items: Vec<Value> = self
            .code
            .tools
            .debug
            .function_bps
            .iter()
            .map(|f| {
                let mut item = json!({"name": f.name});
                if let Some(c) = &f.condition {
                    item["condition"] = json!(c);
                }
                item
            })
            .collect();
        self.code.tools.debug.send(
            "setFunctionBreakpoints",
            json!({"breakpoints": items}),
            Purpose::FunctionBreakpoints,
        );
    }

    fn send_exception_breakpoints(&mut self) {
        let filters: Vec<&String> = self.code.tools.debug.exception_filters.iter().collect();
        let arguments = json!({"filters": filters});
        self.code.tools.debug.send(
            "setExceptionBreakpoints",
            arguments,
            Purpose::ExceptionBreakpoints,
        );
    }

    /// `/debug break [line] [if <expr>] [hit <n>] [log <message>]`
    fn debug_break_command(&mut self, tail: &str) {
        let (line, spec) = parse_bp_tail(tail);
        let Some(line) = line.or_else(|| self.caret_line()) else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
            ));
            return;
        };
        if spec == BpSpec::default() {
            self.toggle_breakpoint(line);
        } else {
            self.set_breakpoint_with(line, spec);
        }
    }

    /// `/debug fbreak <function> [if <expr>]`: toggles a breakpoint on a function name.
    fn debug_function_break(&mut self, tail: &str) {
        self.ensure_debug_loaded();
        let (name, condition) = match tail.split_once(" if ") {
            Some((n, c)) => (n.trim(), Some(c.trim().to_owned())),
            None => (tail.trim(), None),
        };
        if name.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.debug_fbreak_function_if_expression",
            ));
            return;
        }
        let dbg = &mut self.code.tools.debug;
        if let Some(at) = dbg.function_bps.iter().position(|f| f.name == name) {
            dbg.function_bps.remove(at);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.function_breakpoint_name_removed",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
        } else {
            dbg.function_bps.push(FunctionBp {
                name: name.to_owned(),
                condition,
            });
            self.status = StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.function_breakpoint_on_name",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
        }
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_function_breakpoints();
        }
    }

    /// `/debug exception [<filter>… | off]`: stop on exceptions. Without arguments, the
    /// adapter's filters are listed.
    fn debug_exception_command(&mut self, tail: &str) {
        self.ensure_debug_loaded();
        let dbg = &mut self.code.tools.debug;
        let words: Vec<&str> = tail.split_whitespace().collect();
        if words.is_empty() {
            let listed: Vec<String> = if dbg.exception_options.is_empty() {
                dbg.exception_filters.iter().cloned().collect()
            } else {
                dbg.exception_options
                    .iter()
                    .map(|(id, label)| {
                        let on = if dbg.exception_filters.contains(id) {
                            "on"
                        } else {
                            "off"
                        };
                        format!("{id} ({label}, {on})")
                    })
                    .collect()
            };
            self.status = StatusMessage::info(if listed.is_empty() {
                lumen_i18n::tr(
                    "state.msg.no_exception_filters_yet_start_a_session_then_debug_exce_b6c0b29",
                )
            } else {
                lumen_i18n::tr_args(
                    "state.msg.exception_filters_filters_debug_exception_filter_off",
                    &[(
                        "filters",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(listed.join(", ")))),
                    )],
                )
            });
            return;
        }
        if words == ["off"] {
            dbg.exception_filters.clear();
        } else {
            for word in words {
                if !dbg.exception_filters.remove(word) {
                    dbg.exception_filters.insert(word.to_owned());
                }
            }
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.stopping_on_exceptions_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                    &(if self.code.tools.debug.exception_filters.is_empty() {
                        "none".to_owned()
                    } else {
                        self.code
                            .tools
                            .debug
                            .exception_filters
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    }),
                )),
            )],
        ));
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_exception_breakpoints();
        }
    }

    /// `/debug watch <expression>` adds one; `/debug unwatch <n|expression>` removes one.
    fn debug_watch_command(&mut self, tail: &str, remove: bool) {
        self.ensure_debug_loaded();
        let dbg = &mut self.code.tools.debug;
        if tail.is_empty() {
            self.status = StatusMessage::info(if remove {
                lumen_i18n::tr("state.msg.debug_unwatch_number_or_expression")
            } else {
                lumen_i18n::tr("state.msg.debug_watch_expression")
            });
            return;
        }
        if remove {
            let at = tail
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .filter(|n| *n < dbg.watches.len())
                .or_else(|| dbg.watches.iter().position(|w| w.expr == tail));
            match at {
                Some(at) => {
                    let gone = dbg.watches.remove(at);
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.stopped_watching_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(gone.expr))),
                        )],
                    ));
                }
                None => {
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.nothing_is_watched_as_tail",
                        &[(
                            "tail",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tail)),
                        )],
                    ));
                    return;
                }
            }
        } else {
            dbg.add_watch(tail);
            dbg.section = Section::Watch;
            dbg.open = true;
            self.status = StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.watching_tail",
                &[(
                    "tail",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tail)),
                )],
            ));
        }
        self.save_debug_state();
        if self.code.tools.debug.phase() == Some(Phase::Stopped) {
            self.code.tools.debug.refresh_watches();
        }
    }

    /// `/debug [adapter program args…|run [name]|attach <adapter> <target>|continue|next|in|out|
    /// pause|stop|restart|disconnect|eval <expr>|break|fbreak|exception|watch|unwatch|thread|
    /// frame|configs|panel]`.
    pub fn handle_debug_command(&mut self, rest: &str) {
        self.ensure_debug_loaded();
        let rest = rest.trim();
        let (word, tail) = rest
            .split_once(char::is_whitespace)
            .map_or((rest, ""), |(w, t)| (w, t.trim()));
        match word {
            "" | "panel" => {
                let dbg = &mut self.code.tools.debug;
                dbg.open = if word.is_empty() {
                    !dbg.live() || !dbg.open
                } else {
                    !dbg.open
                };
                if self.code.tools.debug.open {
                    self.status = StatusMessage::info(self.debug_usage());
                }
            }
            "break" | "b" => self.debug_break_command(tail),
            "fbreak" | "function" => self.debug_function_break(tail),
            "exception" | "exceptions" => self.debug_exception_command(tail),
            "watch" => self.debug_watch_command(tail, false),
            "unwatch" => self.debug_watch_command(tail, true),
            "clear" => {
                let dbg = &mut self.code.tools.debug;
                let paths: Vec<PathBuf> = dbg.breakpoints.keys().cloned().collect();
                dbg.breakpoints.clear();
                dbg.function_bps.clear();
                self.save_debug_state();
                if self.code.tools.debug.live() {
                    for path in &paths {
                        self.send_breakpoints(path);
                    }
                    self.send_function_breakpoints();
                }
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.all_breakpoints_removed"));
            }
            "continue" | "c" => self.debug_control("continue"),
            "next" | "over" | "n" => self.debug_control("next"),
            "in" | "stepin" | "step" => self.debug_control("stepIn"),
            "out" | "stepout" => self.debug_control("stepOut"),
            "pause" => self.debug_control("pause"),
            "stop" | "quit" => self.debug_stop(&lumen_i18n::tr("state.msg.debug_session_stopped")),
            "disconnect" | "detach" => {
                self.debug_end_active(&lumen_i18n::tr("state.msg.debugger_disconnected"), false)
            }
            "restart" => self.debug_restart(),
            "eval" => self.debug_evaluate(tail),
            "thread" => match tail.parse::<i64>() {
                Ok(id) => self.debug_select_thread(id),
                Err(_) => {
                    self.status = StatusMessage::info(lumen_i18n::tr("state.msg.debug_thread_id"))
                }
            },
            "frame" => match tail.parse::<usize>() {
                Ok(n) => self.debug_select_frame(n.saturating_sub(1)),
                Err(_) => {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.debug_frame_number"))
                }
            },
            "configs" | "configurations" => self.debug_list_configs(),
            "run" | "launch" => self.debug_run(tail),
            "attach" => {
                let (adapter, target) = tail
                    .split_once(char::is_whitespace)
                    .map_or((tail, ""), |(a, t)| (a, t.trim()));
                self.debug_attach(adapter, target);
            }
            adapter => {
                let mut parts = tail.split_whitespace();
                let program = parts.next().map(str::to_owned);
                let args: Vec<String> = parts.map(str::to_owned).collect();
                match program {
                    Some(program) => self.debug_start(adapter, &program, &args),
                    None => self.status = StatusMessage::info(self.debug_usage()),
                }
            }
        }
    }

    /// DAP function keys: F5 continue, Shift+F5 stop, F9 toggle breakpoint, F10 step over,
    /// F11 step in, Shift+F11 step out. Only while an editor is open or a debug session is live
    /// or its panel is shown, and never over a picker or the terminal.
    pub(crate) fn debug_function_chord(&mut self, chord: lumen_input::Chord) -> bool {
        let lumen_input::ChordKey::F(n) = chord.key else {
            return false;
        };
        let mods = chord.mods;
        if mods.cmd || mods.alt || !matches!(n, 5 | 9..=11) {
            return false;
        }
        let editor = self.code.edit_mode && self.code.editor.is_some();
        let debugging = self.code.tools.debug.live() || self.code.tools.debug.open;
        let blocked = self.palette.picker != PickerKind::None || self.frame.context_menu.is_some();
        if blocked || !(editor || (debugging && !self.terminal_input_active())) {
            return false;
        }
        match (n, mods.shift) {
            (5, false) => self.handle_debug_command("continue"),
            (5, true) => self.handle_debug_command("stop"),
            (9, false) if editor => self.toggle_breakpoint_at_caret(),
            (10, false) => self.handle_debug_command("next"),
            (11, false) => self.handle_debug_command("in"),
            (11, true) => self.handle_debug_command("out"),
            _ => return false,
        }
        true
    }

    fn debug_usage(&self) -> String {
        let found: Vec<&str> = ADAPTERS
            .iter()
            .filter(|a| find_program(a.command).is_some())
            .map(|a| a.name)
            .collect();
        let installed = if found.is_empty() {
            lumen_i18n::tr("state.msg.none_found_on_path")
        } else {
            found.join(", ")
        };
        lumen_i18n::tr_args(
            "state.msg.debug_adapters_adapters_debug_run_configuration_debug_ad_0f4b683",
            &[(
                "adapters",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&installed)),
            )],
        )
    }

    fn launch_variables(&self) -> config::Variables {
        config::Variables {
            workspace: self.ws.cwd.clone(),
            file: self.code.editor.as_ref().map(|e| self.absolute_of(&e.path)),
        }
    }

    fn debug_list_configs(&mut self) {
        self.code.tools.debug.open = true;
        match config::load_launch(&self.launch_variables()) {
            Ok(launch) if launch.configs.is_empty() && launch.compounds.is_empty() => {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.no_launch_configurations_add_lumen_launch_json_or_vscode_2e26b08",
                ));
            }
            Ok(launch) => {
                let mut names: Vec<String> = launch
                    .configs
                    .iter()
                    .map(|c| format!("{} ({}, {})", c.name, c.kind, c.request))
                    .collect();
                for compound in &launch.compounds {
                    names.push(format!(
                        "{} (compound: {})",
                        compound.name,
                        compound.configurations.join(" + ")
                    ));
                }
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.launch_configurations_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(names.join(" · ")))),
                    )],
                ));
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// `/debug run [name]`: a launch configuration or compound by name (the first configuration
    /// without a name); with none in the workspace, the open file in its language's adapter.
    pub(crate) fn debug_run(&mut self, name: &str) {
        self.code.tools.debug.open = true;
        let launch = match config::load_launch(&self.launch_variables()) {
            Ok(launch) => launch,
            Err(err) => {
                self.status = StatusMessage::error(err);
                return;
            }
        };
        if !name.is_empty()
            && let Some(compound) = launch.compounds.iter().find(|c| c.name == name).cloned()
        {
            let mut sessions = Vec::new();
            for member in &compound.configurations {
                let Some(cfg) = launch.configs.iter().find(|c| &c.name == member) else {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.compound_arg0_no_launch_configuration_named_member",
                        &[
                            (
                                "arg0",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(compound.name))),
                            ),
                            (
                                "member",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&member)),
                            ),
                        ],
                    ));
                    return;
                };
                let Some(session) = self.session_from_config(cfg) else {
                    return;
                };
                sessions.push(session);
            }
            if sessions.is_empty() {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.compound_arg0_lists_no_configurations",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(compound.name))),
                    )],
                ));
                return;
            }
            self.debug_start_with_prelaunch(compound.pre_launch_task.clone(), sessions);
            return;
        }
        let chosen = if name.is_empty() {
            launch.configs.first()
        } else {
            launch.configs.iter().find(|c| c.name == name)
        };
        if let Some(chosen) = chosen {
            let chosen = chosen.clone();
            self.debug_begin_config(&chosen);
        } else if !name.is_empty() {
            let mut known: Vec<&str> = launch.configs.iter().map(|c| c.name.as_str()).collect();
            known.extend(launch.compounds.iter().map(|c| c.name.as_str()));
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.no_launch_configuration_named_name_arg0",
                &[
                    (
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                    ),
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(if known.is_empty() {
                                "none defined".to_owned()
                            } else {
                                known.join(", ")
                            }),
                        )),
                    ),
                ],
            ));
        } else {
            self.debug_run_open_file();
        }
    }

    /// Run the open file where its language's adapter can start the source itself.
    fn debug_run_open_file(&mut self) {
        let Some(path) = self.code.editor.as_ref().map(|e| self.absolute_of(&e.path)) else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.nothing_to_run_add_lumen_launch_json_or_open_a_file_or_d_915ff98",
            ));
            return;
        };
        let Some(spec) = adapter_for_extension(&path) else {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.no_debug_adapter_knows_arg0_debug_adapter_program_or_a_l_5f15bfc",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path.display()))),
                )],
            ));
            return;
        };
        if matches!(spec.name, "lldb-dap" | "codelldb") {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.a_native_program_must_be_built_first_debug_lldb_dap_prog_5bbcd20",
            ));
            return;
        }
        self.debug_start(spec.name, &path.to_string_lossy(), &[]);
    }

    /// The session a launch configuration describes (with `cwd` and any `preLaunchTask` noted).
    fn session_from_config(&mut self, cfg: &config::Config) -> Option<Session> {
        let Some(spec) = adapter_for_type(&cfg.kind) else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.configuration_arg0_no_debug_adapter_for_type_arg1_arg2",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(cfg.name))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(cfg.kind))),
                    ),
                    (
                        "arg2",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(ADAPTERS
                                .iter()
                                .map(|a| a.name)
                                .collect::<Vec<_>>()
                                .join(", ")),
                        )),
                    ),
                ],
            ));
            return None;
        };
        let name = spec.name;
        let mut body = cfg.body.clone();
        if let Some(map) = body.as_object_mut() {
            map.entry("cwd")
                .or_insert_with(|| json!(self.ws.cwd.to_string_lossy()));
        }
        let program = body
            .get("program")
            .and_then(Value::as_str)
            .unwrap_or(&cfg.name)
            .to_owned();
        Some(Session {
            adapter: name.to_owned(),
            request: cfg.request.clone(),
            arguments: body,
            label: if cfg.request == "attach" {
                cfg.name.clone()
            } else {
                program
            },
            connect: None,
        })
    }

    /// Start a configuration, running its `preLaunchTask` first when it names one.
    fn debug_begin_config(&mut self, cfg: &config::Config) {
        let task = cfg
            .body
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        let Some(session) = self.session_from_config(cfg) else {
            return;
        };
        self.debug_start_with_prelaunch(task, vec![session]);
    }

    /// Run `pre_launch` in the terminal (when set), then start all `sessions`.
    fn debug_start_with_prelaunch(&mut self, pre_launch: Option<String>, sessions: Vec<Session>) {
        if let Some(label) = pre_launch {
            match config::load_task(&self.launch_variables(), &label) {
                Ok(task) => self.start_prelaunch(&label, &task, sessions),
                Err(err) => self.status = StatusMessage::error(err),
            }
        } else {
            self.debug_start_sessions(sessions);
        }
    }

    /// Start a list of sessions at once: the first becomes the active session, the others are
    /// listed in the session switcher.
    fn debug_start_sessions(&mut self, sessions: Vec<Session>) {
        let mut iter = sessions.into_iter();
        let Some(first) = iter.next() else {
            return;
        };
        self.debug_begin(first);
        for session in iter {
            self.debug_spawn_child(session, false);
        }
    }

    /// Send a task to the integrated terminal and wait (in [`Self::poll_debug`]) for its exit
    /// marker before starting the queued sessions.
    fn start_prelaunch(&mut self, name: &str, task: &config::Task, sessions: Vec<Session>) {
        if !self.ensure_terminal_session() {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.pre_launch_task_name_could_not_start_the_integrated_term_33e0325",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
            return;
        }
        if !self.terminal_visible_live() {
            self.toggle_split_terminal();
        }
        self.terminal_leave_remote();
        let dialect = self.terminal_dialect();
        let dbg = &mut self.code.tools.debug;
        dbg.open = true;
        dbg.next_task += 1;
        let marker = format!("__LUMEN_TASK_DONE_{}__", dbg.next_task);
        let command = task.line(dialect);
        let line = dialect.with_exit_marker(&command, &marker);
        dbg.log(format!("running pre-launch task {name}: {command}"));
        dbg.prelaunch = Some(Prelaunch {
            name: name.to_owned(),
            marker,
            sessions,
        });
        self.terminal_send(format!("{line}\r").as_bytes());
        self.status = StatusMessage::working(&lumen_i18n::tr_args(
            "state.msg.running_pre_launch_task_name",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            )],
        ));
    }

    /// Check the terminal for the pre-launch task's exit marker; start its sessions on success.
    fn poll_prelaunch(&mut self) -> bool {
        let Some(prelaunch) = self.code.tools.debug.prelaunch.as_ref() else {
            return false;
        };
        let marker = format!("{}:", prelaunch.marker);
        let Some((lines, ..)) = self.terminal_screen() else {
            return false;
        };
        let code = lines.iter().rev().find_map(|line| {
            let at = line.find(&marker)?;
            let digits: String = line[at + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            digits.parse::<i32>().ok()
        });
        let Some(code) = code else {
            return false;
        };
        let Some(prelaunch) = self.code.tools.debug.prelaunch.take() else {
            return false;
        };
        if code == 0 {
            self.code
                .tools
                .debug
                .log(format!("pre-launch task {} finished", prelaunch.name));
            self.debug_start_sessions(prelaunch.sessions);
        } else {
            let text = lumen_i18n::tr_args(
                "state.msg.pre_launch_task_name_failed_exit_code",
                &[
                    (
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(prelaunch.name))),
                    ),
                    (
                        "code",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&code)),
                    ),
                ],
            );
            self.status = StatusMessage::error(text.clone());
            self.code.tools.debug.log_as(Category::Error, text);
        }
        true
    }

    /// `/debug attach <adapter> <pid|host:port|program>`. A `debugpy --listen` server speaks
    /// DAP directly on its port, so debugpy host:port connects to it as a TCP client.
    pub(crate) fn debug_attach(&mut self, adapter: &str, target: &str) {
        self.code.tools.debug.open = true;
        if adapter.is_empty() || target.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.debug_attach_adapter_pid_host_port_program",
            ));
            return;
        }
        let remote = target.rsplit_once(':').and_then(|(host, port)| {
            let port = port.parse::<u16>().ok()?;
            Some((if host.is_empty() { "127.0.0.1" } else { host }, port))
        });
        if adapter == "debugpy"
            && let Some((host, port)) = remote
        {
            self.debug_begin(Session {
                adapter: "debugpy".into(),
                request: "attach".into(),
                arguments: json!({"type": "python", "request": "attach", "justMyCode": false}),
                label: target.to_owned(),
                connect: Some((host.to_owned(), port)),
            });
            return;
        }
        let arguments = attach_arguments(adapter, target, &self.ws.cwd);
        self.debug_begin(Session {
            adapter: adapter.to_owned(),
            request: "attach".into(),
            arguments,
            label: target.to_owned(),
            connect: None,
        });
    }

    pub(crate) fn debug_start(&mut self, adapter: &str, program: &str, args: &[String]) {
        self.code.tools.debug.open = true;
        let arguments = launch_arguments(adapter, program, args, &self.ws.cwd);
        self.debug_begin(Session {
            adapter: adapter.to_owned(),
            request: "launch".into(),
            arguments,
            label: program.to_owned(),
            connect: None,
        });
    }

    /// `/debug restart`: end the session and start the same one again (running its
    /// `preLaunchTask` again when it has one).
    fn debug_restart(&mut self) {
        let Some(session) = self.code.tools.debug.session.clone() else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.no_debug_session_to_restart"));
            return;
        };
        self.debug_replay(session);
    }

    /// Start the same session again from its saved launch description.
    fn debug_replay(&mut self, session: Session) {
        let task = session
            .arguments
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        self.debug_start_with_prelaunch(task, vec![session]);
    }

    /// Build a session: choose the adapter, connect or spawn it and send `initialize`.
    fn debug_build_session(&self, session: Session) -> Result<Parked, StartError> {
        let adapter = session.adapter.clone();
        let adapter = adapter.as_str();
        let spec: Option<&AdapterSpec> = ADAPTERS.iter().find(|a| a.name == adapter);
        let pinned = self.code.tools.debug.adapter_override.is_some();
        let (client, tcp_port) = if let Some((host, port)) = session.connect.clone() {
            let client = Client::connect_tcp(&host, port).map_err(StartError::Failed)?;
            (client, Some(port))
        } else {
            // The test hook speaks TCP only when its arguments carry a port placeholder; a
            // real adapter is TCP when its spec says so.
            let (command, cmd_args, spec_tcp) =
                if let Some(over) = self.code.tools.debug.adapter_override.clone() {
                    // The test hook names its adapter; a real adapter must be known.
                    if spec.is_none() && !(cfg!(test) && adapter == "stub") {
                        return Err(StartError::UnknownAdapter(lumen_i18n::tr_args(
                            "state.msg.unknown_debug_adapter_adapter_usage",
                            &[
                                (
                                    "adapter",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&adapter)),
                                ),
                                (
                                    "usage",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                        &(self.debug_usage()),
                                    )),
                                ),
                            ],
                        )));
                    }
                    (over.0, over.1, false)
                } else {
                    let Some(spec) = spec else {
                        return Err(StartError::UnknownAdapter(lumen_i18n::tr_args(
                            "state.msg.unknown_debug_adapter_adapter_usage",
                            &[
                                (
                                    "adapter",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&adapter)),
                                ),
                                (
                                    "usage",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                        &(self.debug_usage()),
                                    )),
                                ),
                            ],
                        )));
                    };
                    let Some(path) = find_program(spec.command) else {
                        return Err(StartError::Failed(lumen_i18n::tr_args(
                            "state.msg.command_is_not_on_path_install",
                            &[
                                (
                                    "command",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(spec.command))),
                                ),
                                (
                                    "install",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(spec.install))),
                                ),
                            ],
                        )));
                    };
                    (
                        path,
                        spec.args.iter().map(|a| (*a).to_owned()).collect(),
                        spec.is_tcp(),
                    )
                };
            let tcp = spec_tcp
                || cmd_args
                    .iter()
                    .any(|a| a.contains(lumen_editor::debug::PORT_PLACEHOLDER));
            if tcp {
                let (client, port) = Client::spawn_tcp_with_port(&command, &cmd_args, &self.ws.cwd)
                    .map_err(StartError::Failed)?;
                (client, Some(port))
            } else {
                (
                    Client::spawn(&command, &cmd_args, &self.ws.cwd).map_err(StartError::Failed)?,
                    None,
                )
            }
        };
        let name = spec
            .map_or(if pinned { "stub" } else { "adapter" }, |s| s.name)
            .to_owned();
        let mut parked = Parked {
            client: Some(client),
            adapter: name,
            program: session.label.clone(),
            phase: Some(Phase::Starting),
            tcp_port,
            session: Some(session),
            ..Parked::default()
        };
        parked.send(
            "initialize",
            json!({"clientID": "lumen", "clientName": "Lumen", "adapterID": adapter, "linesStartAt1": true, "columnsStartAt1": true, "pathFormat": "path", "supportsVariableType": true, "supportsRunInTerminalRequest": true, "supportsStartDebuggingRequest": true}),
            Purpose::Initialize,
        );
        Ok(parked)
    }

    /// Start a root session, replacing every session of the previous run.
    fn debug_begin(&mut self, session: Session) {
        self.ensure_debug_loaded();
        self.code.tools.debug.open = true;
        self.debug_end_all("");
        match self.debug_build_session(session) {
            Ok(parked) => {
                let dbg = &mut self.code.tools.debug;
                dbg.parked = vec![None];
                dbg.active = 0;
                dbg.restore_active(parked);
                dbg.scroll = 0;
                dbg.inline_values.clear();
                self.status = StatusMessage::working(&lumen_i18n::tr_args(
                    "state.msg.debugging_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(self.code.tools.debug.program),
                        )),
                    )],
                ));
            }
            Err(StartError::UnknownAdapter(text)) => {
                self.status = StatusMessage::info(text);
            }
            Err(StartError::Failed(text)) => {
                self.status = StatusMessage::error(text);
            }
        }
    }

    /// Start a child session (a `startDebugging` request or another member of a compound).
    fn debug_spawn_child(&mut self, session: Session, activate: bool) {
        match self.debug_build_session(session) {
            Ok(parked) => {
                let label = parked.program.clone();
                let dbg = &mut self.code.tools.debug;
                dbg.open = true;
                if dbg.parked.is_empty() {
                    dbg.parked.push(None);
                }
                if activate {
                    let old = dbg.active;
                    let current = dbg.park_active();
                    dbg.parked[old] = Some(current);
                    dbg.parked.push(None);
                    dbg.active = dbg.parked.len() - 1;
                    dbg.restore_active(parked);
                    dbg.inline_values.clear();
                } else {
                    dbg.parked.push(Some(parked));
                }
                self.status = StatusMessage::working(&lumen_i18n::tr_args(
                    "state.msg.debugging_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&label)),
                    )],
                ));
            }
            Err(StartError::UnknownAdapter(text)) => {
                self.code.tools.debug.log_as(Category::Error, text.clone());
                self.status = StatusMessage::error(text);
            }
            Err(StartError::Failed(text)) => {
                self.code.tools.debug.log_as(Category::Error, text.clone());
                self.status = StatusMessage::error(text);
            }
        }
    }

    /// Handle a `startDebugging` request from an adapter: answer it and queue the child session
    /// (started after the current poll so the parent's state stays intact).
    pub(super) fn debug_start_child_request(&mut self, arguments: &Value) -> Result<Value, String> {
        let configuration = arguments
            .get("configuration")
            .filter(|c| c.is_object())
            .ok_or(lumen_i18n::tr(
                "korean.msg.startdebugging_without_a_configuration",
            ))?;
        let name = configuration["name"]
            .as_str()
            .unwrap_or("child session")
            .to_owned();
        let request = arguments["request"]
            .as_str()
            .or_else(|| configuration["request"].as_str())
            .unwrap_or("launch")
            .to_owned();
        let kind = configuration["type"].as_str().unwrap_or("");
        let parent = self.code.tools.debug.adapter.clone();
        let adapter = adapter_for_type(kind).map_or_else(|| parent.clone(), |s| s.name.to_owned());
        let mut body = configuration.clone();
        if let Some(map) = body.as_object_mut() {
            map.entry("cwd")
                .or_insert_with(|| json!(self.ws.cwd.to_string_lossy()));
        }
        let label = body["name"].as_str().unwrap_or(&name).to_owned();
        // A debugpy subprocess connects back to this adapter's server listener; the new
        // session is a second DAP client on the same TCP adapter.
        let connect = if adapter == "debugpy" {
            self.code
                .tools
                .debug
                .tcp_port
                .map(|port| ("127.0.0.1".to_owned(), port))
        } else {
            None
        };
        self.code
            .tools
            .debug
            .log_as(Category::Console, format!("starting child session {label}"));
        self.code.tools.debug.pending_children.push(Session {
            adapter,
            request,
            arguments: body,
            label,
            connect,
        });
        Ok(json!({}))
    }

    fn debug_control(&mut self, command: &str) {
        let dbg = &mut self.code.tools.debug;
        if !dbg.live() {
            // Nothing is running: `continue` starts the last session again.
            if command == "continue"
                && let Some(session) = dbg.session.clone()
            {
                self.debug_replay(session);
            } else if command == "continue" && self.code.edit_mode {
                self.debug_run("");
            } else {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.no_debug_session_start_one_with_debug_run_or_debug_adapt_9cad5e9",
                ));
            }
            return;
        }
        if command != "pause" && dbg.phase != Some(Phase::Stopped) {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.the_program_is_running_pause_it_first",
            ));
            return;
        }
        let thread = dbg.thread;
        dbg.send(command, json!({"threadId": thread}), Purpose::Control);
        if command != "pause" {
            dbg.phase = Some(Phase::Running);
            dbg.frames.clear();
            dbg.vars.clear();
        }
    }

    fn debug_evaluate(&mut self, expression: &str) {
        let dbg = &mut self.code.tools.debug;
        if expression.is_empty() || !dbg.live() || dbg.phase != Some(Phase::Stopped) {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.evaluate_needs_a_stopped_program_debug_eval_expression",
            ));
            return;
        }
        let frame = dbg.frames.get(dbg.frame).map(|f| f.id);
        dbg.log_as(Category::Input, format!("> {expression}"));
        dbg.send(
            "evaluate",
            json!({"expression": expression, "frameId": frame, "context": "repl"}),
            Purpose::Evaluate,
        );
    }

    /// Select a stack frame: show its scopes and open its file at its line.
    pub fn debug_select_frame(&mut self, index: usize) {
        let dbg = &mut self.code.tools.debug;
        let Some(frame) = dbg.frames.get(index).cloned() else {
            return;
        };
        dbg.frame = index;
        dbg.vars.clear();
        dbg.send("scopes", json!({"frameId": frame.id}), Purpose::Scopes);
        dbg.refresh_watches();
        self.show_debug_position(&frame);
        self.refresh_inline_values();
    }

    /// Select another session of this run (the session switcher in the Debug panel).
    pub fn debug_switch_session(&mut self, index: usize) {
        if index >= self.code.tools.debug.parked.len() || index == self.code.tools.debug.active {
            return;
        }
        self.code.tools.debug.switch_to(index);
        let label = self.code.tools.debug.program.clone();
        let live = self.code.tools.debug.live();
        self.status = StatusMessage::info(if live {
            lumen_i18n::tr_args(
                "state.msg.debug_session_label",
                &[(
                    "label",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&label)),
                )],
            )
        } else {
            lumen_i18n::tr_args(
                "state.msg.debug_session_label_ended",
                &[(
                    "label",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&label)),
                )],
            )
        });
        self.refresh_inline_values();
    }

    /// The inline value shown at the end of a zero-based editor line, when the debugger stopped
    /// in the open file and a local was assigned on it.
    pub fn editor_inline_value(&self, line: usize) -> Option<String> {
        self.code
            .tools
            .debug
            .inline_values
            .iter()
            .find(|(at, _)| *at == line)
            .map(|(_, text)| text.clone())
    }

    /// Recompute the inline local values of the stopped frame in the open file. Values come
    /// from the Locals scope the adapter answered for the current stack frame; each is placed
    /// at the last line up to the stop where the variable is assigned.
    pub(super) fn refresh_inline_values(&mut self) {
        let dbg = &self.code.tools.debug;
        let Some(editor) = self.code.editor.as_ref() else {
            self.code.tools.debug.inline_values.clear();
            return;
        };
        if dbg.phase != Some(Phase::Stopped) {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        let Some(frame) = dbg.frames.get(dbg.frame) else {
            self.code.tools.debug.inline_values.clear();
            return;
        };
        let (open, stopped) = (
            self.absolute_of(&editor.path),
            self.absolute_of(&frame.path),
        );
        let same = open == stopped
            || lumen_common::paths::canonicalize(&open).is_ok_and(|open| {
                lumen_common::paths::canonicalize(&stopped).is_ok_and(|s| s == open)
            });
        if !same {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        // Locals: rows under a depth-0 scope named like "Locals"; if the adapter names scopes
        // differently, the rows of its first non-global scope.
        let mut locals: Vec<(String, String)> = Vec::new();
        let mut fallback: Vec<(String, String)> = Vec::new();
        let mut fallback_scope: Option<String> = None;
        let mut in_locals = false;
        let mut in_fallback = false;
        for row in &dbg.vars {
            if row.depth == 0 {
                let lower = row.name.to_ascii_lowercase();
                in_locals = lower.contains("local");
                in_fallback = !in_locals
                    && !lower.contains("global")
                    && fallback_scope
                        .as_deref()
                        .is_none_or(|scope| scope == row.name);
                if in_fallback && fallback_scope.is_none() {
                    fallback_scope = Some(row.name.clone());
                }
                continue;
            }
            if row.depth == 1 && !row.name.is_empty() && !row.value.is_empty() {
                if in_locals {
                    locals.push((row.name.clone(), row.value.clone()));
                } else if in_fallback {
                    fallback.push((row.name.clone(), row.value.clone()));
                }
            }
        }
        if locals.is_empty() {
            locals = fallback;
        }
        locals.truncate(60);
        let stop = frame.line.saturating_sub(1);
        let lines: Vec<&str> = editor.text.split('\n').collect();
        if lines.is_empty() {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        let stop = stop.min(lines.len() - 1);
        let mut per_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (name, value) in locals {
            if !valid_ident(&name) {
                continue;
            }
            let found = (0..=stop)
                .rev()
                .find(|&line| assigned_on(lines[line], &name));
            if let Some(line) = found {
                let entry = format!("{name} = {value}");
                let slot = per_line.entry(line).or_default();
                if !slot.contains(&entry) {
                    slot.push(entry);
                }
            }
        }
        let values: Vec<(usize, String)> = per_line
            .into_iter()
            .map(|(line, texts)| (line, texts.join("  ")))
            .collect();
        self.code.tools.debug.inline_values = values;
    }

    /// Show another thread's stack.
    pub fn debug_select_thread(&mut self, id: i64) {
        let dbg = &mut self.code.tools.debug;
        if dbg.phase != Some(Phase::Stopped) || !dbg.threads.iter().any(|t| t.id == id) {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.threads_can_be_selected_while_the_program_is_paused",
            ));
            return;
        }
        dbg.thread = id;
        dbg.frames.clear();
        dbg.vars.clear();
        dbg.send(
            "stackTrace",
            json!({"threadId": id, "levels": 50}),
            Purpose::Stack,
        );
        dbg.section = Section::Stack;
    }

    /// Expand or collapse a variables row; children are fetched on first expansion.
    pub fn debug_toggle_variable(&mut self, id: u64) {
        let dbg = &mut self.code.tools.debug;
        let Some(at) = dbg.row_of(id) else {
            return;
        };
        let row = dbg.vars[at].clone();
        if row.reference <= 0 {
            return;
        }
        if row.expanded {
            let depth = row.depth;
            let end = dbg.vars[at + 1..]
                .iter()
                .position(|r| r.depth <= depth)
                .map_or(dbg.vars.len(), |n| at + 1 + n);
            dbg.vars.drain(at + 1..end);
            dbg.vars[at].expanded = false;
        } else {
            dbg.vars[at].expanded = true;
            dbg.send(
                "variables",
                json!({"variablesReference": row.reference}),
                Purpose::Variables(id),
            );
        }
    }

    pub fn debug_press(&mut self, key: &str) -> bool {
        match key {
            "debug.continue" => self.debug_control("continue"),
            "debug.next" => self.debug_control("next"),
            "debug.in" => self.debug_control("stepIn"),
            "debug.out" => self.debug_control("stepOut"),
            "debug.pause" => self.debug_control("pause"),
            "debug.stop" => self.debug_stop(&lumen_i18n::tr("state.msg.debug_session_stopped")),
            "debug.restart" => self.debug_restart(),
            "debug.close" => {
                self.code.tools.debug.open = false;
                self.code.tools.debug.console_focus = false;
            }
            "debug.console.focus" => self.code.tools.debug.console_focus = true,
            "debug.watch.add" => {
                let dbg = &mut self.code.tools.debug;
                dbg.console_input = "/watch ".into();
                dbg.console_focus = true;
            }
            "debug.scroll.up" => {
                let dbg = &mut self.code.tools.debug;
                dbg.scroll = dbg.scroll.saturating_sub(3);
            }
            "debug.scroll.down" => self.code.tools.debug.scroll += 3,
            _ => {
                if let Some(name) = key.strip_prefix("debug.section.") {
                    let Some(section) = Section::ALL.iter().find(|s| s.id() == name) else {
                        return false;
                    };
                    self.code.tools.debug.section = *section;
                    self.code.tools.debug.scroll = 0;
                } else if let Some(index) = key
                    .strip_prefix("debug.frame.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_select_frame(index);
                } else if let Some(id) = key.strip_prefix("debug.var.").and_then(|n| n.parse().ok())
                {
                    self.debug_toggle_variable(id);
                } else if let Some(id) = key
                    .strip_prefix("debug.thread.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_select_thread(id);
                } else if let Some(id) = key
                    .strip_prefix("debug.watch.rm.")
                    .and_then(|n| n.parse::<u64>().ok())
                {
                    self.debug_remove_watch(id);
                } else if let Some(index) = key
                    .strip_prefix("debug.session.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_switch_session(index);
                } else if let Some(index) = key
                    .strip_prefix("debug.bp.go.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_breakpoint_row(index, false);
                } else if let Some(index) = key
                    .strip_prefix("debug.bp.rm.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_breakpoint_row(index, true);
                } else {
                    return false;
                }
            }
        }
        true
    }

    fn debug_remove_watch(&mut self, id: u64) {
        self.code.tools.debug.watches.retain(|w| w.id != id);
        self.save_debug_state();
    }

    /// A row of the Breakpoints list: open it (or toggle an exception filter), or remove it.
    fn debug_breakpoint_row(&mut self, index: usize, remove: bool) {
        let Some(entry) = self
            .code
            .tools
            .debug
            .flat_breakpoints()
            .into_iter()
            .nth(index)
        else {
            return;
        };
        match entry {
            BpEntry::Source(path, line, _) => {
                if remove {
                    if let Some(lines) = self.code.tools.debug.breakpoints.get_mut(&path) {
                        lines.remove(&line);
                        if lines.is_empty() {
                            self.code.tools.debug.breakpoints.remove(&path);
                        }
                    }
                    self.breakpoints_changed(&path);
                } else {
                    let frame = Frame {
                        id: 0,
                        name: String::new(),
                        path: path.to_string_lossy().into_owned(),
                        line: line + 1,
                    };
                    self.show_debug_position(&frame);
                }
            }
            BpEntry::Function(at) => {
                if remove && at < self.code.tools.debug.function_bps.len() {
                    self.code.tools.debug.function_bps.remove(at);
                    self.save_debug_state();
                    if self.code.tools.debug.live() {
                        self.send_function_breakpoints();
                    }
                }
            }
            BpEntry::Exception(id) => self.debug_exception_command(&id),
        }
    }

    /// End the session (stopping it also ends a launched debuggee; an attached one is left).
    pub(crate) fn debug_stop(&mut self, message: &str) {
        self.code.tools.debug.prelaunch = None;
        self.debug_end_all(message);
    }

    /// End every session (user stop, or a new root session replacing the old run).
    fn debug_end_all(&mut self, message: &str) {
        let terminate = !self
            .code
            .tools
            .debug
            .session
            .as_ref()
            .is_some_and(Session::detaches);
        self.debug_end_active(message, terminate);
        let mut clients: Vec<Client> = Vec::new();
        for slot in self.code.tools.debug.parked.iter_mut().flatten() {
            if let Some(mut client) = slot.client.take() {
                let terminate = !slot.session.as_ref().is_some_and(Session::detaches);
                client.disconnect(terminate);
                clients.push(client);
            }
            slot.session = None;
            slot.frames.clear();
            slot.vars.clear();
            slot.threads.clear();
        }
        if !clients.is_empty() {
            let _ = std::thread::Builder::new()
                .name("debug-shutdown".into())
                .spawn(lumen_i18n::inherit(move || {
                    for mut client in clients {
                        client.shutdown();
                    }
                }));
        }
        let dbg = &mut self.code.tools.debug;
        dbg.parked.clear();
        dbg.active = 0;
        if dbg.session.is_some() {
            dbg.parked.push(None);
        }
        dbg.unverified.clear();
        dbg.bp_ids.clear();
    }

    /// End only the active session: `disconnect` (with `terminate`, which ends the debuggee),
    /// then the adapter process goes off-thread.
    fn debug_end_active(&mut self, message: &str, terminate: bool) {
        let dbg = &mut self.code.tools.debug;
        if let Some(mut client) = dbg.client.take() {
            client.disconnect(terminate);
            let _ = std::thread::Builder::new()
                .name("debug-shutdown".into())
                .spawn(lumen_i18n::inherit(move || client.shutdown()));
            if !message.is_empty() {
                self.status = StatusMessage::info(message.to_owned());
            }
        }
        let dbg = &mut self.code.tools.debug;
        dbg.requests.clear();
        dbg.frames.clear();
        dbg.threads.clear();
        dbg.vars.clear();
        dbg.inline_values.clear();
        dbg.tcp_port = None;
        for watch in &mut dbg.watches {
            watch.value.clear();
            watch.error = false;
        }
        if dbg.phase.is_some() {
            dbg.phase = Some(Phase::Ended);
        }
    }

    /// When the active session ended and another one is live, switch to that one.
    fn select_live_if_ended(&mut self) {
        if self.code.tools.debug.client.is_some() {
            return;
        }
        let Some(index) =
            self.code
                .tools
                .debug
                .parked
                .iter()
                .enumerate()
                .find_map(|(index, slot)| {
                    slot.as_ref()
                        .filter(|slot| slot.client.is_some())
                        .map(|_| index)
                })
        else {
            return;
        };
        self.code.tools.debug.switch_to(index);
        self.refresh_inline_values();
    }

    /// Drain every session's adapter. Returns whether the UI changed.
    pub(crate) fn poll_debug(&mut self) -> bool {
        self.ensure_debug_loaded();
        let mut changed = self.follow_breakpoint_edits();
        changed |= self.poll_prelaunch();
        let count = self.code.tools.debug.parked.len();
        self.code.tools.debug.polling = true;
        if count > 0 {
            for index in 0..count {
                let active = self.code.tools.debug.active;
                if index == active {
                    changed |= self.poll_active_session();
                } else {
                    self.code.tools.debug.switch_to(index);
                    changed |= self.poll_active_session();
                    if index < self.code.tools.debug.parked.len() {
                        self.code.tools.debug.switch_to(active);
                    }
                }
            }
        }
        self.code.tools.debug.polling = false;
        let children = std::mem::take(&mut self.code.tools.debug.pending_children);
        for session in children {
            changed = true;
            self.debug_spawn_child(session, true);
        }
        if count > 0 || !self.code.tools.debug.parked.is_empty() {
            let was = self.code.tools.debug.active;
            self.select_live_if_ended();
            if self.code.tools.debug.active != was {
                changed = true;
            }
        }
        changed
    }

    /// Poll one session (the active fields). Returns whether its adapter reported anything.
    fn poll_active_session(&mut self) -> bool {
        let Some(client) = self.code.tools.debug.client.as_mut() else {
            return false;
        };
        let messages = client.poll();
        let changed = !messages.is_empty();
        for message in messages {
            match message {
                Message::Response {
                    token,
                    success,
                    body,
                    message,
                    command,
                } => {
                    let Some(purpose) = self.code.tools.debug.requests.remove(&token) else {
                        continue;
                    };
                    if success {
                        self.debug_answer(purpose, &body);
                    } else {
                        self.debug_failed(purpose, &command, &message);
                    }
                }
                Message::Event { name, body } => self.debug_event(&name, &body),
                Message::Reverse {
                    seq,
                    command,
                    arguments,
                } => self.debug_reverse_request(seq, &command, &arguments),
                Message::Exited(reason) => {
                    self.code.tools.debug.log(reason.clone());
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.debugging_ended_reason",
                        &[(
                            "reason",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&reason)),
                        )],
                    ));
                    let terminate = !self
                        .code
                        .tools
                        .debug
                        .session
                        .as_ref()
                        .is_some_and(Session::detaches);
                    self.debug_end_active("", terminate);
                }
            }
        }
        changed
    }

    fn debug_failed(&mut self, purpose: Purpose, command: &str, message: &str) {
        let text = if message.is_empty() {
            format!("{command} failed")
        } else {
            message.to_owned()
        };
        match purpose {
            Purpose::Evaluate => self.code.tools.debug.log_as(Category::Error, text),
            Purpose::Watch(id) => {
                if let Some(w) = self
                    .code
                    .tools
                    .debug
                    .watches
                    .iter_mut()
                    .find(|w| w.id == id)
                {
                    w.value = text;
                    w.error = true;
                }
            }
            Purpose::Initialize | Purpose::Launch => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.debugging_could_not_start_text",
                    &[(
                        "text",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&text)),
                    )],
                ));
                self.code.tools.debug.log_as(Category::Error, text);
                self.debug_stop("");
            }
            _ => {
                self.code
                    .tools
                    .debug
                    .log_as(Category::Error, format!("{command}: {text}"));
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.debugger_text",
                    &[(
                        "text",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&text)),
                    )],
                ));
            }
        }
    }

    fn debug_answer(&mut self, purpose: Purpose, body: &Value) {
        let mut refresh_inline = false;
        let mut save = false;
        {
            let dbg = &mut self.code.tools.debug;
            match purpose {
                Purpose::Initialize => {
                    dbg.exception_options = parse_exception_filters(body);
                    let (command, arguments) =
                        dbg.session.as_ref().map_or(("launch", Value::Null), |s| {
                            (
                                if s.detaches() { "attach" } else { "launch" },
                                s.arguments.clone(),
                            )
                        });
                    dbg.send(command, arguments, Purpose::Launch);
                }
                Purpose::Threads => {
                    dbg.threads = parse_threads(body);
                    if !dbg.threads.iter().any(|t| t.id == dbg.thread)
                        && let Some(first) = dbg.threads.first()
                    {
                        dbg.thread = first.id;
                    }
                    dbg.send(
                        "stackTrace",
                        json!({"threadId": dbg.thread, "levels": 50}),
                        Purpose::Stack,
                    );
                }
                Purpose::Stack => {
                    dbg.frames = parse_frames(body);
                    dbg.frame = 0;
                    dbg.refresh_watches();
                    if let Some(top) = dbg.frames.first().cloned() {
                        dbg.send("scopes", json!({"frameId": top.id}), Purpose::Scopes);
                        self.show_debug_position(&top);
                    }
                    refresh_inline = true;
                }
                Purpose::Scopes => {
                    let scopes = body["scopes"].as_array().cloned().unwrap_or_default();
                    dbg.vars.clear();
                    for scope in scopes {
                        let expensive = scope["expensive"].as_bool().unwrap_or(false);
                        let mut row = dbg.make_row(0, &scope, !expensive);
                        row.value = String::new();
                        let (id, reference) = (row.id, row.reference);
                        dbg.vars.push(row);
                        if !expensive && reference > 0 {
                            dbg.send(
                                "variables",
                                json!({"variablesReference": reference}),
                                Purpose::Variables(id),
                            );
                        }
                    }
                }
                Purpose::Variables(parent) => {
                    let Some(at) = dbg.row_of(parent) else {
                        return;
                    };
                    let depth = dbg.vars[at].depth + 1;
                    let rows: Vec<VarRow> = body["variables"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .map(|v| dbg.make_row(depth, v, false))
                                .collect()
                        })
                        .unwrap_or_default();
                    // A late answer for a row that was collapsed meanwhile is dropped.
                    if dbg.vars[at].expanded {
                        dbg.vars.splice(at + 1..at + 1, rows);
                    }
                    refresh_inline = true;
                }
                Purpose::Evaluate => {
                    let result = body["result"].as_str().unwrap_or_default().to_owned();
                    dbg.log_as(Category::Result, result);
                }
                Purpose::Watch(id) => {
                    if let Some(w) = dbg.watches.iter_mut().find(|w| w.id == id) {
                        w.value = body["result"].as_str().unwrap_or_default().to_owned();
                        w.error = false;
                    }
                }
                Purpose::Breakpoints(path) => save = dbg.record_breakpoints(&path, body),
                Purpose::Launch
                | Purpose::FunctionBreakpoints
                | Purpose::ExceptionBreakpoints
                | Purpose::ConfigurationDone
                | Purpose::Control => {}
            }
        }
        if refresh_inline {
            self.refresh_inline_values();
        }
        if save {
            self.save_debug_state();
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one match over DAP event names sharing state updates"
    )]
    fn debug_event(&mut self, name: &str, body: &Value) {
        let mut inline = false;
        let mut save = false;
        let mut end = false;
        {
            let dbg = &mut self.code.tools.debug;
            match name {
                "initialized" => {
                    let paths: Vec<PathBuf> = dbg.breakpoints.keys().cloned().collect();
                    let (functions, exceptions) = (
                        !dbg.function_bps.is_empty(),
                        !dbg.exception_filters.is_empty(),
                    );
                    for path in &paths {
                        self.send_breakpoints(path);
                    }
                    if functions {
                        self.send_function_breakpoints();
                    }
                    if exceptions {
                        self.send_exception_breakpoints();
                    }
                    self.code.tools.debug.send(
                        "configurationDone",
                        json!({}),
                        Purpose::ConfigurationDone,
                    );
                    self.code.tools.debug.phase = Some(Phase::Running);
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.debugging_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(self.code.tools.debug.program),
                            )),
                        )],
                    ));
                }
                "stopped" => {
                    dbg.phase = Some(Phase::Stopped);
                    if let Some(thread) = body["threadId"].as_i64() {
                        dbg.thread = thread;
                    }
                    let reason = body["reason"].as_str().unwrap_or("stopped").to_owned();
                    let detail = body["text"]
                        .as_str()
                        .or_else(|| body["description"].as_str())
                        .filter(|d| !d.is_empty());
                    match detail {
                        Some(d) => dbg.log(format!("stopped: {reason} ({d})")),
                        None => dbg.log(format!("stopped: {reason}")),
                    }
                    dbg.send("threads", json!({}), Purpose::Threads);
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.paused_reason",
                        &[(
                            "reason",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&reason)),
                        )],
                    ));
                }
                "continued" => {
                    dbg.phase = Some(Phase::Running);
                    dbg.frames.clear();
                    dbg.vars.clear();
                    inline = true;
                }
                "output" => {
                    let category = match body["category"].as_str() {
                        Some("stdout") => Category::Stdout,
                        Some("stderr") => Category::Stderr,
                        Some("important") => Category::Important,
                        Some("telemetry") => return,
                        _ => Category::Console,
                    };
                    if let Some(text) = body["output"].as_str() {
                        for line in text.lines() {
                            dbg.log_as(category, line.to_owned());
                        }
                    }
                }
                "thread" => {
                    if dbg.phase == Some(Phase::Stopped) {
                        dbg.send("threads", json!({}), Purpose::Threads);
                    }
                }
                "breakpoint" => {
                    let bp = &body["breakpoint"];
                    if let Some(id) = bp["id"].as_i64()
                        && let Some((path, old)) = dbg.bp_ids.get(&id).cloned()
                    {
                        let actual = bp["line"]
                            .as_u64()
                            .map_or(old, |l| (l.saturating_sub(1)) as usize);
                        if actual != old {
                            dbg.adjust_breakpoint(&path, old, actual);
                            dbg.bp_ids.insert(id, (path.clone(), actual));
                            save = true;
                        }
                        let target = (path, actual);
                        if bp["verified"].as_bool() == Some(false) {
                            dbg.unverified.insert(target);
                        } else {
                            dbg.unverified.remove(&target);
                        }
                    }
                }
                "terminated" | "exited" => {
                    let code = body["exitCode"]
                        .as_i64()
                        .map(|c| format!(" (exit {c})"))
                        .unwrap_or_default();
                    dbg.log(lumen_i18n::tr_with(
                        "korean.msg.program_ended",
                        &[("code", &code)],
                    ));
                    if name == "terminated" {
                        end = true;
                    }
                }
                _ => {}
            }
        }
        if inline {
            self.refresh_inline_values();
        }
        if save {
            self.save_debug_state();
        }
        if end {
            self.debug_session_ended(body);
        }
    }

    /// A session ended: disconnect it, switch to another live session when there is one.
    fn debug_session_ended(&mut self, body: &Value) {
        let code = body["exitCode"]
            .as_i64()
            .map(|c| format!(" (exit {c})"))
            .unwrap_or_default();
        let terminate = !self
            .code
            .tools
            .debug
            .session
            .as_ref()
            .is_some_and(Session::detaches);
        self.debug_end_active("", terminate);
        if !self.code.tools.debug.polling {
            self.select_live_if_ended();
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.debug_session_finished_code",
            &[(
                "code",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&code)),
            )],
        ));
    }

    /// Typed text for the console input of the Debug panel, while it has the focus.
    pub(crate) fn debug_console_key(&mut self, key: &KeyInput) -> bool {
        let dbg = &mut self.code.tools.debug;
        if !dbg.console_focus {
            return false;
        }
        match key {
            KeyInput::Escape => dbg.console_focus = false,
            KeyInput::Text(text) => {
                dbg.console_input
                    .extend(text.chars().filter(|c| !c.is_control()));
                dbg.history_at = None;
            }
            KeyInput::Backspace => {
                dbg.console_input.pop();
            }
            KeyInput::Up | KeyInput::Down => {
                if dbg.history.is_empty() {
                    return true;
                }
                let last = dbg.history.len() - 1;
                let at = match (key, dbg.history_at) {
                    (KeyInput::Up, None) => last,
                    (KeyInput::Up, Some(i)) => i.saturating_sub(1),
                    (_, Some(i)) if i < last => i + 1,
                    _ => {
                        dbg.history_at = None;
                        dbg.console_input.clear();
                        return true;
                    }
                };
                dbg.history_at = Some(at);
                dbg.console_input = dbg.history[at].clone();
            }
            KeyInput::Enter => {
                let line = std::mem::take(&mut dbg.console_input);
                dbg.history_at = None;
                let line = line.trim().to_owned();
                if line.is_empty() {
                    return true;
                }
                if dbg.history.last() != Some(&line) {
                    dbg.history.push(line.clone());
                    if dbg.history.len() > HISTORY_LINES {
                        dbg.history.remove(0);
                    }
                }
                if let Some(command) = line.strip_prefix('/') {
                    self.handle_debug_command(command);
                } else if !self.code.tools.debug.live() {
                    self.status = StatusMessage::info(lumen_i18n::tr(
                        "state.msg.no_debug_session_run_starts_one_watch_expr_adds_a_watch",
                    ));
                } else {
                    self.debug_evaluate(&line);
                }
            }
            _ => return false,
        }
        true
    }

    /// Show the stopped file at its line (and move the caret there).
    fn show_debug_position(&mut self, frame: &Frame) {
        if frame.path.is_empty() {
            return;
        }
        let path = self.absolute_of(&frame.path);
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return;
        };
        let real = lumen_common::paths::canonicalize(&path).unwrap_or(path);
        let Ok(relative) = real.strip_prefix(&root) else {
            return;
        };
        let relative = crate::util::relative_text(relative);
        let current = self.code.editor.as_ref().map(|e| self.absolute_of(&e.path));
        let same = current
            .as_deref()
            .is_some_and(|c| lumen_common::paths::canonicalize(c).is_ok_and(|c| c == real));
        if same {
            self.set_caret_line(frame.line.saturating_sub(1));
        } else {
            self.code.tools.reenter_edit = self.code.edit_mode;
            self.code.tools.goto_after_open = Some((frame.line.saturating_sub(1) as u32, 0));
            self.open_file(&format!("{relative}#L{}", frame.line));
        }
    }

    fn set_caret_line(&mut self, line: usize) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let mut at = 0;
        for _ in 0..line {
            at = editor.text[at..].find('\n').map_or(at, |i| at + i + 1);
        }
        self.set_caret(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoint_options_are_read_in_any_order() {
        let (line, spec) = parse_bp_tail("12 if i > 3 && ok hit 4 log value is {i}");
        assert_eq!(line, Some(11));
        assert_eq!(spec.condition.as_deref(), Some("i > 3 && ok"));
        assert_eq!(spec.hit_count.as_deref(), Some("4"));
        assert_eq!(spec.log_message.as_deref(), Some("value is {i}"));
        let (line, spec) = parse_bp_tail("hit >= 2");
        assert_eq!(line, None);
        assert_eq!(spec.hit_count.as_deref(), Some(">= 2"));
        assert_eq!(parse_bp_tail("").1, BpSpec::default());
        assert_eq!(parse_bp_tail("7").0, Some(6));
        assert_eq!(
            parse_bp_tail("if").1,
            BpSpec::default(),
            "a keyword alone is empty"
        );
    }

    #[test]
    fn a_breakpoint_request_item_carries_its_options() {
        let spec = BpSpec {
            condition: Some("a".into()),
            hit_count: Some("3".into()),
            log_message: Some("m".into()),
        };
        assert_eq!(
            spec.request_item(4),
            json!({"line": 5, "condition": "a", "hitCondition": "3", "logMessage": "m"})
        );
        assert_eq!(BpSpec::default().request_item(0), json!({"line": 1}));
        assert_eq!(spec.mark(), BpMark::Log);
    }
}
