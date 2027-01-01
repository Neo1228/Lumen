//! Debug sessions: polling, events, stepping and ending.

use super::*;

/// What a debug session was asked to do; kept for `restart`.
#[derive(Clone, Debug)]
pub(super) struct Session {
    /// An [`ADAPTERS`] name (or `stub` for the test hook).
    pub(super) adapter: String,
    /// `launch` or `attach`.
    pub(super) request: String,
    pub(super) arguments: Value,
    pub(super) label: String,
    /// Connect this session to a running DAP server instead of spawning an adapter.
    pub(super) connect: Option<(String, u16)>,
}

/// A session that is not the active one: its adapter, phase and panel state, swapped in when
/// the user picks it in the session switcher.
#[derive(Default)]
pub(super) struct Parked {
    pub(super) client: Option<Client>,
    pub(super) session: Option<Session>,
    /// TCP endpoint of the adapter (a child session connects to the same server).
    pub(super) tcp_port: Option<u16>,
    pub(super) adapter: String,
    pub(super) program: String,
    pub(super) phase: Option<Phase>,
    pub(super) requests: HashMap<u64, Purpose>,
    pub(super) next_token: u64,
    pub(super) thread: i64,
    pub(super) threads: Vec<ThreadRow>,
    pub(super) frames: Vec<Frame>,
    pub(super) frame: usize,
    pub(super) vars: Vec<VarRow>,
    pub(super) next_var: u64,
    pub(super) console: Vec<ConsoleLine>,
    pub(super) inline_values: Vec<(usize, String)>,
}

impl Parked {
    pub(super) fn send(&mut self, command: &str, arguments: Value, purpose: Purpose) {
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
pub(super) enum StartError {
    UnknownAdapter(String),
    Failed(String),
    /// The adapter lies in the project and the user has not trusted it.
    Untrusted(PathBuf),
}

/// A `preLaunchTask` running in the terminal; its sessions start when the marker line appears.
pub(super) struct Prelaunch {
    pub(super) name: String,
    pub(super) marker: String,
    pub(super) sessions: Vec<Session>,
}

impl Session {
    pub(super) fn detaches(&self) -> bool {
        self.request == "attach"
    }
}

impl DebugState {
    pub(super) fn park_active(&mut self) -> Parked {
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

    pub(super) fn restore_active(&mut self, parked: Parked) {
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
    pub(super) fn switch_to(&mut self, index: usize) {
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
    pub(super) fn session_rows(&self) -> Vec<(String, Option<Phase>, bool)> {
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
}

pub(super) fn parse_threads(body: &Value) -> Vec<ThreadRow> {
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

pub(super) fn parse_frames(body: &Value) -> Vec<Frame> {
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

impl State {
    pub(super) fn debug_control(&mut self, command: &str) {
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

    /// End the session (stopping it also ends a launched debuggee; an attached one is left).
    pub(crate) fn debug_stop(&mut self, message: &str) {
        self.code.tools.debug.prelaunch = None;
        self.debug_end_all(message);
    }

    /// Leaving the app: ask every adapter to disconnect and wait until it is gone, so that
    /// nothing it launched is left running.
    pub(crate) fn debug_quit(&mut self) {
        let dbg = &mut self.code.tools.debug;
        let active = (dbg.client.take(), dbg.session.take());
        let parked = dbg
            .parked
            .iter_mut()
            .flatten()
            .map(|slot| (slot.client.take(), slot.session.take()));
        for (client, session) in std::iter::once(active).chain(parked) {
            if let Some(mut client) = client {
                client.disconnect(!session.as_ref().is_some_and(Session::detaches));
                client.shutdown();
            }
        }
    }

    /// End every session (user stop, or a new root session replacing the old run).
    pub(super) fn debug_end_all(&mut self, message: &str) {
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
    pub(super) fn debug_end_active(&mut self, message: &str, terminate: bool) {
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
    pub(super) fn select_live_if_ended(&mut self) {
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
    pub(super) fn poll_active_session(&mut self) -> bool {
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

    pub(super) fn debug_failed(&mut self, purpose: Purpose, command: &str, message: &str) {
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

    pub(super) fn debug_answer(&mut self, purpose: Purpose, body: &Value) {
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
    pub(super) fn debug_event(&mut self, name: &str, body: &Value) {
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
    pub(super) fn debug_session_ended(&mut self, body: &Value) {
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
}
