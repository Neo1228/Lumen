//! A Debug Adapter Protocol client: an adapter process, requests matched to responses, and the
//! events it sends. Everything is asynchronous: [`Client::poll`] is called from the UI tick.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use lumen_core::jobs::join_within;
use lumen_core::proc;
use serde_json::{Value, json};

use crate::dap::{encode_message, try_parse_message};

const MAX_PENDING: usize = 128;
const READER_JOIN: Duration = Duration::from_millis(200);
/// How long a TCP adapter has to start listening.
const CONNECT_WITHIN: Duration = Duration::from_secs(15);
/// Poll interval while waiting for a TCP adapter to accept connections.
const CONNECT_POLL: Duration = Duration::from_millis(25);
/// Socket write timeout for a TCP adapter connection.
const TCP_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Tail of adapter stderr kept for its exit reason, in bytes.
const STDERR_TAIL_BYTES: usize = 4096;
/// How long to wait for the stderr reader to flush after exit.
const STDERR_JOIN: Duration = Duration::from_millis(80);
/// Messages buffered in each direction between the client and its adapter threads.
const MESSAGE_QUEUE: usize = 256;
/// Read slice on a TCP adapter so a closing client is noticed without waiting for data.
const TCP_READ_SLICE: Duration = Duration::from_millis(100);

#[cfg(test)]
static LEAKED_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
fn record_leaked_thread() {
    LEAKED_THREADS.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
pub(super) fn leaked_threads() -> usize {
    LEAKED_THREADS.load(Ordering::SeqCst)
}

/// What [`Client::poll`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The answer to a request made with [`Client::request`].
    Response {
        command: String,
        token: u64,
        success: bool,
        body: Value,
        message: String,
    },
    Event {
        name: String,
        body: Value,
    },
    /// A request the adapter sends to the client (`runInTerminal`, `startDebugging`); answer it
    /// with [`Client::respond`].
    Reverse {
        seq: i64,
        command: String,
        arguments: Value,
    },
    /// The adapter process ended (reported once).
    Exited(String),
}

/// How to start an adapter and what its `launch` request carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterSpec {
    pub name: &'static str,
    /// Executable plus arguments to start the adapter. An argument `{port}` makes the adapter
    /// a TCP server (the client picks a free port and connects); otherwise it speaks on stdio.
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub install: &'static str,
    /// `type` values of `launch.json` configurations this adapter serves.
    pub types: &'static [&'static str],
    /// File extensions (lowercase, no dot) of the languages this adapter debugs.
    pub extensions: &'static [&'static str],
}

impl AdapterSpec {
    /// Whether the adapter is reached over TCP.
    #[must_use]
    pub fn is_tcp(&self) -> bool {
        self.args.iter().any(|a| a.contains(PORT_PLACEHOLDER))
    }
}

/// Stands for the TCP port in [`AdapterSpec::args`].
pub const PORT_PLACEHOLDER: &str = "{port}";

/// Adapters the editor knows how to start.
pub const ADAPTERS: &[AdapterSpec] = &[
    AdapterSpec {
        name: "lldb-dap",
        command: "lldb-dap",
        args: &[],
        install: "install LLVM (lldb-dap)",
        types: &["lldb-dap", "lldb", "cppdbg"],
        extensions: &["rs", "c", "cc", "cpp", "cxx", "m", "mm", "swift", "zig"],
    },
    AdapterSpec {
        name: "codelldb",
        command: "codelldb",
        args: &["--port", PORT_PLACEHOLDER],
        install: "install the CodeLLDB adapter",
        types: &["codelldb"],
        extensions: &[],
    },
    AdapterSpec {
        name: "debugpy",
        command: "python3",
        args: &["-m", "debugpy.adapter", "--port", PORT_PLACEHOLDER],
        install: "pip install debugpy",
        types: &["python", "debugpy"],
        extensions: &["py", "pyw"],
    },
    AdapterSpec {
        name: "dlv",
        command: "dlv",
        args: &["dap", "--listen=127.0.0.1:{port}"],
        install: "go install github.com/go-delve/delve/cmd/dlv@latest",
        types: &["go", "dlv", "delve"],
        extensions: &["go"],
    },
    AdapterSpec {
        name: "node",
        command: "js-debug-adapter",
        args: &[PORT_PLACEHOLDER],
        install: "npm install -g @vscode/js-debug (js-debug-adapter)",
        types: &["node", "pwa-node", "node-terminal", "chrome", "pwa-chrome"],
        extensions: &["js", "mjs", "cjs", "ts", "tsx", "jsx"],
    },
];

