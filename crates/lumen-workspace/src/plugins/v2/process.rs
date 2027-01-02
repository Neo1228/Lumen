//! One running `command` plugin: a child process speaking newline-delimited JSON-RPC over stdio.
//!
//! The host reads the child's stdout on a thread. Responses wake the waiting caller; requests from
//! the plugin are answered on short-lived worker threads through [`HostContext::dispatch`], so one
//! slow call never stalls the reader. stderr is drained into a bounded log ring (and a log file).
//!
//! The host API gates what the plugin can ask *Lumen* to do. Where the system offers one, the
//! child is also confined by an operating-system sandbox built from the granted capabilities
//! (see `sandbox`); the consent dialog states which case applies.

use super::fault::{End, Fault, Silence};
use super::host::HostContext;
use super::rpc::{self, Incoming, MAX_LINE_BYTES, RpcError};
use lumen_core::proc::kill_tree;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_WORKERS: usize = 8;
const LOG_LINES: usize = 200;
/// How much of its stderr is kept, and of one line of it.
/// How long a killed plugin's pipes are read to their end.
pub(super) const LAST_WORDS: Duration = Duration::from_millis(300);
const MAX_STDERR: usize = 8 * 1024 * 1024;
const MAX_STDERR_LINE: usize = 64 * 1024;
const LOG_LINE_CHARS: usize = 1000;
pub const INIT_TIMEOUT: Duration = Duration::from_secs(10);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a plugin may take to answer `shutdown`.
pub(super) const STOP_TIMEOUT: Duration = Duration::from_millis(500);
/// How long a plugin may leave its input pipe full before it is closed.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// How often a waiting request looks whether it was cancelled.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// Variables a plugin process inherits.
const PASS_ENV: [&str; 6] = ["PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "SystemRoot"];

/// What to run.
#[derive(Clone, Debug)]
pub struct SpawnSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub data_dir: PathBuf,
    /// How long the plugin may take to answer `initialize`.
    pub init_timeout: Duration,
    /// Confine the child with the operating system's sandbox when one exists.
    pub sandbox: super::sandbox::SandboxMode,
}

impl SpawnSpec {
    /// Why the plugin did not get as far as `initialize`: what was started, the last it wrote to
    /// stderr and where the rest is.
    fn why_not(&self, error: &str, logs: &[String], log_file: &Path) -> String {
        let program = self
            .program
            .strip_prefix(&self.cwd)
            .unwrap_or(&self.program);
        let program = program.display();
        let words = logs
            .iter()
            .rev()
            .filter_map(|line| line.strip_prefix("stderr: "));
        let last = words.map(str::trim).find(|line| !line.is_empty());
        let mut why =
            format!("the plugin did not initialize: {error}. It was started as `{program}`");
        if let Some(last) = last {
            let last: String = last.chars().take(300).collect();
            why.push_str(&format!(", and its last error output is: {last}"));
        }
        // The launcher of the sandbox spoke, not the plugin.
        let launcher = ["sandbox-exec:", "bwrap:", "unshare:"];
        let launcher = last.is_some_and(|last| launcher.iter().any(|name| last.starts_with(name)));
        if launcher && self.program.components().count() == 1 {
            let path = lumen_common::proc::login_env::var_os("PATH").unwrap_or_default();
            let first = lumen_common::proc::find_on_path(&self.program.to_string_lossy(), &path);
            why.push_str(&match first {
                Some(first) => format!(
                    ". The first `{program}` on PATH is {}, which could not run in the sandbox. \
                     Start the one of the system by its absolute path, from a program in the \
                     plugin's own folder (`#!/bin/sh` and `exec /usr/bin/{program} ...`)",
                    first.display()
                ),
                None => format!(". There is no `{program}` on PATH"),
            });
        }
        why.push_str(&format!(". Its log is {}", log_file.display()));
        why
    }
}

/// Who waits for which answer. What the host says in place of one has its reason with it.
type Pending = Arc<Mutex<BTreeMap<u64, Sender<Result<Value, (Silence, RpcError)>>>>>;

/// The plugin's stdin, owned by one thread: a pipe write has no deadline of its own, so callers
/// wait for that thread with one.
#[derive(Clone, Debug)]
pub(super) struct Writer(Sender<(String, SyncSender<std::io::Result<()>>)>);

impl Writer {
    pub(super) fn start(mut sink: impl std::io::Write + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<(String, SyncSender<std::io::Result<()>>)>();
        std::thread::spawn(move || {
            for (mut line, done) in rx {
                line.push('\n');
                let result = sink.write_all(line.as_bytes()).and_then(|()| sink.flush());
                let _ = done.send(result);
            }
        });
        Self(tx)
    }

