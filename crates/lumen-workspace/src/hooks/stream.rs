//! Hook and script commands run with their output streamed, stopped on cancel and, when asked,
//! confined by the command sandbox.

use super::*;

/// Run a list of hook entries (from [`event_hooks`]) in `cwd`, streaming output to `sink`.
/// Stops after the current command when `cancel` becomes true.
pub fn run_commands_streaming(
    cwd: &Path,
    event: &str,
    payload: &str,
    env: &[(String, String)],
    hooks: &[HookConfig],
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> Vec<HookOutcome> {
    let mut outcomes = Vec::with_capacity(hooks.len());
    for hook in hooks {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        outcomes.push(run_shell_streaming(
            &Script {
                cwd,
                command: &hook.command,
                env,
            },
            event,
            payload,
            hook.timeout,
            cancel,
            sink,
        ));
        if cancel.load(Ordering::SeqCst) {
            break;
        }
    }
    outcomes
}

/// One shell command to run in `cwd`, with `env` added to the inherited environment
/// ([`crate::worktree_env::env_for`]).
#[derive(Clone, Copy, Debug)]
pub struct Script<'a> {
    pub cwd: &'a Path,
    pub command: &'a str,
    pub env: &'a [(String, String)],
}

/// Run one shell command like a hook, streaming its stdout and stderr lines to `sink` while it
/// runs. Bounded by `timeout`, the 4 KiB capture cap and `cancel`; the process group is killed
/// when the command finishes, times out or is cancelled.
pub fn run_shell_streaming(
    script: &Script<'_>,
    event: &str,
    payload: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> HookOutcome {
    let Script { cwd, command, env } = *script;
    let mut shell = build_shell_command(cwd, command, event);
    shell.envs(env.iter().map(|(name, value)| (name, value)));
    stream_child(shell, command, event, payload, timeout, cancel, sink)
}

/// [`run_shell_streaming`] under the command sandbox level chosen for `data_dir`, for a command
/// Lumen runs over files an agent may have written.
pub fn run_sandboxed_streaming(
    script: &Script<'_>,
    data_dir: &Path,
    event: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> HookOutcome {
    match sandbox::load_level(data_dir) {
        Level::Off => run_shell_streaming(script, event, "", timeout, cancel, sink),
        level => run_confined_streaming(script, level, data_dir, event, "", timeout, cancel, sink),
    }
}

/// Like [`run_shell_streaming`], with the shell confined to `script.cwd` at the sandbox
/// `level`. When the level cannot be enforced the command does not run and the outcome is a
/// failure that says why.
#[allow(
    clippy::too_many_arguments,
    reason = "the run of run_shell_streaming plus where the sandbox comes from"
)]
pub(crate) fn run_confined_streaming(
    script: &Script<'_>,
    level: Level,
    data_dir: &Path,
    event: &str,
    payload: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> HookOutcome {
    let Script { cwd, command, env } = *script;
    let mut shell = build_shell_command(cwd, command, event);
    shell.envs(env.iter().map(|(name, value)| (name, value)));
    match confined_shell(&shell, cwd, level, data_dir) {
        // The hold stays until the command has ended.
        Ok((mut confined, mut hold)) => {
            hold.complete(&mut confined);
            stream_child(confined, command, event, payload, timeout, cancel, sink)
        }
        Err(reason) => not_run(event, command, reason),
    }
}

/// `shell`, with its environment and folder, behind the sandbox helper.
fn confined_shell(
    shell: &Command,
    workspace: &Path,
    level: Level,
    data_dir: &Path,
) -> Result<(Command, sandbox::Hold), String> {
    let home = lumen_common::host::home_dir()
        .ok_or_else(|| sandbox::refusal("the home folder is unknown"))?;
    let mut policy = Policy::new(workspace, &home, data_dir, &[], level != Level::Offline)?;
    policy.seal(&sandbox::secret_root()?, None);
    let args: Vec<OsString> = shell.get_args().map(OsStr::to_owned).collect();
    let confined = sandbox::confine(shell.get_program(), &args, &policy)?;
    let mut command = lumen_common::proc::command(confined.program);
    command.args(confined.args);
    for (name, value) in shell.get_envs() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    if let Some(dir) = shell.get_current_dir() {
        command.current_dir(dir);
    }
    command
        .env("TMPDIR", &policy.tmpdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok((command, confined.hold))
}

/// The outcome of a command that could not be started.
fn not_run(event: &str, command: &str, why: String) -> HookOutcome {
    HookOutcome {
        event: event.to_owned(),
        command: command.to_owned(),
        ok: false,
        exit_code: None,
        timed_out: false,
        cancelled: false,
        stdout: String::new(),
        stderr: why,
    }
}

fn stream_child(
    mut shell: Command,
    command: &str,
    event: &str,
    payload: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> HookOutcome {
    let mut child = match shell.spawn() {
        Ok(child) => child,
        Err(error) => return not_run(event, command, format!("failed to spawn hook: {error}")),
    };
    let pid = child.id();
    let stdin_writer = child.stdin.take().map(|mut stdin| {
        let bytes = payload.as_bytes().to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
            let _ = stdin.flush();
        })
    });
    let captured: Arc<Mutex<(Vec<u8>, Vec<u8>)>> = Arc::new(Mutex::new((Vec::new(), Vec::new())));
    let (tx, rx) = mpsc::sync_channel::<(HookStream, String)>(STREAM_CHANNEL);
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_stream_reader(
            stdout,
            HookStream::Stdout,
            tx.clone(),
            Arc::clone(&captured),
        ));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_stream_reader(
            stderr,
            HookStream::Stderr,
            tx,
            Arc::clone(&captured),
        ));
    }
    let deadline = Instant::now().checked_add(timeout);
    let mut status = None;
    let mut timed_out = false;
    let mut cancelled = false;
    loop {
        drain_stream(&rx, sink);
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            lumen_core::proc::kill_tree(&mut child);
            let _ = child.wait();
            break;
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            timed_out = true;
            lumen_core::proc::kill_tree(&mut child);
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(done)) => {
                status = Some(done);
                break;
            }
            Ok(None) => thread::sleep(STREAM_POLL),
            Err(_) => break,
        }
    }
    // A hook that starts a background job must not leave it (or its pipe readers) behind.
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(pid) {
        lumen_core::proc::kill_groups(&[pgid]);
    }
    #[cfg(not(unix))]
    let _ = pid;
    let drain_until = Instant::now() + OUTPUT_GRACE;
    loop {
        let left = drain_until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left.min(STREAM_POLL)) {
            Ok((stream, line)) => sink(stream, &line),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    for reader in readers {
        let _ = join_within(reader, OUTPUT_GRACE);
    }
    if let Some(handle) = stdin_writer {
        let _ = join_within(handle, OUTPUT_GRACE);
    }
    let (out_bytes, err_bytes) = captured
        .lock()
        .map(|bytes| bytes.clone())
        .unwrap_or_default();
    let exit_code = status.and_then(|done| done.code());
    let ok = !timed_out && !cancelled && exit_code == Some(0);
    HookOutcome {
        event: event.to_owned(),
        command: command.to_owned(),
        ok,
        exit_code,
        timed_out,
        cancelled,
        stdout: String::from_utf8_lossy(&out_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&err_bytes).into_owned(),
    }
}