/// The adapter serving a `launch.json` `type`.
#[must_use]
pub fn adapter_for_type(kind: &str) -> Option<&'static AdapterSpec> {
    let kind = kind.to_ascii_lowercase();
    ADAPTERS
        .iter()
        .find(|a| a.name == kind || a.types.contains(&kind.as_str()))
}

/// The adapter for a source file's extension.
#[must_use]
pub fn adapter_for_extension(path: &Path) -> Option<&'static AdapterSpec> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    ADAPTERS
        .iter()
        .find(|a| a.extensions.contains(&ext.as_str()))
}

/// The `launch` arguments for `adapter`.
pub fn launch_arguments(adapter: &str, program: &str, args: &[String], cwd: &Path) -> Value {
    let cwd = cwd.to_string_lossy();
    match adapter {
        "codelldb" => {
            json!({"type": "lldb", "request": "launch", "program": program, "args": args, "cwd": cwd})
        }
        "debugpy" => {
            json!({"type": "python", "request": "launch", "program": program, "args": args, "cwd": cwd, "console": "internalConsole", "justMyCode": false})
        }
        "dlv" => {
            let mode = if Path::new(program).extension().is_some_and(|e| e == "go") {
                "debug"
            } else {
                "exec"
            };
            json!({"mode": mode, "program": program, "args": args, "cwd": cwd})
        }
        "node" => {
            json!({"type": "pwa-node", "request": "launch", "program": program, "args": args, "cwd": cwd})
        }
        _ => json!({"program": program, "args": args, "cwd": cwd, "stopOnEntry": false}),
    }
}

/// The `attach` arguments for `adapter`. `target` is a process id, `host:port` (a running
/// debug server) or, for adapters that can find a process by name, a program name.
pub fn attach_arguments(adapter: &str, target: &str, cwd: &Path) -> Value {
    let cwd = cwd.to_string_lossy();
    let pid = target.parse::<i64>().ok();
    let remote = target.rsplit_once(':').and_then(|(host, port)| {
        let port = port.parse::<u16>().ok()?;
        Some((if host.is_empty() { "127.0.0.1" } else { host }, port))
    });
    match (adapter, pid, remote) {
        ("debugpy", _, Some((host, port))) => {
            json!({"type": "python", "request": "attach", "connect": {"host": host, "port": port}, "justMyCode": false})
        }
        ("debugpy", Some(pid), _) => {
            json!({"type": "python", "request": "attach", "processId": pid, "justMyCode": false})
        }
        ("dlv", _, Some((host, port))) => {
            json!({"mode": "remote", "request": "attach", "host": host, "port": port, "cwd": cwd})
        }
        ("dlv", Some(pid), _) => {
            json!({"mode": "local", "request": "attach", "processId": pid, "cwd": cwd})
        }
        ("node", _, Some((host, port))) => {
            json!({"type": "pwa-node", "request": "attach", "address": host, "port": port, "cwd": cwd})
        }
        ("node", Some(pid), _) => {
            json!({"type": "pwa-node", "request": "attach", "processId": pid, "cwd": cwd})
        }
        (_, _, Some((host, port))) => {
            json!({"request": "attach", "attachCommands": [format!("gdb-remote {host}:{port}")], "cwd": cwd})
        }
        (_, Some(pid), _) => json!({"request": "attach", "pid": pid, "cwd": cwd}),
        _ => json!({"request": "attach", "program": target, "waitFor": true, "cwd": cwd}),
    }
}

#[derive(Debug)]
struct Pending {
    command: String,
    token: u64,
}