    pub(super) fn write(&self, line: &str, timeout: Duration) -> std::io::Result<()> {
        let (done, wait) = mpsc::sync_channel(1);
        self.0
            .send((line.to_owned(), done))
            .map_err(|_closed| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        wait.recv_timeout(timeout)
            .map_err(|_elapsed| std::io::Error::from(std::io::ErrorKind::TimedOut))?
    }
}

/// Why a plugin did not start.
#[derive(Debug)]
pub(super) struct NotStarted {
    pub(super) why: String,
    pub(super) fault: Fault,
}

impl NotStarted {
    pub(super) fn no_program(why: String) -> Self {
        let fault = Fault::NoProgram;
        Self { why, fault }
    }

    fn unknown(why: String) -> Self {
        let fault = Fault::Unknown;
        Self { why, fault }
    }
}

#[derive(Debug)]
pub struct PluginProcess {
    child: Mutex<Child>,
    stdin: Writer,
    pending: Pending,
    next_id: AtomicU64,
    logs: Arc<Mutex<VecDeque<String>>>,
    alive: Arc<AtomicBool>,
    /// Lumen ended the process while it ran.
    ended_here: AtomicBool,
    /// The pipe readers that still run; each writes the log file.
    readers: Arc<AtomicUsize>,
    /// [`Self::kill`] has reaped the child and waited for the readers.
    gone: AtomicBool,
}

fn push_log(logs: &Mutex<VecDeque<String>>, file: Option<&PathBuf>, line: &str) {
    let clean: String = line
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(LOG_LINE_CHARS)
        .collect();
    if let Some(path) = file {
        append_log_file(path, &clean);
    }
    let mut ring = logs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if ring.len() >= LOG_LINES {
        ring.pop_front();
    }
    ring.push_back(clean);
}

const MAX_LOG_FILE: u64 = 256 * 1024;

fn append_log_file(path: &PathBuf, line: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_LOG_FILE) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    if let Ok(mut file) = options.open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// `<data>/plugins/logs/<id>.log`
pub fn log_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir
        .join("plugins")
        .join("logs")
        .join(format!("{id}.log"))
}

impl PluginProcess {
    /// Start the child, wait for its `initialize` answer (at most [`INIT_TIMEOUT`]).
    pub fn start(spec: &SpawnSpec, ctx: Arc<HostContext>) -> Result<Self, String> {
        Self::start_unless(spec, ctx, &AtomicBool::new(false)).map_err(|failed| failed.why)
    }

