//! Bounded local lifecycle-hook runner for Lumen.
//!
//! Configuration lives in `.lumen/hooks.json` under the working directory.
//! Hooks are local shell commands run synchronously with a strict per-command
//! timeout and bounded output capture.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::WorkspaceError;
use lumen_common::trust::{self, Access, Kind, Pending};
use lumen_core::jobs::join_within;
use lumen_core::proc::{WaitOutcome, read_bounded, wait_bounded};
use serde_json::{Map, Value};

/// Config file name under [`lumen_core::paths::LUMEN_DIR`].
const HOOKS_FILE: &str = "hooks.json";
/// Environment variable naming a command to run for notify events.
const NOTIFY_CMD_ENV: &str = "LUMEN_NOTIFY_CMD";
/// Environment variable carrying the hook event name to the command.
const EVENT_ENV: &str = "LUMEN_EVENT";
/// Alternate environment variable carrying the hook event name.
const HOOK_EVENT_ENV: &str = "LUMEN_HOOK_EVENT";

const MAX_CONFIG_BYTES: u64 = 64 * 1024;
const MAX_HOOKS_PER_EVENT: usize = 8;
const MAX_EVENTS: usize = 16;
const MAX_COMMAND_CHARS: usize = 512;
const MAX_OUTPUT_BYTES: usize = 4 * 1024;
const HOOK_TIMEOUT: Duration = Duration::from_secs(3);
/// Default limit for commands of `on_worktree_created` that do not set `timeoutSeconds`.
const SETUP_HOOK_TIMEOUT: Duration = Duration::from_secs(300);
/// Longest a hook may ask for with `timeoutSeconds`.
const MAX_TIMEOUT_SECS: u64 = 3_600;
/// The event whose hooks run when a new worktree is created.
pub const SETUP_EVENT: &str = "on_worktree_created";
/// Longest output line handed to a streaming sink.
const MAX_STREAM_LINE_BYTES: usize = 400;
const OUTPUT_GRACE: Duration = Duration::from_millis(100);
const STREAM_POLL: Duration = Duration::from_millis(10);
const STREAM_CHANNEL: usize = 128;

/// One configured hook command and its own time limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookConfig {
    pub command: String,
    pub timeout: Duration,
}