#[derive(Debug)]
pub struct Client {
    /// The adapter process, when this client started it (a connected DAP server has none).
    child: Option<Child>,
    writer: Option<SyncSender<Vec<u8>>>,
    rx: Receiver<Value>,
    /// Set on shutdown so the connect/read threads leave without waiting for their timeouts.
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    seq: i64,
    pending: HashMap<i64, Pending>,
    dead: Option<String>,
    exit_reported: bool,
    /// What the adapter wrote to stderr, the last few KiB (an adapter that fails to start
    /// explains itself there, such as a missing Python module).
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl Client {
    /// Spin a thread that keeps the adapter's stderr tail for its exit reason.
    fn collect_stderr(pipe: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, JoinHandle<()>) {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&buf);
        let handle = thread::spawn(move || {
            let mut pipe = pipe;
            let mut chunk = [0u8; STDERR_TAIL_BYTES];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Ok(mut tail) = sink.lock() {
                            tail.extend_from_slice(&chunk[..n]);
                            let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
                            tail.drain(..excess);
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
        (buf, handle)
    }

    /// The last non-empty stderr line, once the reader had a moment to flush it.
    fn stderr_tail(&mut self) -> String {
        if let Some(handle) = self.stderr_thread.take() {
            let _ = join_within(handle, STDERR_JOIN);
        }
        let Ok(bytes) = self.stderr.lock() else {
            return String::new();
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        text.lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned)
            .unwrap_or_default()
    }
}

/// Report `__eof` (plus `__connect` for a failed connect) unless shutdown already began.
fn report_eof(tx: &SyncSender<Value>, stop: &AtomicBool, connect_failed: bool) {
    let message = if connect_failed {
        json!({"__eof": true, "__connect": true})
    } else {
        json!({"__eof": true})
    };
    if stop.load(Ordering::Relaxed) {
        let _ = tx.try_send(message);
    } else {
        let _ = tx.send(message);
    }
}

/// Read framed messages from `source` into `tx` until it closes, the client stops, or the queue
/// is closed, then report the end. A read timeout only continues the loop: TCP readers use a
/// short slice so they can observe `stop` without waiting for the adapter to send.
fn read_loop(mut source: impl Read, tx: &SyncSender<Value>, stop: &AtomicBool) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; crate::READ_CHUNK_BYTES];
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let before = buffer.len();
                    match try_parse_message(&mut buffer) {
                        Some(value) => {
                            if tx.send(value).is_err() {
                                return;
                            }
                        }
                        None if buffer.len() == before => break,
                        None => {}
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) => {}
            Err(_) => break,
        }
    }
    report_eof(tx, stop, false);
}

/// Write queued messages to `sink` until the queue closes or the sink fails.
fn write_loop(mut sink: impl Write, queue: &Receiver<Vec<u8>>) {
    for bytes in queue {
        if sink.write_all(&bytes).and_then(|()| sink.flush()).is_err() {
            break;
        }
    }
}

/// A free local port (bound and released; a race with another process is possible but rare).
fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

impl Client {
    /// Start an adapter that speaks on stdio.
    pub fn spawn(command: &Path, args: &[String], cwd: &Path) -> Result<Self, String> {
        Self::spawn_inner(command, args, cwd, false).map(|(client, _)| client)
    }

    /// Start `command` as a TCP server (every `{port}` in `args` becomes a free port) and
    /// connect to it from a worker thread, so the UI thread never waits for the adapter.
    pub fn spawn_tcp(command: &Path, args: &[String], cwd: &Path) -> Result<Self, String> {
        Self::spawn_inner(command, args, cwd, true).map(|(client, _)| client)
    }

    /// Like [`Self::spawn_tcp`], also returning the port the adapter listens on.
    pub fn spawn_tcp_with_port(
        command: &Path,
        args: &[String],
        cwd: &Path,
    ) -> Result<(Self, u16), String> {
        let (client, port) = Self::spawn_inner(command, args, cwd, true)?;
        let port = port.ok_or_else(|| "the adapter was not started on a TCP port".to_owned())?;
        Ok((client, port))
    }