    /// [`Self::start`], given up at once when `cancel` is set.
    pub(super) fn start_unless(
        spec: &SpawnSpec,
        ctx: Arc<HostContext>,
        cancel: &AtomicBool,
    ) -> Result<Self, NotStarted> {
        ctx.store.prepare().map_err(NotStarted::unknown)?;
        let plan = super::sandbox::plan_for(
            &ctx.granted,
            &ctx.dir(),
            ctx.store.dir(),
            ctx.workspace.as_deref(),
        );
        let (program, args) = super::sandbox::wrap(spec.sandbox, &plan, &spec.program, &spec.args)
            .map_err(NotStarted::unknown)?;
        let mut command = lumen_common::proc::command(program);
        command
            .args(args)
            .current_dir(&spec.cwd)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in PASS_ENV {
            if let Some(value) = lumen_common::proc::login_env::var_os(name) {
                command.env(name, value);
            }
        }
        for (key, value) in &spec.env {
            command.env(key, value);
        }
        if ctx.dir() != ctx.plugin_dir {
            // A cache beside the source would change the checked copy. Node.js and Ruby keep none
            // there by themselves.
            command.env("PYTHONDONTWRITEBYTECODE", "1");
        }
        command
            .env("LUMEN_PLUGIN_ID", &ctx.plugin_id)
            .env("LUMEN_PLUGIN_DIR", ctx.dir())
            .env("LUMEN_PLUGIN_DATA", ctx.store.dir())
            .env(
                "LUMEN_HOST_API",
                format!(
                    "{}.{}",
                    super::manifest::HOST_API.0,
                    super::manifest::HOST_API.1
                ),
            );
        let mut child =
            super::starter::start(command, spec.init_timeout, cancel).map_err(|err| {
                NotStarted {
                    fault: match err.kind() {
                        std::io::ErrorKind::TimedOut => Fault::Late,
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                            Fault::NoProgram
                        }
                        _ => Fault::Unknown,
                    },
                    why: format!("could not start {}: {err}", spec.program.display()),
                }
            })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            kill_tree(&mut child);
            return Err(NotStarted::unknown(
                "could not attach to the plugin's pipes".into(),
            ));
        };
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let log_file = log_path(&spec.data_dir, &ctx.plugin_id);
        let alive = Arc::new(AtomicBool::new(true));
        let readers = Arc::new(AtomicUsize::new(2));
        let pending: Pending = Arc::default();
        let stdin = Writer::start(stdin);

        {
            let (logs, readers) = (Arc::clone(&logs), Arc::clone(&readers));
            let file = log_file.clone();
            std::thread::spawn(move || {
                // Read to the end, also what is not kept: a plugin that logs into a closed pipe
                // dies of it.
                let (mut stderr, mut line) = (BufReader::new(stderr), Vec::new());
                let mut kept = 0;
                while let Ok(Some(_)) = read_line(&mut stderr, MAX_STDERR_LINE, &mut line) {
                    if kept >= MAX_STDERR {
                        continue;
                    }
                    kept += line.len();
                    let text = String::from_utf8_lossy(&line);
                    push_log(&logs, Some(&file), &format!("stderr: {}", text.trim_end()));
                    if kept >= MAX_STDERR {
                        push_log(&logs, Some(&file), "host: no more of stderr is kept");
                    }
                }
                readers.fetch_sub(1, Ordering::SeqCst);
            });
        }
        {
            let (logs, pending, alive, stdin) = (
                Arc::clone(&logs),
                Arc::clone(&pending),
                Arc::clone(&alive),
                stdin.clone(),
            );
            let (ctx, log_file) = (Arc::clone(&ctx), log_file.clone());
            let readers = Arc::clone(&readers);
            std::thread::spawn(move || {
                reader(stdout, &ctx, &logs, &log_file, &pending, &stdin, &alive);
                readers.fetch_sub(1, Ordering::SeqCst);
            });
        }
        let process = Self {
            child: Mutex::new(child),
            stdin,
            pending,
            next_id: AtomicU64::new(1),
            logs,
            alive,
            ended_here: AtomicBool::new(false),
            readers,
            gone: AtomicBool::new(false),
        };
        let init = json!({
            "hostApi": format!("{}.{}", super::manifest::HOST_API.0, super::manifest::HOST_API.1),
            "plugin": ctx.plugin_id,
            "granted": ctx.granted.iter().map(|c| c.kind.name()).collect::<Vec<_>>(),
            "hasWorkspace": ctx.workspace.is_some(),
        });
        match process.request_unless("initialize", &init, spec.init_timeout, cancel) {
            Ok(_) => Ok(process),
            Err((silence, err)) => {
                let fault = process.fault(silence);
                process.kill();
                let why = spec.why_not(&err.message, &process.logs(), &log_file);
                Err(NotStarted { why, fault })
            }
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn write_line(&self, line: &str) -> Result<(), String> {
        if line.len() > MAX_LINE_BYTES {
            return Err("message too large".into());
        }
        self.stdin.write(line, WRITE_TIMEOUT).map_err(|err| {
            // A plugin that stopped reading would hold every later message too.
            if err.kind() == std::io::ErrorKind::TimedOut {
                self.kill();
            }
            format!("the plugin is not accepting messages: {err}")
        })
    }

    /// Send a request and wait for the answer.
    pub fn request(
        &self,
        method: &str,
        params: &Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        self.request_unless(method, params, timeout, &AtomicBool::new(false))
            .map_err(|(_, err)| err)
    }

    /// [`Self::request`], given up at once when `cancel` is set.
    pub(super) fn request_unless(
        &self,
        method: &str,
        params: &Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, (Silence, RpcError)> {
        let fail = |silence, message: String| {
            let error = RpcError {
                code: -32000,
                message,
                data: None,
            };
            Err((silence, error))
        };
        if !self.is_alive() {
            return fail(Silence::Gone, "the plugin process has exited".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, tx);
        if let Err(err) = self.write_line(&rpc::request(id, method, params)) {
            self.pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&id);
            return fail(Silence::Gone, err);
        }
        let until = Instant::now() + timeout;
        let answer = loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left.min(CANCEL_POLL)) {
                // It ended between the look above and the question: nobody will answer.
                Err(mpsc::RecvTimeoutError::Timeout) if !self.is_alive() => {
                    break rx
                        .try_recv()
                        .map_err(|_ended| mpsc::RecvTimeoutError::Disconnected);
                }
                Err(mpsc::RecvTimeoutError::Timeout)
                    if left > CANCEL_POLL && !cancel.load(Ordering::SeqCst) => {}
                answer => break answer,
            }
        };
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id);
        match answer {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => fail(
                Silence::Timeout,
                format!(
                    "the plugin did not answer {method} in {} s",
                    timeout.as_secs()
                ),
            ),
            Err(mpsc::RecvTimeoutError::Disconnected) => fail(
                Silence::Gone,
                "the plugin process exited before answering".into(),
            ),
        }
    }

    pub fn notify(&self, method: &str, params: &Value) {
        let _ = self.write_line(&rpc::notification(method, params));
    }

    pub fn logs(&self) -> Vec<String> {
        self.logs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    /// Why a request that ended in `silence` got no result.
    pub(super) fn fault(&self, silence: Silence) -> Fault {
        let end = match silence {
            Silence::Gone => self.end(),
            Silence::Answered | Silence::Timeout | Silence::TooLarge | Silence::Garbled => {
                End::Unknown
            }
        };
        Fault::of(silence, end)
    }

    /// How the process ended.
    fn end(&self) -> End {
        // Its output closed, so its end is a matter of moments.
        let until = Instant::now() + Duration::from_millis(500);
        loop {
            if self.ended_here.load(Ordering::SeqCst) {
                return End::Host;
            }
            let status = {
                let mut child = self
                    .child
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                child.try_wait()
            };
            match status {
                Ok(Some(status)) => return End::of(status),
                Ok(None) if !self.is_alive() && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => return End::Unknown,
            }
        }
    }

    pub(super) fn kill(&self) {
        let mut child = self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Dropping a stopped plugin ends it again: nothing is left to wait for.
        if self.gone.load(Ordering::SeqCst) {
            return;
        }
        if matches!(child.try_wait(), Ok(None)) {
            self.ended_here.store(true, Ordering::SeqCst);
        }
        self.alive.store(false, Ordering::SeqCst);
        kill_tree(&mut child);
        let _ = child.wait();
        // Its last words are on their way, and nothing writes the log once they are in. A helper
        // it left may keep a pipe open.
        let until = Instant::now() + LAST_WORDS;
        while self.readers.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.gone.store(true, Ordering::SeqCst);
    }

    /// A pipe that a helper of the plugin keeps open.
    #[cfg(all(test, unix))]
    pub(super) fn hold_a_pipe_open(&self) {
        self.readers.fetch_add(1, Ordering::SeqCst);
    }

    /// Ask the plugin to shut down, then make sure it is gone.
    pub fn stop(&self) {
        self.stop_within(STOP_TIMEOUT);
    }

    /// [`Self::stop`], waiting up to `limit` for the plugin to finish.
    pub(super) fn stop_within(&self, limit: Duration) {
        if self.is_alive() {
            let _ = self.request("shutdown", &Value::Null, limit);
            self.notify("exit", &Value::Null);
        }
        self.kill();
    }
}

