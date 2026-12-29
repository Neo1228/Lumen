//! `process.run`: run one program the user listed, with an argument vector (no shell), a cleared
//! environment, bounded output and a hard timeout.

use super::host::{HostContext, HostError, HostResult, code, obj, opt_str_param, str_param};
use lumen_core::proc::{CaptureLimits, WaitOutcome, capture, spawn_group};
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

const MAX_ARGS: usize = 64;
const MAX_ARG_CHARS: usize = 4096;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_STDIN: usize = 1024 * 1024;
const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const MAX_TIMEOUT_MS: u64 = 120_000;

/// The few variables a spawned program gets, besides `LUMEN_PLUGIN_ID`.
const PASS_ENV: [&str; 6] = ["PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "SystemRoot"];

pub(super) fn run(ctx: &HostContext, params: &Value) -> HostResult {
    let program = str_param(params, "program", 256)?;
    if !ctx.scope_allows(super::caps::CapabilityKind::ProcessSpawn, &program) {
        return Err(HostError::new(
            code::DENIED,
            format!("the user has not allowed this plugin to run \"{program}\""),
        )
        .with_data(json!({"capability": "process:spawn", "program": program})));
    }
    let object = obj(params)?;
    let args = match object.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) if list.len() <= MAX_ARGS => list
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|text| text.chars().count() <= MAX_ARG_CHARS && !text.contains('\0'))
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| HostError::invalid("args: strings of at most 4096 characters"))?,
        Some(_) => return Err(HostError::invalid("args: an array of at most 64 strings")),
    };
    let stdin = opt_str_param(params, "stdin", MAX_STDIN)?;
    let timeout = Duration::from_millis(
        object
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_TIMEOUT_MS)
            .clamp(100, MAX_TIMEOUT_MS),
    );
    let cwd = cwd_for(ctx, params)?;
    let exe = if program.starts_with("./") {
        let dir = lumen_common::paths::canonicalize(&ctx.plugin_dir)
            .map_err(|err| HostError::failed(format!("plugin folder: {err}")))?;
        let path = lumen_common::paths::canonicalize(dir.join(&program))
            .map_err(|err| HostError::failed(format!("{program}: {err}")))?;
        if !path.starts_with(&dir) {
            return Err(HostError::new(
                code::DENIED,
                "that script is outside the plugin folder",
            ));
        }
        path
    } else {
        PathBuf::from(&program)
    };
    let mut command = lumen_common::proc::command(exe);
    command
        .args(&args)
        .current_dir(&cwd)
        .env_clear()
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in PASS_ENV {
        if let Some(value) = lumen_common::proc::login_env::var_os(name) {
            command.env(name, value);
        }
    }
    command.env("LUMEN_PLUGIN_ID", &ctx.plugin_id);
    let mut child = spawn_group(&mut command)
        .map_err(|err| HostError::failed(format!("could not start {program}: {err}")))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: MAX_OUTPUT,
            grace: Duration::from_millis(500),
            timeout_grace: Duration::from_millis(200),
        },
    );
    let (status, timed_out) = match captured.outcome {
        WaitOutcome::Exited(status) => (status.code(), false),
        WaitOutcome::TimedOut => (None, true),
        WaitOutcome::Failed(err) => return Err(HostError::failed(format!("wait failed: {err}"))),
    };
    Ok(json!({
        "status": status,
        "timedOut": timed_out,
        "stdout": String::from_utf8_lossy(&captured.stdout),
        "stderr": String::from_utf8_lossy(&captured.stderr),
        "truncated": captured.stdout_truncated || captured.stderr_truncated,
    }))
}

/// Working folder: the workspace (default) or the plugin's data folder, chosen by `cwd` root name.
fn cwd_for(ctx: &HostContext, params: &Value) -> Result<PathBuf, HostError> {
    let choice = opt_str_param(params, "cwd", 16)?;
    let dir = match choice.as_deref() {
        Some("plugin-data") => {
            std::fs::create_dir_all(ctx.store.dir())
                .map_err(|err| HostError::failed(format!("plugin data folder: {err}")))?;
            ctx.store.dir().to_path_buf()
        }
        None | Some("workspace") => ctx
            .workspace
            .clone()
            .unwrap_or_else(|| ctx.store.dir().to_path_buf()),
        Some(_) => return Err(HostError::invalid("cwd: workspace or plugin-data")),
    };
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir)
            .map_err(|err| HostError::failed(format!("working folder: {err}")))?;
    }
    Ok(dir)
}
