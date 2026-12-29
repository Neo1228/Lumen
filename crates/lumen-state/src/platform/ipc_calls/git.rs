//! Read-only git calls over IPC.

use super::*;

impl State {
    pub(super) fn run_git_args(&self, args: &[&str]) -> Result<String, RpcError> {
        use lumen_common::proc::{CaptureLimits, WaitOutcome, capture};
        // An external client's request runs on the window thread: bound it, and never let git
        // prompt on a terminal that is not there.
        let mut child = lumen_common::proc::command("git")
            .current_dir(&self.ws.cwd)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        let captured = capture(
            &mut child,
            CaptureLimits {
                timeout: Duration::from_secs(10),
                max_bytes: 16 * 1024 * 1024,
                grace: Duration::from_secs(1),
                timeout_grace: Duration::from_millis(200),
            },
        );
        match captured.outcome {
            WaitOutcome::Exited(status) if status.success() => {
                Ok(String::from_utf8_lossy(&captured.stdout).into_owned())
            }
            WaitOutcome::Exited(_) => Err(RpcError::new(
                "git_failed",
                String::from_utf8_lossy(&captured.stderr).trim().to_owned(),
            )),
            WaitOutcome::TimedOut => Err(RpcError::new("git_failed", "git timed out")),
            WaitOutcome::Failed(err) => Err(RpcError::new("io", err.to_string())),
        }
    }

    pub(super) fn ipc_git(&self, args: &[&str]) -> Reply {
        let text = self.run_git_args(args)?;
        let lines: Vec<&str> = text.lines().collect();
        Ok(json!({ "output": text, "lines": lines }))
    }

    pub(super) fn ipc_git_diff(&self, params: &Value) -> Reply {
        let mut args = vec!["diff", "--no-color"];
        if params
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            args.push("--staged");
        }
        if let Some(path) = params.get("path").and_then(Value::as_str) {
            args.push("--");
            args.push(path);
        }
        let text = self.run_git_args(&args)?;
        Ok(json!({ "diff": text }))
    }

    pub(super) fn ipc_git_log(&self, params: &Value) -> Reply {
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 200);
        let limit = limit.to_string();
        let text = self.run_git_args(&["log", "-n", &limit, "--oneline", "--no-color"])?;
        Ok(json!({ "commits": text.lines().collect::<Vec<_>>() }))
    }
}