/// Stop them side by side: however many there are, quitting waits for the slowest one only.
pub(super) fn stop_together<'a>(
    processes: impl Iterator<Item = &'a PluginProcess>,
    limit: Duration,
) {
    std::thread::scope(|scope| {
        for process in processes {
            let spawned = std::thread::Builder::new()
                .name("plugin-stop".into())
                .spawn_scoped(scope, move || process.stop_within(limit));
            if spawned.is_err() {
                process.stop_within(limit);
            }
        }
    });
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Read one line of at most `cap` bytes into `line`; the rest of a longer one is read and dropped.
/// Says whether the line was complete; `None` at the end.
fn read_line(
    from: &mut impl BufRead,
    cap: usize,
    line: &mut Vec<u8>,
) -> std::io::Result<Option<bool>> {
    line.clear();
    let mut whole = true;
    let mut any = false;
    loop {
        let found = from.fill_buf()?;
        if found.is_empty() {
            return Ok(any.then_some(whole));
        }
        any = true;
        let end = found.iter().position(|byte| *byte == b'\n');
        let length = end.map_or(found.len(), |end| end + 1);
        let fits = length.min(cap - line.len());
        line.extend_from_slice(&found[..fits]);
        whole &= fits == length;
        from.consume(length);
        if end.is_some() {
            return Ok(Some(whole));
        }
    }
}

/// End every question that waits: which one the message was for cannot be told.
fn give_up(pending: &Pending, silence: Silence, message: &str) {
    let waiting = std::mem::take(
        &mut *pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    for (_, tx) in waiting {
        let error = RpcError {
            code: -32000,
            message: message.to_owned(),
            data: None,
        };
        let _ = tx.send(Err((silence, error)));
    }
}

fn reader(
    stdout: std::process::ChildStdout,
    ctx: &Arc<HostContext>,
    logs: &Arc<Mutex<VecDeque<String>>>,
    log_file: &PathBuf,
    pending: &Pending,
    stdin: &Writer,
    alive: &Arc<AtomicBool>,
) {
    let workers = Arc::new(AtomicUsize::new(0));
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    while let Ok(Some(whole)) = read_line(&mut reader, MAX_LINE_BYTES, &mut line) {
        if !whole {
            let message = "the plugin sent a message larger than 1 MiB";
            push_log(logs, Some(log_file), &format!("host: {message}"));
            give_up(pending, Silence::TooLarge, message);
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end();
        if text.is_empty() {
            continue;
        }
        match rpc::parse_line(text) {
            Err(err) => {
                push_log(
                    logs,
                    Some(log_file),
                    &format!("host: ignored a malformed message: {}", err.message),
                );
                // A line of its own words on stdout is no message. One that begins as a message
                // may have been the answer.
                if text.starts_with('{') && err.code == rpc::PARSE_ERROR {
                    let message =
                        format!("it sent a message that is not valid JSON ({})", err.message);
                    give_up(pending, Silence::Garbled, &message);
                }
            }
            Ok(Incoming::Response { id, result }) => {
                if let Some(tx) = id.as_u64().and_then(|id| {
                    pending
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remove(&id)
                }) {
                    let _ = tx.send(result.map_err(|error| (Silence::Answered, error)));
                }
            }
            Ok(Incoming::Notification { method, params }) => {
                if method == "log" {
                    let message = params
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    push_log(logs, Some(log_file), &format!("log: {message}"));
                }
            }
            Ok(Incoming::Request { id, method, params }) => {
                if workers.load(Ordering::SeqCst) >= MAX_WORKERS {
                    ctx.note_failed();
                    let _ = stdin.write(
                        &rpc::response_err(
                            &id,
                            super::host::code::RATE_LIMITED,
                            "too many calls in flight",
                            None,
                        ),
                        WRITE_TIMEOUT,
                    );
                    continue;
                }
                workers.fetch_add(1, Ordering::SeqCst);
                let (ctx, stdin, workers) = (Arc::clone(ctx), stdin.clone(), Arc::clone(&workers));
                std::thread::spawn(move || {
                    let answer = match ctx.dispatch(&method, &params) {
                        Ok(result) => rpc::response_ok(&id, &result),
                        Err(err) => {
                            rpc::response_err(&id, err.code, &err.message, err.data.as_ref())
                        }
                    };
                    let _ = stdin.write(&answer, WRITE_TIMEOUT);
                    workers.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    }
    alive.store(false, Ordering::SeqCst);
    // Wake every caller still waiting.
    pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

#[cfg(all(test, unix))]
mod why_tests {
    use super::*;

    #[test]
    fn a_name_the_sandbox_could_not_start_is_told_with_its_place() {
        let spec = |program: &str| SpawnSpec {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: "/copy".into(),
            data_dir: "/data".into(),
            init_timeout: INIT_TIMEOUT,
            sandbox: super::super::sandbox::SandboxMode::Auto,
        };
        let launcher = ["stderr: sandbox-exec: execvp() failed", "stderr: "].map(str::to_owned);
        let log = Path::new("/data/p.log");
        let why = spec("sh").why_not("x", &launcher, log);
        for part in [
            "`sh`",
            "first `sh` on PATH is /",
            "exec /usr/bin/sh",
            "/data/p.log",
        ] {
            assert!(why.contains(part), "{part}: {why}");
        }
        let why = spec("lumen-nowhere").why_not("x", &launcher, log);
        assert!(why.contains("There is no `lumen-nowhere` on PATH"), "{why}");
        // The plugin's own words say nothing about PATH.
        let own = ["stderr: no module named x".to_owned()];
        let why = spec("sh").why_not("x", &own, log);
        assert!(
            why.contains("is: no module") && !why.contains("PATH"),
            "{why}"
        );
        let why = spec("/copy/run.sh").why_not("x", &launcher, log);
        assert!(why.contains("`run.sh`") && !why.contains("PATH"), "{why}");
    }
}