    /// Connect to a DAP server another process is already serving (a `debugpy --listen`
    /// target, or a second session of a TCP debug adapter). Connection retries happen off
    /// the UI thread, as with [`Self::spawn_tcp`].
    pub fn connect_tcp(host: &str, port: u16) -> Result<Self, String> {
        let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(MESSAGE_QUEUE);
        let (tx, rx) = mpsc::sync_channel::<Value>(MESSAGE_QUEUE);
        let (stream_tx, stream_rx) = mpsc::sync_channel::<TcpStream>(1);
        let writer = thread::spawn(move || {
            if let Ok(stream) = stream_rx.recv() {
                let _ = stream.set_write_timeout(Some(TCP_WRITE_TIMEOUT));
                write_loop(stream, &out_rx);
            }
        });
        let stop = Arc::new(AtomicBool::new(false));
        let reader_stop = Arc::clone(&stop);
        let target = host.to_owned();
        let reader = thread::spawn(move || {
            let deadline = std::time::Instant::now() + CONNECT_WITHIN;
            let stream = loop {
                if reader_stop.load(Ordering::Relaxed) {
                    return;
                }
                match TcpStream::connect((target.as_str(), port)) {
                    Ok(stream) => break Some(stream),
                    Err(_) if std::time::Instant::now() < deadline => {
                        thread::sleep(CONNECT_POLL);
                    }
                    Err(_) => break None,
                }
            };
            let Some(stream) = stream else {
                report_eof(&tx, &reader_stop, true);
                return;
            };
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(TCP_READ_SLICE));
            match stream.try_clone() {
                Ok(writer_half) => {
                    if stream_tx.send(writer_half).is_err() {
                        return;
                    }
                    read_loop(stream, &tx, &reader_stop);
                }
                Err(_) => report_eof(&tx, &reader_stop, false),
            }
        });
        Ok(Self {
            child: None,
            writer: Some(out_tx),
            rx,
            stop,
            threads: vec![writer, reader],
            seq: 0,
            pending: HashMap::new(),
            dead: None,
            exit_reported: false,
            stderr: Arc::new(Mutex::new(Vec::new())),
            stderr_thread: None,
        })
    }

    fn spawn_inner(
        command: &Path,
        args: &[String],
        cwd: &Path,
        tcp: bool,
    ) -> Result<(Self, Option<u16>), String> {
        let name = command.file_name().map_or_else(
            || command.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let port = if tcp {
            Some(free_port().map_err(|err| format!("no free port for `{name}`: {err}"))?)
        } else {
            None
        };
        let mut adapter = Command::new(command);
        adapter
            .args(args.iter().map(|arg| match port {
                Some(port) => arg.replace(PORT_PLACEHOLDER, &port.to_string()),
                None => arg.clone(),
            }))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(if tcp { Stdio::null() } else { Stdio::piped() })
            .stderr(Stdio::piped());
        let mut child = proc::spawn_group(&mut adapter)
            .map_err(|err| format!("failed to start debug adapter `{name}`: {err}"))?;
        let (stderr, stderr_thread) = match child.stderr.take() {
            Some(pipe) => {
                let (buf, handle) = Self::collect_stderr(pipe);
                (buf, Some(handle))
            }
            None => (Arc::new(Mutex::new(Vec::new())), None),
        };
        let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(MESSAGE_QUEUE);
        let (tx, rx) = mpsc::sync_channel::<Value>(MESSAGE_QUEUE);
        let stop = Arc::new(AtomicBool::new(false));
        let threads = if let Some(port) = port {
            drop(child.stdin.take());
            let (stream_tx, stream_rx) = mpsc::sync_channel::<TcpStream>(1);
            let writer = thread::spawn(move || {
                if let Ok(stream) = stream_rx.recv() {
                    let _ = stream.set_write_timeout(Some(TCP_WRITE_TIMEOUT));
                    write_loop(stream, &out_rx);
                }
            });
            let reader_stop = Arc::clone(&stop);
            let reader = thread::spawn(move || {
                let deadline = std::time::Instant::now() + CONNECT_WITHIN;
                let stream = loop {
                    if reader_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match TcpStream::connect(("127.0.0.1", port)) {
                        Ok(stream) => break Some(stream),
                        Err(_) if std::time::Instant::now() < deadline => {
                            thread::sleep(CONNECT_POLL);
                        }
                        Err(_) => break None,
                    }
                };
                let Some(stream) = stream else {
                    report_eof(&tx, &reader_stop, true);
                    return;
                };
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(TCP_READ_SLICE));
                match stream.try_clone() {
                    Ok(writer_half) => {
                        if stream_tx.send(writer_half).is_err() {
                            return;
                        }
                        read_loop(stream, &tx, &reader_stop);
                    }
                    Err(_) => report_eof(&tx, &reader_stop, false),
                }
            });
            vec![writer, reader]
        } else {
            let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("debug adapter `{name}` has no stdio pipes"));
            };
            let writer = thread::spawn(move || write_loop(stdin, &out_rx));
            let reader_stop = Arc::clone(&stop);
            let reader = thread::spawn(move || read_loop(stdout, &tx, &reader_stop));
            vec![writer, reader]
        };
        Ok((
            Self {
                child: Some(child),
                writer: Some(out_tx),
                rx,
                stop,
                threads,
                seq: 0,
                pending: HashMap::new(),
                dead: None,
                exit_reported: false,
                stderr,
                stderr_thread,
            },
            port,
        ))
    }

    pub fn is_dead(&self) -> bool {
        self.dead.is_some()
    }

    fn send(&mut self, value: &Value) {
        let bytes = encode_message(value);
        let reason = match self.writer.as_ref() {
            Some(tx) => match tx.try_send(bytes) {
                Ok(()) => None,
                Err(TrySendError::Full(_)) => {
                    Some("the debug adapter stopped reading input".to_owned())
                }
                Err(TrySendError::Disconnected(_)) => {
                    Some("the debug adapter closed its input".to_owned())
                }
            },
            None => Some("the debug adapter closed its input".to_owned()),
        };
        if self.dead.is_none()
            && let Some(reason) = reason
        {
            self.dead = Some(reason);
        }
    }

    /// Send a request; the answer comes back from [`Self::poll`] with `token`.
    pub fn request(&mut self, command: &str, arguments: Value, token: u64) -> Option<i64> {
        if self.dead.is_some() {
            return None;
        }
        self.seq += 1;
        let id = self.seq;
        if self.pending.len() >= MAX_PENDING {
            self.pending.clear();
        }
        self.pending.insert(
            id,
            Pending {
                command: command.to_owned(),
                token,
            },
        );
        // `json!` serializes an interpolated variable by reference (a deep copy); assign it instead.
        let mut message = json!({"seq": id, "type": "request", "command": command});
        message["arguments"] = arguments;
        self.send(&message);
        Some(id)
    }

    pub fn poll(&mut self) -> Vec<Message> {
        let mut out = Vec::new();
        while let Ok(value) = self.rx.try_recv() {
            self.handle(value, &mut out);
        }
        if self.dead.is_none()
            && let Some(child) = self.child.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            while let Ok(value) = self.rx.try_recv() {
                self.handle(value, &mut out);
            }
            let tail = self.stderr_tail();
            let mut reason = format!("the debug adapter exited ({status})");
            if !tail.is_empty() {
                reason = format!("{reason}: {tail}");
            }
            self.dead = Some(reason);
        }
        if let Some(reason) = &self.dead
            && !self.exit_reported
        {
            self.exit_reported = true;
            self.pending.clear();
            out.push(Message::Exited(reason.clone()));
        }
        out
    }

    fn handle(&mut self, value: Value, out: &mut Vec<Message>) {
        if value.get("__eof").is_some() {
            if self.dead.is_none() {
                let base = if value.get("__connect").is_some() {
                    "could not connect to the debug adapter"
                } else {
                    "the debug adapter closed its output"
                };
                let tail = self.stderr_tail();
                self.dead = Some(if tail.is_empty() {
                    base.to_owned()
                } else {
                    format!("{base}: {tail}")
                });
            }
            return;
        }
        match value.get("type").and_then(Value::as_str) {
            Some("response") => {
                let Some(pending) = value
                    .get("request_seq")
                    .and_then(Value::as_i64)
                    .and_then(|id| self.pending.remove(&id))
                else {
                    return;
                };
                out.push(Message::Response {
                    command: pending.command,
                    token: pending.token,
                    success: value
                        .get("success")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    body: value.get("body").cloned().unwrap_or(Value::Null),
                    message: value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                });
            }
            Some("event") => out.push(Message::Event {
                name: value
                    .get("event")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                body: value.get("body").cloned().unwrap_or(Value::Null),
            }),
            Some("request") => out.push(Message::Reverse {
                seq: value.get("seq").and_then(Value::as_i64).unwrap_or(0),
                command: value
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                arguments: value.get("arguments").cloned().unwrap_or(Value::Null),
            }),
            _ => {}
        }
    }

    /// Stop the process (after `disconnect` was sent, a moment to leave first). Off the UI thread.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.writer = None;
        if let Some(child) = self.child.as_mut() {
            let _ = proc::wait_bounded(child, Duration::from_millis(300));
            proc::kill_tree(child);
            let _ = child.wait();
        }
        // Free any slot the reader was parked on so it observes `stop` and ends.
        while self.rx.try_recv().is_ok() {}
        for handle in self.threads.drain(..) {
            if join_within(handle, READER_JOIN).is_none() {
                #[cfg(test)]
                record_leaked_thread();
            }
        }
        if let Some(handle) = self.stderr_thread.take()
            && join_within(handle, READER_JOIN).is_none()
        {
            #[cfg(test)]
            record_leaked_thread();
        }
        self.dead.get_or_insert_with(|| "stopped".into());
    }

    /// Answer a request of the adapter (a [`Message::Reverse`]).
    pub fn respond(&mut self, seq: i64, command: &str, result: Result<Value, String>) {
        let mut message =
            json!({"seq": 0, "type": "response", "request_seq": seq, "command": command});
        match result {
            Ok(body) => {
                message["success"] = Value::Bool(true);
                message["body"] = body;
            }
            Err(reason) => {
                message["success"] = Value::Bool(false);
                message["message"] = Value::String(reason);
            }
        }
        self.send(&message);
    }

    /// Send `disconnect` now; `terminate` ends the debuggee too (an attached process is
    /// normally left running).
    pub fn disconnect(&mut self, terminate: bool) {
        self.request("disconnect", json!({"terminateDebuggee": terminate}), 0);
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.shutdown();
        }
    }
}