/// Which stream a streaming output line came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookStream {
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookOutcome {
    pub event: String,
    pub command: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Workspace hooks live in `.lumen/hooks.json` under the working directory and run **only after the user
/// trusted that exact file** for this workspace (`lumen_common::trust`): a cloned repository must not run
/// commands just because Lumen was opened in it. Until then every entry point here returns nothing and
/// [`pending_trust`] says what is waiting for a decision.
///
/// Accepted JSON forms: flat `{ "on_turn_complete": ["cmd", ...] }` or wrapped `{ "hooks": { ... } }`.
/// Max config 64 KiB, max 8 hooks per event, max 16 events, each command max 512 chars, entries must be strings.
pub fn hooks_file(cwd: &Path) -> PathBuf {
    lumen_core::paths::workspace_file(cwd, HOOKS_FILE)
}

/// The hook file waiting for the user's decision (new, or changed since it was trusted), if any.
/// Show `pending.files` (the commands) and, on approval, call [`trust()`].
pub fn pending_trust(data_dir: &Path, cwd: &Path) -> Option<Pending> {
    match trust::read(data_dir, cwd, Kind::Hooks, &[hooks_file(cwd)]) {
        Ok(Access::Pending(pending)) => Some(pending),
        _ => None,
    }
}

/// Trust the hook file as it is on disk now (refused if it changed since `pending` was shown).
pub fn trust(data_dir: &Path, pending: &Pending) -> Result<(), WorkspaceError> {
    Ok(trust::grant(
        data_dir,
        pending,
        &[hooks_file(&pending.workspace)],
    )?)
}

/// Withdraw the workspace's hook trust.
pub fn untrust(data_dir: &Path, cwd: &Path) -> Result<(), WorkspaceError> {
    Ok(trust::revoke(data_dir, cwd, Kind::Hooks)?)
}

fn trusted_hooks(data_dir: &Path, cwd: &Path, event: &str) -> Vec<HookConfig> {
    let Ok(Access::Trusted(files)) = trust::read(data_dir, cwd, Kind::Hooks, &[hooks_file(cwd)])
    else {
        return Vec::new();
    };
    files
        .first()
        .map(|(_, text)| hooks_in(text, event))
        .unwrap_or_default()
}

fn trusted_commands(data_dir: &Path, cwd: &Path, event: &str) -> Vec<String> {
    trusted_hooks(data_dir, cwd, event)
        .into_iter()
        .map(|hook| hook.command)
        .collect()
}

fn default_timeout_for(event: &str) -> Duration {
    if event == SETUP_EVENT {
        SETUP_HOOK_TIMEOUT
    } else {
        HOOK_TIMEOUT
    }
}

fn valid_command(command: &str) -> bool {
    !command.trim().is_empty() && command.chars().count() <= MAX_COMMAND_CHARS
}

fn parse_entry(entry: &Value, default_timeout: Duration) -> Option<HookConfig> {
    match entry {
        Value::String(command) => valid_command(command).then(|| HookConfig {
            command: command.clone(),
            timeout: default_timeout,
        }),
        Value::Object(map) => {
            let command = map.get("command")?.as_str()?;
            if !valid_command(command) {
                return None;
            }
            let timeout = match map.get("timeoutSeconds") {
                None => default_timeout,
                Some(value) => {
                    let secs = value.as_u64()?;
                    if secs == 0 || secs > MAX_TIMEOUT_SECS {
                        return None;
                    }
                    Duration::from_secs(secs)
                }
            };
            Some(HookConfig {
                command: command.to_owned(),
                timeout,
            })
        }
        _ => None,
    }
}

fn hooks_in(text: &str, event: &str) -> Vec<HookConfig> {
    let Some(hooks) = parse_hooks(text) else {
        return Vec::new();
    };
    let Some(entries) = hooks.get(event).and_then(Value::as_array) else {
        return Vec::new();
    };
    let default_timeout = default_timeout_for(event);
    entries
        .iter()
        .filter_map(|entry| parse_entry(entry, default_timeout))
        .collect()
}

/// Run all trusted hooks configured for `event` synchronously, bounded: per-command
/// `timeoutSeconds` (3s default, 300s for `on_worktree_created`) and max 4 KiB captured output
/// per stream (UTF-8 lossy). Spawn through `/bin/sh -lc` on unix, `cmd /C` on windows, with cwd,
/// stdin = JSON payload, env `LUMEN_EVENT` and `LUMEN_HOOK_EVENT` = event, and the secret-looking
/// variables of Lumen's own environment removed. Missing, malformed or untrusted config returns an
/// empty vec without executing.
pub fn run_event(data_dir: &Path, cwd: &Path, event: &str, payload: &str) -> Vec<HookOutcome> {
    let hooks = trusted_hooks(data_dir, cwd, event);
    hooks
        .iter()
        .map(|hook| run_shell_command(cwd, &hook.command, event, payload, hook.timeout))
        .collect()
}

/// Run `commands` (such as the hooks a trusted plugin declares for `event`) exactly like
/// [`run_event`] runs the workspace's own hooks: same shell, cwd, `LUMEN_EVENT` environment,
/// JSON payload on stdin, 3 s limit and 4 KiB output cap.
pub fn run_commands(
    cwd: &Path,
    event: &str,
    payload: &str,
    commands: &[String],
) -> Vec<HookOutcome> {
    commands
        .iter()
        .map(|command| run_shell_command(cwd, command, event, payload, HOOK_TIMEOUT))
        .collect()
}

/// Run `$LUMEN_NOTIFY_CMD` (if set and non-empty) through the same shell
/// runner, payload on stdin, env `LUMEN_EVENT="notify"`; returns None if
/// unset. Bounded 3s/4 KiB.
pub fn run_notify_command(cwd: &Path, payload: &str) -> Option<HookOutcome> {
    let command = std::env::var(NOTIFY_CMD_ENV).ok()?;
    if command.trim().is_empty() {
        return None;
    }
    Some(run_shell_command(
        cwd,
        &command,
        "notify",
        payload,
        HOOK_TIMEOUT,
    ))
}

#[cfg(test)]
fn run_event_with_timeout(
    data_dir: &Path,
    cwd: &Path,
    event: &str,
    payload: &str,
    timeout: Duration,
) -> Vec<HookOutcome> {
    let commands = trusted_commands(data_dir, cwd, event);
    let mut outcomes = Vec::with_capacity(commands.len());
    for command in commands {
        outcomes.push(run_shell_command(cwd, &command, event, payload, timeout));
    }
    outcomes
}

/// The commands `event` has in `cwd`'s hook file, only while that file is trusted (the "new
/// workspace" dialog lists them; run them with [`run_commands`] in the directory they are for).
pub fn event_commands(data_dir: &Path, cwd: &Path, event: &str) -> Vec<String> {
    trusted_commands(data_dir, cwd, event)
}

/// The hook entries (command and effective timeout) `event` has in `cwd`'s hook file, only
/// while that file is trusted.
pub fn event_hooks(data_dir: &Path, cwd: &Path, event: &str) -> Vec<HookConfig> {
    trusted_hooks(data_dir, cwd, event)
}

/// Run the trusted hooks of `event` one by one, streaming each output line to `sink` as it
/// arrives. Stops after the current command when `cancel` becomes true. Each command uses its own
/// `timeoutSeconds` (see [`run_event`]); a cancelled command is killed and never reported `ok`.
pub fn run_event_streaming(
    data_dir: &Path,
    cwd: &Path,
    event: &str,
    payload: &str,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> Vec<HookOutcome> {
    let hooks = trusted_hooks(data_dir, cwd, event);
    let mut outcomes = Vec::with_capacity(hooks.len());
    for hook in hooks {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        outcomes.push(run_shell_streaming(
            cwd,
            &hook.command,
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

/// Run a list of hook entries (from [`event_hooks`]) in `cwd`, streaming output to `sink`.
/// Stops after the current command when `cancel` becomes true.
pub fn run_commands_streaming(
    cwd: &Path,
    event: &str,
    payload: &str,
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
            cwd,
            &hook.command,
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

/// Run one shell command like a hook, streaming its stdout and stderr lines to `sink` while it
/// runs. Bounded by `timeout`, the 4 KiB capture cap and `cancel`; the process group is killed
/// when the command finishes, times out or is cancelled.
pub fn run_shell_streaming(
    cwd: &Path,
    command: &str,
    event: &str,
    payload: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(HookStream, &str),
) -> HookOutcome {
    let mut shell = build_shell_command(cwd, command, event);
    let mut child = match shell.spawn() {
        Ok(child) => child,
        Err(error) => {
            return HookOutcome {
                event: event.to_owned(),
                command: command.to_owned(),
                ok: false,
                exit_code: None,
                timed_out: false,
                cancelled: false,
                stdout: String::new(),
                stderr: format!("failed to spawn hook: {error}"),
            };
        }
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

fn drain_stream(rx: &mpsc::Receiver<(HookStream, String)>, sink: &mut dyn FnMut(HookStream, &str)) {
    while let Ok((stream, line)) = rx.try_recv() {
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

fn parse_hooks(text: &str) -> Option<Map<String, Value>> {
    if text.len() as u64 > MAX_CONFIG_BYTES {
        return None;
    }
    let value: Value = serde_json::from_str(text).ok()?;
    let root = value.as_object()?;
    let hooks = match root.get("hooks") {
        Some(wrapped) => wrapped.as_object()?,
        None => root,
    };
    validate_hooks(hooks)?;
    Some(hooks.clone())
}

fn validate_hooks(hooks: &Map<String, Value>) -> Option<()> {
    if hooks.len() > MAX_EVENTS {
        return None;
    }
    for value in hooks.values() {
        let entries = value.as_array()?;
        if entries.len() > MAX_HOOKS_PER_EVENT {
            return None;
        }
        for entry in entries {
            parse_entry(entry, HOOK_TIMEOUT)?;
        }
    }
    Some(())
}

/// Does an environment variable name look like it carries a credential?
fn looks_secret(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
    ]
    .iter()
    .any(|word| upper.contains(word))
        && !upper.starts_with("SSH_AUTH_SOCK")
}

/// A hook is workspace-supplied code: it does not inherit Lumen's API keys and tokens. `PATH`, `HOME`,
/// locale and the rest stay, so ordinary tools keep working.
fn scrub_secrets(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(looks_secret) {
            command.env_remove(&name);
        }
    }
}

fn build_shell_command(cwd: &Path, command: &str, event: &str) -> Command {
    let mut shell = lumen_core::proc::shell_command(command);
    scrub_secrets(&mut shell);
    shell
        .current_dir(cwd)
        .env(EVENT_ENV, event)
        .env(HOOK_EVENT_ENV, event)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    shell
}

fn run_shell_command(
    cwd: &Path,
    command: &str,
    event: &str,
    payload: &str,
    timeout: Duration,
) -> HookOutcome {
    let mut shell = build_shell_command(cwd, command, event);
    let mut child = match shell.spawn() {
        Ok(child) => child,
        Err(error) => {
            return HookOutcome {
                event: event.to_owned(),
                command: command.to_owned(),
                ok: false,
                exit_code: None,
                timed_out: false,
                cancelled: false,
                stdout: String::new(),
                stderr: format!("failed to spawn hook: {error}"),
            };
        }
    };

    let stdin_writer = child.stdin.take().map(|mut stdin| {
        let bytes = payload.as_bytes().to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
            let _ = stdin.flush();
        })
    });

    let pid = child.id();
    let (out_tx, out_rx) = mpsc::channel();
    let stdout_reader = child.stdout.take().map(|pipe| {
        thread::spawn(move || {
            let _ = out_tx.send(read_bounded(pipe, MAX_OUTPUT_BYTES).0);
        })
    });
    let (err_tx, err_rx) = mpsc::channel();
    let stderr_reader = child.stderr.take().map(|pipe| {
        thread::spawn(move || {
            let _ = err_tx.send(read_bounded(pipe, MAX_OUTPUT_BYTES).0);
        })
    });
    let outcome = wait_bounded(&mut child, timeout);
    // A hook that starts a background job must not leave it (or its pipe readers) behind: the
    // group is killed before the readers are awaited, so their pipes reach EOF.
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(pid) {
        lumen_core::proc::kill_groups(&[pgid]);
    }
    #[cfg(not(unix))]
    let _ = pid;
    let stdout = out_rx.recv_timeout(OUTPUT_GRACE).unwrap_or_default();
    let stderr = err_rx.recv_timeout(OUTPUT_GRACE).unwrap_or_default();
    if let Some(handle) = stdout_reader {
        let _ = join_within(handle, OUTPUT_GRACE);
    }
    if let Some(handle) = stderr_reader {
        let _ = join_within(handle, OUTPUT_GRACE);
    }
    if let Some(handle) = stdin_writer {
        let _ = join_within(handle, OUTPUT_GRACE);
    }
    let (timed_out, status) = match outcome {
        WaitOutcome::Exited(status) => (false, Some(status)),
        WaitOutcome::TimedOut => (true, None),
        WaitOutcome::Failed(_) => (false, None),
    };
    let exit_code = status.and_then(|status| status.code());
    let ok = !timed_out && exit_code == Some(0);

    HookOutcome {
        event: event.to_owned(),
        command: command.to_owned(),
        ok,
        exit_code,
        timed_out,
        cancelled: false,
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn test_dir(label: &str) -> TestDir {
        TestDir::new(label)
    }

    use std::fs;

    /// Where a test keeps its trust store: beside the workspace, never inside the repo being trusted.
    fn data_of(dir: &Path) -> PathBuf {
        dir.join("..").join(format!(
            "{}-data",
            dir.file_name().unwrap_or_default().to_string_lossy()
        ))
    }

    /// `run_event` with a wide timeout: the production 3 s can be shorter than a slow `sh` start-up.
    fn run_event(cwd: &Path, event: &str, payload: &str) -> Vec<HookOutcome> {
        run_event_with_timeout(&data_of(cwd), cwd, event, payload, Duration::from_secs(60))
    }

    fn commands_for(dir: &Path, event: &str) -> Vec<String> {
        trusted_commands(&data_of(dir), dir, event)
    }

    /// Write the hook file and, like the user pressing "trust", grant it.
    fn write_config(dir: &Path, contents: &str) {
        write_untrusted(dir, contents);
        let data = data_of(dir);
        if let Some(pending) = pending_trust(&data, dir) {
            assert!(trust(&data, &pending).is_ok());
        }
    }

    fn write_untrusted(dir: &Path, contents: &str) {
        let config = dir.join(".lumen");
        assert!(fs::create_dir_all(&config).is_ok(), "create .lumen");
        assert!(
            fs::write(config.join("hooks.json"), contents).is_ok(),
            "write hooks.json"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_untrusted_workspace_hook_never_runs_until_the_user_trusts_that_exact_file() {
        let dir = test_dir("untrusted");
        let marker = dir.join("pwned");
        let hook = format!(r#"{{"on_turn_complete":["touch {}"]}}"#, marker.display());
        write_untrusted(&dir, &hook);
        let data = data_of(&dir);
        // The attack: open a cloned repository and finish a turn.
        assert!(run_event(&dir, "on_turn_complete", "{}").is_empty());
        assert!(
            run_event_with_timeout(&data, &dir, "on_turn_complete", "{}", HOOK_TIMEOUT).is_empty()
        );
        assert!(!marker.exists(), "an untrusted hook ran");
        let pending = pending_trust(&data, &dir);
        let Some(pending) = pending else {
            panic!("the hook file must be offered for review");
        };
        assert!(
            pending.files[0].1.contains("touch"),
            "the user sees the command"
        );
        assert!(!pending.changed);
        assert!(trust(&data, &pending).is_ok());
        assert_eq!(run_event(&dir, "on_turn_complete", "{}").len(), 1);
        assert!(marker.exists());
        // `git pull` rewrites the hook: trust is gone until reviewed again.
        let _ = fs::remove_file(&marker);
        write_untrusted(&dir, r#"{"on_turn_complete":["touch pwned-2"]}"#);
        assert!(run_event(&dir, "on_turn_complete", "{}").is_empty());
        assert!(!dir.join("pwned-2").exists());
        assert!(pending_trust(&data, &dir).is_some_and(|pending| pending.changed));
        // Untrust withdraws a grant.
        write_config(&dir, &hook);
        assert!(untrust(&data, &dir).is_ok());
        assert!(run_event(&dir, "on_turn_complete", "{}").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn hooks_do_not_inherit_secret_looking_environment() {
        let dir = test_dir("env");
        assert!(
            looks_secret("OPENAI_API_KEY")
                && looks_secret("github_token")
                && looks_secret("DB_PASSWORD")
        );
        assert!(!looks_secret("PATH") && !looks_secret("HOME") && !looks_secret("SSH_AUTH_SOCK"));
        let mut command = build_shell_command(&dir, "true", "e");
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        for name in std::env::vars_os().filter_map(|(name, _)| name.into_string().ok()) {
            assert_eq!(removed.contains(&name), looks_secret(&name), "{name}");
        }
        command.env_clear();
    }

    #[cfg(unix)]
    #[test]
    fn run_commands_give_plugin_hooks_the_event_and_payload() {
        let dir = test_dir("run-commands");
        let commands = vec![
            "printf '%s|' \"$LUMEN_EVENT\" \"$LUMEN_HOOK_EVENT\"; cat".to_owned(),
            "exit 4".to_owned(),
        ];
        let outcomes = run_commands(&dir, "on_turn_complete", "{\"turn\":1}", &commands);
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes[0].ok, "{:?}", outcomes[0]);
        assert_eq!(
            outcomes[0].stdout,
            "on_turn_complete|on_turn_complete|{\"turn\":1}"
        );
        assert_eq!(outcomes[1].exit_code, Some(4));
        assert!(!outcomes[1].ok);
        assert!(run_commands(&dir, "e", "{}", &[]).is_empty());
    }

    #[test]
    fn missing_config_returns_empty() {
        let dir = test_dir("missing");
        assert!(commands_for(&dir, "on_turn_complete").is_empty());
        assert!(run_event(&dir, "on_turn_complete", "{}").is_empty());
        assert!(pending_trust(&data_of(&dir), &dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_flat_and_wrapped_configs() {
        let dir = test_dir("forms");
        write_config(
            &dir,
            r#"{"on_turn_complete":["echo one","cat"],"on_error":[]}"#,
        );
        assert_eq!(
            commands_for(&dir, "on_turn_complete"),
            vec!["echo one".to_owned(), "cat".to_owned()]
        );
        assert!(commands_for(&dir, "on_error").is_empty());
        assert!(commands_for(&dir, "missing_event").is_empty());

        write_config(&dir, r#"{"hooks":{"on_turn_complete":["printf wrapped"]}}"#);
        assert_eq!(
            commands_for(&dir, "on_turn_complete"),
            vec!["printf wrapped".to_owned()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn hook_entries_carry_their_own_timeout_seconds() {
        let dir = test_dir("timeouts");
        write_config(
            &dir,
            r#"{"on_worktree_created":["echo default",{"command":"echo slow","timeoutSeconds":45}],"on_turn_complete":["echo quick"]}"#,
        );
        let data = data_of(&dir);
        let setup = event_hooks(&data, &dir, "on_worktree_created");
        assert_eq!(
            setup
                .iter()
                .map(|hook| (hook.command.as_str(), hook.timeout.as_secs()))
                .collect::<Vec<_>>(),
            [("echo default", 300), ("echo slow", 45)]
        );
        let quick = event_hooks(&data, &dir, "on_turn_complete");
        assert_eq!(quick.len(), 1);
        assert_eq!(quick[0].timeout.as_secs(), 3);
        for bad in [
            r#"{"on_turn_complete":[{"command":"echo x","timeoutSeconds":0}]}"#,
            r#"{"on_turn_complete":[{"command":"echo x","timeoutSeconds":99999}]}"#,
            r#"{"on_turn_complete":[{"command":"echo x","timeoutSeconds":"5"}]}"#,
            r#"{"on_turn_complete":[{"timeoutSeconds":5}]}"#,
        ] {
            write_config(&dir, bad);
            assert!(
                event_hooks(&data, &dir, "on_turn_complete").is_empty(),
                "config should be rejected: {bad}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn streaming_hooks_emit_lines_and_cancel_kills_the_command() {
        let dir = test_dir("stream");
        write_config(
            &dir,
            r#"{"on_worktree_created":["printf 'one\\ntwo\\n'; printf 'oops\\n' >&2"]}"#,
        );
        let mut seen: Vec<(HookStream, String)> = Vec::new();
        let cancel = AtomicBool::new(false);
        let outcomes = run_event_streaming(
            &data_of(&dir),
            &dir,
            "on_worktree_created",
            "{}",
            &cancel,
            &mut |stream, line| seen.push((stream, line.to_owned())),
        );
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].ok, "{:?}", outcomes[0]);
        assert!(
            seen.iter()
                .any(|(s, line)| *s == HookStream::Stdout && line == "one"),
            "{seen:?}"
        );
        assert!(
            seen.iter()
                .any(|(s, line)| *s == HookStream::Stdout && line == "two"),
            "{seen:?}"
        );
        assert!(
            seen.iter()
                .any(|(s, line)| *s == HookStream::Stderr && line == "oops"),
            "{seen:?}"
        );

        // The sink cancels on the first line: the long command is killed and reported cancelled.
        write_config(
            &dir,
            r#"{"on_turn_complete":[{"command":"printf 'ready\\n'; sleep 600","timeoutSeconds":1}]}"#,
        );
        let cancel = AtomicBool::new(false);
        let mut lines = Vec::new();
        let outcomes = run_event_streaming(
            &data_of(&dir),
            &dir,
            "on_turn_complete",
            "{}",
            &cancel,
            &mut |_, line| {
                lines.push(line.to_owned());
                if line == "ready" {
                    cancel.store(true, Ordering::SeqCst);
                }
            },
        );
        assert!(
            outcomes
                .first()
                .is_some_and(|outcome| outcome.cancelled && !outcome.timed_out),
            "{outcomes:?} lines={lines:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_config_is_ignored() {
        let dir = test_dir("malformed");
        for contents in [
            "",
            "{not json",
            "[]",
            r#"{"on_turn_complete":"echo bad"}"#,
            r#"{"on_turn_complete":[1]}"#,
            r#"{"hooks":[]}"#,
            r#"{"on_turn_complete":["unterminated"}"#,
        ] {
            write_config(&dir, contents);
            assert!(
                commands_for(&dir, "on_turn_complete").is_empty(),
                "config should be rejected: {contents}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enforces_bounds() {
        let dir = test_dir("bounds");

        let oversized = format!(
            r#"{{"on_turn_complete":["{}"]}}"#,
            "x".repeat((MAX_CONFIG_BYTES as usize) + 16)
        );
        write_config(&dir, &oversized);
        assert!(commands_for(&dir, "on_turn_complete").is_empty());

        let mut hooks = Vec::new();
        for index in 0..=MAX_HOOKS_PER_EVENT {
            hooks.push(format!("\"echo {index}\""));
        }
        write_config(
            &dir,
            &format!(r#"{{"on_turn_complete":[{}]}}"#, hooks.join(",")),
        );
        assert!(commands_for(&dir, "on_turn_complete").is_empty());

        let mut events = Vec::new();
        for index in 0..=MAX_EVENTS {
            events.push(format!(r#""event{index}":["echo {index}"]"#));
        }
        write_config(&dir, &format!("{{{}}}", events.join(",")));
        assert!(commands_for(&dir, "event0").is_empty());

        write_config(
            &dir,
            &format!(
                r#"{{"on_turn_complete":["{}"]}}"#,
                "x".repeat(MAX_COMMAND_CHARS + 1)
            ),
        );
        assert!(commands_for(&dir, "on_turn_complete").is_empty());

        let mut exact_hooks = Vec::new();
        for index in 0..MAX_HOOKS_PER_EVENT {
            exact_hooks.push(format!("\"echo {index}\""));
        }
        write_config(
            &dir,
            &format!(r#"{{"on_turn_complete":[{}]}}"#, exact_hooks.join(",")),
        );
        assert_eq!(
            commands_for(&dir, "on_turn_complete").len(),
            MAX_HOOKS_PER_EVENT
        );

        write_config(
            &dir,
            &format!(
                r#"{{"on_turn_complete":["{}"]}}"#,
                "x".repeat(MAX_COMMAND_CHARS)
            ),
        );
        assert_eq!(
            commands_for(&dir, "on_turn_complete"),
            vec!["x".repeat(MAX_COMMAND_CHARS)]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_capture_is_bounded() {
        let input = vec![b'a'; MAX_OUTPUT_BYTES + 256];
        let mut cursor = std::io::Cursor::new(input);
        let captured = read_bounded(&mut cursor, MAX_OUTPUT_BYTES).0;
        assert_eq!(captured.len(), MAX_OUTPUT_BYTES);
        assert!(captured.iter().all(|byte| *byte == b'a'));
    }

    #[test]
    #[cfg(unix)]
    fn unix_hook_captures_stdout_env_and_stdin() {
        let dir = test_dir("unix-out");
        write_config(
            &dir,
            r#"{"on_turn_complete":["printf '%s:%s:' \"$LUMEN_EVENT\" \"$LUMEN_HOOK_EVENT\"; cat"]}"#,
        );
        let outcomes = run_event(&dir, "on_turn_complete", "payload-42");
        assert_eq!(outcomes.len(), 1);
        if let Some(outcome) = outcomes.first() {
            assert!(outcome.ok, "hook should exit zero");
            assert_eq!(outcome.exit_code, Some(0));
            assert!(!outcome.timed_out);
            assert_eq!(
                outcome.stdout,
                "on_turn_complete:on_turn_complete:payload-42"
            );
            assert_eq!(outcome.stderr, "");
            assert_eq!(outcome.event, "on_turn_complete");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn nonzero_exit_reports_failure() {
        let dir = test_dir("unix-exit");
        write_config(&dir, r#"{"on_error":["printf 'bad' >&2; exit 7"]}"#);
        let outcomes = run_event(&dir, "on_error", "{}");
        assert_eq!(outcomes.len(), 1);
        if let Some(outcome) = outcomes.first() {
            assert!(!outcome.ok);
            assert_eq!(outcome.exit_code, Some(7));
            assert!(!outcome.timed_out);
            assert_eq!(outcome.stdout, "");
            assert_eq!(outcome.stderr, "bad");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn timeout_kills_command_and_reports_timed_out() {
        let dir = test_dir("unix-timeout");
        // Ten minutes of sleep against a 30 ms timeout: returning at all proves the timeout fires.
        let outcome = run_shell_command(&dir, "sleep 600", "slow", "", Duration::from_millis(30));
        assert!(outcome.timed_out);
        assert!(!outcome.ok);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn background_child_holding_the_pipe_does_not_stall_the_hook() {
        let dir = test_dir("unix-bg");
        // The background child lives for ten minutes: the hook must return at the shell's exit, not at the
        // pipe's EOF, and not by running into the (generous) timeout.
        let outcome = run_shell_command(
            &dir,
            "echo hi; sleep 600 &",
            "bg",
            "",
            Duration::from_secs(60),
        );
        assert!(outcome.ok, "hook exited zero: {outcome:?}");
        assert_eq!(outcome.exit_code, Some(0));
        assert!(!outcome.timed_out, "hook ran into the timeout: {outcome:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn hook_output_is_capped_for_real_commands() {
        let dir = test_dir("unix-cap");
        let outcome = run_shell_command(
            &dir,
            "head -c 100000 /dev/zero | tr '\\0' 'a'",
            "cap",
            "",
            Duration::from_secs(60),
        );
        assert!(outcome.ok);
        assert_eq!(outcome.stdout.len(), MAX_OUTPUT_BYTES);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_background_job_is_killed_when_the_hook_finishes() {
        let dir = test_dir("hook-bg");
        let pidfile = dir.join("bg.pid");
        let config = format!(
            r#"{{"on_turn_complete":["sleep 600 & echo $! > '{}'; echo hi"]}}"#,
            pidfile.display()
        );
        write_config(&dir, &config);
        let outcomes = run_event(&dir, "on_turn_complete", "{}");
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].ok, "{:?}", outcomes[0]);
        assert!(outcomes[0].stdout.contains("hi"), "{:?}", outcomes[0]);
        let pid = fs::read_to_string(&pidfile)
            .unwrap_or_default()
            .trim()
            .to_owned();
        assert!(!pid.is_empty(), "background pid missing");
        let alive = || {
            Command::new("kill")
                .args(["-0", &pid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while alive() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!alive(), "hook background child {pid} leaked");
    }
}

#[cfg(test)]
mod legacy_workspace_tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_hearth_hooks_apply_only_when_lumen_has_none() {
        let root =
            lumen_core::testutil::TestDir::with_prefix("lumen-hooks-legacy", "hooks").canonical();
        let cwd = root.join("repo");
        let data = root.join("data");
        assert!(fs::create_dir_all(cwd.join(".hearth")).is_ok());
        assert!(
            fs::write(
                cwd.join(".hearth").join("hooks.json"),
                r#"{"on_turn_complete":["echo legacy"]}"#
            )
            .is_ok()
        );
        assert_eq!(hooks_file(&cwd), cwd.join(".hearth").join("hooks.json"));
        let pending = pending_trust(&data, &cwd).expect("legacy hooks offered for trust");
        assert!(pending.files[0].0.ends_with(".hearth/hooks.json"));
        assert!(trust(&data, &pending).is_ok());
        assert_eq!(
            event_commands(&data, &cwd, "on_turn_complete"),
            ["echo legacy"]
        );

        assert!(fs::create_dir_all(cwd.join(".lumen")).is_ok());
        assert!(
            fs::write(
                cwd.join(".lumen").join("hooks.json"),
                r#"{"on_turn_complete":["echo current"]}"#
            )
            .is_ok()
        );
        assert_eq!(hooks_file(&cwd), cwd.join(".lumen").join("hooks.json"));
        // The new .lumen file is untrusted and the legacy file is no longer read.
        assert!(event_commands(&data, &cwd, "on_turn_complete").is_empty());
    }
}