/// Hand on the lines that are waiting, at most one channel full: a command that never stops
/// printing must not keep the caller from seeing its deadline.
fn drain_stream(rx: &mpsc::Receiver<(HookStream, String)>, sink: &mut dyn FnMut(HookStream, &str)) {
    for (stream, line) in rx.try_iter().take(STREAM_CHANNEL) {
        sink(stream, &line);
    }
}

fn spawn_stream_reader<R: Read + Send + 'static>(
    mut reader: R,
    stream: HookStream,
    tx: mpsc::SyncSender<(HookStream, String)>,
    captured: Arc<Mutex<(Vec<u8>, Vec<u8>)>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut line = Vec::new();
        let emit = |line: &mut Vec<u8>| {
            let text = String::from_utf8_lossy(line);
            let text = text.trim_end_matches('\r');
            let _ = tx.try_send((stream, text.to_owned()));
            line.clear();
        };
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(count) => {
                    if let Ok(mut bytes) = captured.lock() {
                        let slot = if stream == HookStream::Stdout {
                            &mut bytes.0
                        } else {
                            &mut bytes.1
                        };
                        let room = MAX_OUTPUT_BYTES.saturating_sub(slot.len());
                        let take = room.min(count);
                        slot.extend_from_slice(&buf[..take]);
                    }
                    for &byte in &buf[..count] {
                        if byte == b'\n' {
                            emit(&mut line);
                        } else if line.len() < MAX_STREAM_LINE_BYTES {
                            line.push(byte);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if !line.is_empty() {
            emit(&mut line);
        }
    })
}
