//! Read-only git calls over IPC.
//!
//! A forwarded call is answered by a worker that owns the reply, so a slow repository never
//! holds the window thread. `ipc_dispatch`, which the headless MCP fallback calls directly,
//! runs the same read on the calling thread.

use super::*;

/// Which git call was asked for, with everything it needs from the state.
pub(super) struct GitRead {
    cwd: PathBuf,
    args: Vec<String>,
    shape: Shape,
}

#[derive(Clone, Copy)]
enum Shape {
    Output,
    Diff,
    Log,
}

impl GitRead {
    /// The read behind `method`; `None` when it is not a git method.
    pub(super) fn parse(cwd: &Path, method: &str, params: &Value) -> Option<Self> {
        let words = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect();
        let (args, shape): (Vec<String>, _) = match method {
            "git.status" => (words(&["status", "--porcelain=v1", "-b"]), Shape::Output),
            "git.branches" => (words(&["branch", "-a", "--no-color"]), Shape::Output),
            "git.diff" => {
                let mut args: Vec<String> = words(&["diff", "--no-color"]);
                if params
                    .get("staged")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    args.push("--staged".to_owned());
                }
                if let Some(path) = params.get("path").and_then(Value::as_str) {
                    args.push("--".to_owned());
                    args.push(path.to_owned());
                }
                (args, Shape::Diff)
            }
            "git.log" => {
                let limit = params
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .clamp(1, 200)
                    .to_string();
                (
                    words(&["log", "-n", &limit, "--oneline", "--no-color"]),
                    Shape::Log,
                )
            }
            _ => return None,
        };
        Some(Self {
            cwd: cwd.to_path_buf(),
            args,
            shape,
        })
    }

    /// Run git and shape the answer. Blocks for up to the capture limits.
    pub(super) fn run(&self) -> Reply {
        let text = self.stdout_text()?;
        Ok(match self.shape {
            Shape::Output => {
                let lines: Vec<&str> = text.lines().collect();
                json!({ "output": text, "lines": lines })
            }
            Shape::Diff => json!({ "diff": text }),
            Shape::Log => json!({ "commits": text.lines().collect::<Vec<_>>() }),
        })
    }

    /// Off the window thread for forwarded calls (`serve_on_worker`); only the headless MCP
    /// fallback reaches it through `ipc_dispatch`.
    fn stdout_text(&self) -> Result<String, RpcError> {
        use lumen_common::proc::{CaptureLimits, WaitOutcome, capture};
        // An external client's request: bound it, and never let git prompt on a terminal that
        // is not there.
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        let mut child = lumen_common::proc::git_in(&self.cwd, &args)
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
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use std::time::Instant;

    use lumen_platform::ipc::Client;

    use super::*;

    fn git(root: &Path, args: &[&str]) {
        let status = lumen_common::proc::git_command()
            .current_dir(root)
            .args([
                "-c",
                "user.name=Mina Park",
                "-c",
                "user.email=mina@host.invalid",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    }

    /// A part of the configuration that comes slowly makes `git diff` slow, as a huge or remote
    /// repository is. Nothing the repository names may run for it.
    #[test]
    fn a_slow_git_call_does_not_hold_the_window_thread() {
        let dir = lumen_common::testutil::short_temp_dir();
        let repo = dir.join("r");
        std::fs::create_dir_all(&repo).expect("repo");
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "one\n").expect("write");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        std::fs::write(repo.join("a.txt"), "two\n").expect("write");
        let pipe = dir.join("slow-config");
        let made = lumen_common::proc::command("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());
        git(&repo, &["config", "diff.external", "echo ran; true"]);
        git(
            &repo,
            &["config", "include.path", pipe.to_str().expect("path")],
        );
        // Git waits at the pipe until somebody writes.
        let write_late = move || {
            std::thread::sleep(Duration::from_secs(2));
            while std::fs::write(&pipe, "[slow]\n\tpart = 1\n").is_ok() {
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        let mut state = State::new_with_data_dir(dir.join("d"));
        state.ws.cwd = repo;
        state.app.platform.ipc =
            lumen_platform::ipc::Server::start(&state.host.data_dir, "9.9.9").ok();
        assert!(state.app.platform.ipc.is_some());
        let data = state.host.data_dir.clone();
        let client = std::thread::spawn(move || {
            let mut client = Client::connect(&data).expect("connect");
            client.call("git.diff", json!({})).expect("diff")
        });
        let started = Instant::now();
        std::thread::spawn(write_late);
        let mut slowest = Duration::ZERO;
        while !client.is_finished() || !state.app.platform.ipc_workers.is_empty() {
            let tick = Instant::now();
            state.serve_ipc_calls();
            state.poll_ipc_workers();
            slowest = slowest.max(tick.elapsed());
            assert!(started.elapsed() < Duration::from_secs(30), "no reply");
            std::thread::sleep(Duration::from_millis(2));
        }
        let reply = client.join().expect("client thread");
        assert!(
            started.elapsed() >= Duration::from_secs(2),
            "git was not slow"
        );
        assert!(
            reply["diff"]
                .as_str()
                .is_some_and(|text| text.contains("+two") && !text.contains("ran")),
            "{reply}"
        );
        assert!(slowest < Duration::from_millis(200), "{slowest:?}");
        // Called directly (the headless MCP fallback) the answer comes back at once.
        let direct = state.ipc_dispatch("git.diff", &json!({})).expect("direct");
        assert_eq!(direct, reply);
    }
}
