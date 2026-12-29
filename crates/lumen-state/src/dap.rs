//! Debug-adapter session commands and polling.

use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lumen_editor::dap::{DapEvent, DapSession, encode_message, try_parse_message};

use crate::State;
use crate::os::find_program;
use crate::status::StatusMessage;
use crate::util::shorten;

/// Unparsed debug-adapter bytes kept before the buffer is dropped.
const DAP_BUFFER_CAP: usize = 4 * 1024 * 1024;

/// Longest wait for an adapter to exit after `disconnect` before it is killed.
const DAP_DISCONNECT_WAIT: Duration = Duration::from_millis(400);
/// Parsed adapter messages queued for the UI before the reader thread waits for it to catch up.
const DAP_QUEUE_CAP: usize = 256;
/// Longest wait for the reader thread to end after the adapter exited.
const DAP_READER_JOIN: Duration = Duration::from_millis(200);
/// Recent adapter log lines kept for `/dap` diagnostics.
const DAP_LOG_LINES: usize = 30;
/// Recent adapter log lines shown by `/dap` help.
const DAP_RECENT_SHOWN: usize = 8;
/// Longest adapter output line echoed into the log, in characters.
const DAP_OUTPUT_CHARS: usize = 140;

impl State {
    fn write_dap_request(&mut self, request: &serde_json::Value) {
        let Some(stdin) = self.code.dap.stdin.as_ref() else {
            return;
        };
        let bytes = encode_message(request);
        if bytes.is_empty() {
            return;
        }
        if let Ok(mut writer) = stdin.lock() {
            if writer.write_all(&bytes).is_err() {
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.dap_write_failed"));
            } else {
                let _ = writer.flush();
            }
        }
    }

    /// End the debug session without blocking the UI thread: `disconnect` is written now, the adapter
    /// gets [`DapState::disconnect_wait`] to exit and is killed after it on a worker thread.
    pub(crate) fn stop_dap(&mut self) {
        let shutdown = self.begin_dap_stop();
        self.code.dap.closing.retain(|worker| !worker.is_finished());
        // A failed spawn (thread limit) falls back to doing the wait here: the adapter must not leak.
        let slot = Arc::new(Mutex::new(Some(shutdown)));
        let worker_slot = Arc::clone(&slot);
        let spawned = std::thread::Builder::new()
            .name("dap-shutdown".into())
            .spawn(crate::i18n::inherit(move || {
                if let Some(shutdown) = worker_slot.lock().ok().and_then(|mut slot| slot.take()) {
                    shutdown.run();
                }
            }));
        match spawned {
            Ok(worker) => self.code.dap.closing.push(worker),
            Err(_) => {
                if let Some(shutdown) = slot.lock().ok().and_then(|mut slot| slot.take()) {
                    shutdown.run();
                }
            }
        }
    }

    /// [`State::stop_dap`] that returns once the adapter is gone: quitting must not orphan it.
    pub(crate) fn stop_dap_and_wait(&mut self) {
        self.begin_dap_stop().run();
        for worker in self.code.dap.closing.drain(..) {
            let _ = worker.join();
        }
    }

    /// Ask the adapter to end the session: send `disconnect`, close its stdin and the event queue.
    /// Adapters that debug a launched program stop the debuggee on disconnect; a bare kill would
    /// leave it running. Returns the part that has to wait for the process.
    fn begin_dap_stop(&mut self) -> AdapterShutdown {
        if let Some(session) = self.code.dap.session.as_mut()
            && let Some(stdin) = self.code.dap.stdin.take()
        {
            let bytes = encode_message(&session.disconnect_request());
            if let Ok(mut writer) = stdin.lock() {
                let _ = writer.write_all(&bytes).and_then(|()| writer.flush());
            }
            // The last handle drops here: EOF on stdin ends adapters that ignore the request.
        }
        self.code.dap.stdin = None;
        // The reader may be parked on a full queue: dropping the receiver releases it.
        self.code.dap.rx = None;
        let shutdown = AdapterShutdown {
            child: self.code.dap.child.take(),
            reader: self.code.dap.reader.take(),
            wait: self.code.dap.disconnect_wait,
        };
        self.code.dap.session = None;
        self.code.dap.launch = None;
        if !self.code.dap.log.is_empty() {
            self.code.dap.log.push("session stopped".into());
            if self.code.dap.log.len() > DAP_LOG_LINES {
                let cut = self.code.dap.log.len() - DAP_LOG_LINES;
                self.code.dap.log.drain(..cut);
            }
        }
        shutdown
    }