/// Path of a stub adapter binary is the tests' business; this keeps `PathBuf` used for callers.
pub fn resolve(
    command: &str,
    path_var: &str,
    extra: &[PathBuf],
    workspace: &Path,
) -> Option<PathBuf> {
    crate::lsp::servers::find_executable(command, path_var, extra, workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client starts the adapter, matches its response and reports its first event.
    #[test]
    fn a_spawned_adapter_answers_the_initialize_request() {
        let stub = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dap/stub_adapter.py");
        let dir = lumen_core::testutil::temp_dir("dap-client");
        let log = dir.join("adapter.log");
        let mut c = Client::spawn(
            Path::new("python3"),
            &[stub.to_owned(), log.display().to_string()],
            Path::new("/tmp"),
        )
        .expect("spawn");
        c.request(
            "initialize",
            json!({"clientID":"lumen","adapterID":"stub"}),
            1,
        );
        let start = std::time::Instant::now();
        let mut got = Vec::new();
        while start.elapsed() < Duration::from_secs(3) {
            got.extend(c.poll());
            if !got.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!got.is_empty());
    }

    /// An adapter that exits before answering reports its stderr (a missing Python module, for
    /// one), not just "closed its output".
    #[test]
    fn an_adapter_that_fails_reports_its_stderr() {
        let args = vec![
            "-c".to_owned(),
            "echo 'No module named debugpy' >&2; exit 3".to_owned(),
        ];
        let mut c = Client::spawn(Path::new("sh"), &args, Path::new("/tmp")).expect("spawn");
        let start = std::time::Instant::now();
        let mut reason = None;
        while start.elapsed() < Duration::from_secs(3) && reason.is_none() {
            for message in c.poll() {
                if let Message::Exited(text) = message {
                    reason = Some(text);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        let reason = reason.expect("the adapter exits");
        assert!(reason.contains("No module named debugpy"), "{reason}");
    }

    struct FirstChunkThenEof {
        chunk: Option<Vec<u8>>,
        eof_seen: mpsc::Sender<()>,
    }

    impl Read for FirstChunkThenEof {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if let Some(chunk) = self.chunk.take() {
                let count = chunk.len().min(buf.len());
                buf[..count].copy_from_slice(&chunk[..count]);
                return Ok(count);
            }
            let _ = self.eof_seen.send(());
            Ok(0)
        }
    }

    /// A reader producing faster than `poll` drains must park on the bounded queue instead of
    /// growing memory, and only reach EOF after the queue has room.
    #[test]
    fn the_reader_queue_is_bounded_and_parks_until_drained() {
        let (tx, rx) = mpsc::sync_channel::<Value>(2);
        let (eof_tx, eof_rx) = mpsc::channel();
        let mut chunk = Vec::new();
        for n in 0..8 {
            chunk.extend_from_slice(&encode_message(
                &json!({"type": "event", "event": format!("e{n}")}),
            ));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let reader_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let source = FirstChunkThenEof {
                chunk: Some(chunk),
                eof_seen: eof_tx,
            };
            read_loop(source, &tx, &reader_stop);
        });
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(
            eof_rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "two queued messages must be all the reader can park before EOF"
        );
        let mut seen = 2;
        while seen < 8 {
            assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
            seen += 1;
        }
        assert!(eof_rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(handle.join().is_ok());
    }

    #[test]
    fn dropping_a_tcp_client_closes_the_socket_and_leaves_no_blocked_reader() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let (accepted_tx, accepted_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = accepted_tx.send(());
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 16];
            stream.read(&mut buf)
        });
        let client = Client::connect_tcp("127.0.0.1", port).expect("client");
        assert!(accepted_rx.recv_timeout(Duration::from_secs(2)).is_ok());
        let start = std::time::Instant::now();
        drop(client);
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "shutdown must not wait out the adapter read timeout"
        );
        let read = server.join().expect("server thread");
        assert_eq!(
            read.as_ref().ok(),
            Some(&0),
            "the adapter sees the socket close: {read:?}"
        );
    }

    #[test]
    fn dropping_a_tcp_client_before_connect_stops_the_retry_loop() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let client = Client::connect_tcp("127.0.0.1", port).expect("client");
        drop(client);
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("rebind port");
        listener.set_nonblocking(true).expect("nonblocking");
        let deadline = std::time::Instant::now() + Duration::from_millis(300);
        let mut connected = false;
        while std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok(_) => {
                    connected = true;
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        assert!(!connected, "a dropped client must not connect later");
    }

    #[test]
    fn many_spawned_adapters_shutdown_without_leaking_threads_or_children() {
        let baseline = leaked_threads();
        let pids: Vec<u32> = thread::scope(|scope| {
            let mut workers = Vec::new();
            for _ in 0..10 {
                workers.push(scope.spawn(|| {
                    let mut pids = Vec::new();
                    for _ in 0..10 {
                        let mut client = Client::spawn(
                            Path::new("/bin/sh"),
                            &["-c".to_owned(), ":".to_owned()],
                            Path::new("/tmp"),
                        )
                        .expect("spawn");
                        pids.push(client.child.as_ref().map(|child| child.id()).unwrap_or(0));
                        client.shutdown();
                    }
                    pids
                }));
            }
            let mut all = Vec::new();
            for worker in workers {
                all.extend(worker.join().unwrap_or_default());
            }
            all
        });
        for pid in pids.into_iter().filter(|pid| *pid != 0) {
            let alive = Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            assert!(!alive, "adapter {pid} survived shutdown");
        }
        assert_eq!(leaked_threads(), baseline, "adapter helper threads leaked");
    }

    #[test]
    fn an_adapter_killed_mid_request_reports_exit_and_joins_its_threads() {
        let baseline = leaked_threads();
        let mut client = Client::spawn(
            Path::new("/bin/sh"),
            &["-c".to_owned(), "sleep 600".to_owned()],
            Path::new("/tmp"),
        )
        .expect("spawn");
        let pid = client.child.as_ref().map(|child| child.id()).unwrap_or(0);
        assert!(client.request("initialize", json!({}), 1).is_some());
        if let Some(child) = client.child.as_mut() {
            let _ = child.kill();
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut exited = false;
        while std::time::Instant::now() < deadline && !exited {
            for message in client.poll() {
                if let Message::Exited(_) = message {
                    exited = true;
                }
            }
            if !exited {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(exited, "killed adapter did not report exit");
        client.shutdown();
        assert_eq!(leaked_threads(), baseline);
        assert!(
            client.pending.is_empty(),
            "pending requests kept after exit"
        );
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        assert!(!alive, "killed adapter {pid} was not reaped");
    }

    #[test]
    fn a_huge_stderr_line_is_bounded_to_the_tail() {
        let chunks = "a".repeat(64 * 1024);
        let script = format!("printf '{chunks}'; exit 3");
        let mut client = Client::spawn(
            Path::new("/bin/sh"),
            &["-c".to_owned(), script],
            Path::new("/tmp"),
        )
        .expect("spawn");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut reason = None;
        while std::time::Instant::now() < deadline && reason.is_none() {
            for message in client.poll() {
                if let Message::Exited(text) = message {
                    reason = Some(text);
                }
            }
            if reason.is_none() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        let reason = reason.expect("adapter exits");
        assert!(
            reason.len() < STDERR_TAIL_BYTES + 256,
            "reason length {}",
            reason.len()
        );
        client.shutdown();
    }
}