    /// Test hook: wait for every background adapter shutdown to finish.
    #[cfg(test)]
    #[cfg(unix)]
    pub(crate) fn join_dap_shutdowns(&mut self) {
        for worker in self.code.dap.closing.drain(..) {
            let _ = worker.join();
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat slash-command dispatch table for debug adapters"
    )]
    pub(super) fn handle_dap_command(&mut self, rest: &str) {
        let rest = rest.trim();
        if rest == "stop" {
            self.stop_dap();
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.dap_stopped"));
            return;
        }
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.is_empty() {
            let mut available = Vec::new();
            for name in ["lldb-dap", "debugpy", "dlv", "codelldb"] {
                if find_program(name).is_some() {
                    available.push(name);
                }
            }
            let adapters = if available.is_empty() {
                crate::i18n::tr("korean.msg.none_found_on_path_install_lldb_dap_debu")
            } else {
                available.join(", ")
            };
            let mut body = crate::i18n::tr_with(
                "korean.msg.dap_adapters_usage_dap_adapter_program_a",
                &[("adapters", &adapters)],
            );
            if !self.code.dap.log.is_empty() {
                body.push_str("\nRecent:\n");
                body.push_str(
                    &self
                        .code
                        .dap
                        .log
                        .iter()
                        .rev()
                        .take(DAP_RECENT_SHOWN)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            self.push_system(body);
            return;
        }
        let adapter = parts[0];
        let Some(program) = parts.get(1) else {
            self.push_system("Usage: /dap <adapter> <program> [args]");
            return;
        };
        let args: Vec<String> = parts[2..].iter().map(|arg| (*arg).to_owned()).collect();
        self.stop_dap();
        self.code.dap.log.clear();
        let mut command = lumen_common::proc::command(adapter);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.dap_spawn_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                self.push_system(crate::i18n::tr_with(
                    "korean.msg.dap_adapter_failed_to_start",
                    &[("adapter", &adapter), ("err", &err)],
                ));
                return;
            }
        };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.dap_stdin_unavailable"));
            return;
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.dap_stdout_unavailable"));
            return;
        };
        let (tx, rx) = mpsc::sync_channel::<serde_json::Value>(DAP_QUEUE_CAP);
        self.code.dap.stdin = Some(Arc::new(Mutex::new(stdin)));
        self.code.dap.child = Some(Arc::new(Mutex::new(child)));
        self.code.dap.rx = Some(rx);
        self.code.dap.session = Some(DapSession::new());
        self.code.dap.launch = Some(((*program).to_owned(), args));
        let reader_thread = std::thread::spawn(crate::i18n::inherit(move || {
            use std::io::BufReader;
            let mut reader = BufReader::new(stdout);
            let mut buffer: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buffer.extend_from_slice(&chunk[..n]);
                        while let Some(message) = try_parse_message(&mut buffer) {
                            if tx.send(message).is_err() {
                                return;
                            }
                        }
                        if buffer.len() > DAP_BUFFER_CAP {
                            buffer.clear();
                        }
                    }
                    Err(_) => break,
                }
            }
        }));
        self.code.dap.reader = Some(reader_thread);
        if let Some(session) = self.code.dap.session.as_mut() {
            let init = session.initialize_request();
            self.code.dap.log.push("→ initialize".into());
            self.write_dap_request(&init);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.josa.dap_starting_program",
            &[
                (
                    "program",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&program)),
                ),
                (
                    "adapter",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&adapter)),
                ),
            ],
        ));
    }

    pub(super) fn poll_dap(&mut self) -> bool {
        let mut changed = false;
        let Some(rx) = self.code.dap.rx.take() else {
            return false;
        };
        let mut outgoing: Vec<serde_json::Value> = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(value) => {
                    changed = true;
                    let kind = value
                        .get("type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let command = value
                        .get("command")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    if kind == "response" {
                        let success = value
                            .get("success")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        self.code.dap.log.push(format!(
                            "← response {command} {}",
                            if success { "ok" } else { "error" }
                        ));
                        if command == "initialize"
                            && success
                            && let Some((program, args)) = self.code.dap.launch.take()
                            && let Some(session) = self.code.dap.session.as_mut()
                        {
                            let request = session.launch_request(&program, &args);
                            outgoing.push(request);
                        }
                    } else if kind == "event" {
                        let event = self
                            .code
                            .dap
                            .session
                            .as_mut()
                            .and_then(|session| session.handle_event(&value));
                        match event {
                            Some(DapEvent::Initialized) => {
                                self.code.dap.log.push("← initialized".into());
                                if let Some(session) = self.code.dap.session.as_mut() {
                                    outgoing.push(session.configuration_done_request());
                                }
                            }
                            Some(DapEvent::Configured) => {
                                self.code.dap.log.push("← configured".into());
                            }
                            Some(DapEvent::Stopped { reason }) => {
                                self.code.dap.log.push(format!("← stopped: {reason}"));
                                self.status = StatusMessage::info(crate::i18n::tr_args(
                                    "state.msg.dap_stopped_reason",
                                    &[(
                                        "reason",
                                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                                    )],
                                ));
                            }
                            Some(DapEvent::Terminated) => {
                                self.code.dap.log.push("← terminated".into());
                                self.status = StatusMessage::info(crate::i18n::tr(
                                    "state.msg.dap_terminated",
                                ));
                                // The debuggee ended: release the adapter the way DAP asks.
                                if let Some(session) = self.code.dap.session.as_mut() {
                                    outgoing.push(session.disconnect_request());
                                }
                            }
                            Some(DapEvent::Output(text)) => {
                                let line = shorten(text.trim(), DAP_OUTPUT_CHARS);
                                if !line.is_empty() {
                                    self.code.dap.log.push(format!("output: {line}"));
                                }
                            }
                            Some(DapEvent::Other(name)) => {
                                self.code.dap.log.push(format!("← {name}"));
                            }
                            None => {}
                        }
                    }
                    if self.code.dap.log.len() > DAP_LOG_LINES {
                        let cut = self.code.dap.log.len() - DAP_LOG_LINES;
                        self.code.dap.log.drain(..cut);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.code.dap.log.push("adapter closed stdout".into());
                    disconnected = true;
                    changed = true;
                    break;
                }
            }
        }
        for request in outgoing {
            if let Some(command) = request.get("command").and_then(serde_json::Value::as_str) {
                self.code.dap.log.push(format!("→ {command}"));
            }
            self.write_dap_request(&request);
        }
        if disconnected {
            // The adapter closed its output: reap it instead of leaving a zombie behind.
            self.stop_dap();
        } else {
            self.code.dap.rx = Some(rx);
        }
        changed
    }
}

/// What is left of a stopped debug session: the adapter process and its reader thread.
struct AdapterShutdown {
    child: Option<Arc<Mutex<std::process::Child>>>,
    reader: Option<std::thread::JoinHandle<()>>,
    wait: Duration,
}

impl AdapterShutdown {
    /// Give the adapter `wait` to exit after `disconnect`, kill it after that, reap it.
    fn run(self) {
        if let Some(child) = self.child
            && let Ok(mut child) = child.lock()
        {
            let deadline = Instant::now() + self.wait;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        if let Some(reader) = self.reader {
            // Ends at EOF once the adapter is gone; never wait longer than a blink for it.
            let _ = lumen_core::jobs::join_within(reader, DAP_READER_JOIN);
        }
    }
}

/// Debug-adapter session: the adapter process, its channels and the launch request.
pub(crate) struct DapState {
    pub(crate) session: Option<DapSession>,
    pub(crate) stdin: Option<Arc<Mutex<std::process::ChildStdin>>>,
    pub(crate) child: Option<Arc<Mutex<std::process::Child>>>,
    pub(crate) rx: Option<mpsc::Receiver<serde_json::Value>>,
    pub(crate) reader: Option<std::thread::JoinHandle<()>>,
    pub(crate) launch: Option<(String, Vec<String>)>,
    pub(crate) log: Vec<String>,
    /// How long `stop_dap` waits for the adapter to exit after `disconnect` (tests widen it).
    pub(crate) disconnect_wait: Duration,
    /// Shutdown workers still waiting for an adapter; joined when the state is dropped.
    pub(crate) closing: Vec<std::thread::JoinHandle<()>>,
}

impl Default for DapState {
    fn default() -> Self {
        Self {
            session: None,
            stdin: None,
            child: None,
            rx: None,
            reader: None,
            launch: None,
            log: Vec::new(),
            disconnect_wait: DAP_DISCONNECT_WAIT,
            closing: Vec::new(),
        }
    }
}
