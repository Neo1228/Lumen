//! Bounded launch of a configured agent CLI: `program args... <prompt>`.
//!
//! No shell is involved: arguments are passed as an argv array. stdout and stderr are drained on
//! helper threads so a chatty child cannot deadlock on a full pipe, and the child is killed when
//! the timeout elapses.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::model::AgentConfig;

/// Most bytes kept from one stream.
const OUTPUT_LIMIT: usize = 1024 * 1024;
/// How often the wait loop checks for exit/timeout.
const POLL: Duration = Duration::from_millis(15);

/// Claude Code's variable for retrying without end.
pub(crate) const RETRY_WATCHDOG: &str = "CLAUDE_CODE_RETRY_WATCHDOG";

/// Result of one agent launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// What the backend reported; `None` for a command agent, which is not measured.
    pub usage: Option<crate::model::Usage>,
    /// The backend's session, where it keeps one.
    pub session: Option<crate::model::SessionRef>,
    /// The turn ended on a limit or a sign-in, which waits for its time or for a person.
    pub blocked: Option<AgentBlock>,
}

/// What a limit says about when it lifts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentBlock {
    /// Unix seconds; `None` when only a person can tell.
    pub until: Option<u64>,
}

/// How often a running agent asks whether its task was cancelled.
pub(crate) const STOP_POLL: Duration = Duration::from_millis(300);

impl AgentOutput {
    pub fn ok(&self) -> bool {
        !self.timed_out && self.code == Some(0)
    }
}

/// Environment variables given to a launched agent, as key/value pairs (not a full environment
/// copy; the child inherits the parent's environment plus these).
#[derive(Clone, Debug, Default)]
pub struct AgentEnv {
    pub vars: Vec<(String, String)>,
}

impl AgentEnv {
    pub fn set(mut self, key: &str, value: impl Into<String>) -> Self {
        self.vars.push((key.to_owned(), value.into()));
        self
    }
}

/// Run an agent synchronously with a timeout (`None`: wait until exit).
pub fn run_agent(
    config: &AgentConfig,
    prompt: &str,
    cwd: Option<&Path>,
    env: &AgentEnv,
    timeout: Option<Duration>,
) -> Result<AgentOutput, String> {
    run_agent_until(config, prompt, cwd, env, timeout, || false)
}

/// Like [`run_agent`], but also kills the agent and its descendants once `stop` returns true.
pub(crate) fn run_agent_until(
    config: &AgentConfig,
    prompt: &str,
    cwd: Option<&Path>,
    env: &AgentEnv,
    timeout: Option<Duration>,
    stop: impl FnMut() -> bool,
) -> Result<AgentOutput, String> {
    let mut stop = stop;
    Ok(
        launch_agent(config, prompt, cwd, env)?.wait(timeout, move || {
            if stop() { Watch::Stop } else { Watch::Go }
        }),
    )
}

/// Start the configured agent CLI without waiting for it.
pub(crate) fn launch_agent(
    config: &AgentConfig,
    prompt: &str,
    cwd: Option<&Path>,
    env: &AgentEnv,
) -> Result<Launched, String> {
    if config.program.trim().is_empty() {
        return Err("no agent program configured".to_owned());
    }
    let program = lumen_common::proc::resolve_program(&config.program);
    let mut command = lumen_common::proc::agent_command(lumen_common::host::program(program));
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    let flags =
        lumen_common::admin_policy::current().check_agent_command(&config.program, &config.args)?;
    command.args(&config.args).args(flags);
    if !prompt.is_empty() {
        command.arg(prompt);
    }
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    for (key, value) in &env.vars {
        command.env(key, value);
    }
    // With it Claude Code waits out a usage limit for as long as it takes, and the dispatch
    // hangs; without it the limit comes back and the task waits, holding nothing.
    command.env_remove(RETRY_WATCHDOG);
    Launched::spawn(command)
        .map_err(|err| format!("cannot start agent '{}': {err}", config.program.trim()))
}

/// What a waiting caller says about a running process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Watch {
    Go,
    /// It waits for a person: its time does not run.
    Waiting,
    /// End it.
    Stop,
}

/// A started process with its output being read.
pub(crate) struct Launched {
    child: Child,
    stdout: JoinHandle<String>,
    stderr: JoinHandle<String>,
    /// When it last wrote anything, in Unix seconds.
    heard: Arc<AtomicU64>,
    /// Its number for as long as it is not reaped, for a quit whose patience ran out.
    unreaped: lumen_common::proc::Unreaped,
    /// Ends the process and what it started when the driver dies.
    #[cfg(windows)]
    _job: Option<lumen_common::proc::Containment>,
}

impl Launched {
    /// Start `command` with captured output.
    pub(crate) fn spawn(mut command: Command) -> std::io::Result<Self> {
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        // Not the console's Ctrl+C (Windows): the engine ends what it starts, and an agent
        // that died beside it would look as if it had failed.
        lumen_common::proc::keep_from_console_interrupt(&mut command);
        // Own process group: a timeout takes down the agent's descendants too, which otherwise
        // keep the output pipes open and block the reader threads forever.
        let mut child = lumen_common::proc::spawn_group(&mut command)?;
        #[cfg(windows)]
        let job = lumen_common::proc::contain(&child);
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let heard = Arc::new(AtomicU64::new(0));
        let (out, err) = (Arc::clone(&heard), Arc::clone(&heard));
        Ok(Self {
            unreaped: lumen_common::proc::Unreaped::of(&child),
            child,
            stdout: thread::spawn(move || capture(stdout_pipe, &out)),
            stderr: thread::spawn(move || capture(stderr_pipe, &err)),
            heard,
            #[cfg(windows)]
            _job: job,
        })
    }

    /// When the process last wrote anything; 0 before it has.
    pub(crate) fn heard(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.heard)
    }

    /// The process id, which is also its process group on Unix.
    pub(crate) fn id(&self) -> u32 {
        self.child.id()
    }

    /// What tells whether the process id still is this process's.
    pub(crate) fn unreaped(&self) -> lumen_common::proc::Unreaped {
        self.unreaped.clone()
    }

    /// Wait for the end, ending the tree at the `timeout`, not counting the time it waits for
    /// a person, or once `watch` says to stop.
    pub(crate) fn wait(
        mut self,
        timeout: Option<Duration>,
        mut watch: impl FnMut() -> Watch,
    ) -> AgentOutput {
        let child = &mut self.child;
        // Every look at the child goes through this: see `Unreaped`.
        let unreaped = self.unreaped;
        let started = Instant::now();
        let mut timed_out = false;
        let mut killed = false;
        let mut asked = started;
        let mut waited = Duration::ZERO;
        let code = loop {
            match unreaped.try_wait(child) {
                Ok(Some(status)) => break status.code(),
                Ok(None) => {}
                Err(_) => break None,
            }
            if let Some(limit) = timeout
                && started.elapsed().saturating_sub(waited) >= limit
            {
                timed_out = true;
                killed = true;
            } else if asked.elapsed() >= STOP_POLL {
                match watch() {
                    Watch::Go => {}
                    Watch::Waiting => waited += asked.elapsed(),
                    Watch::Stop => killed = true,
                }
                asked = Instant::now();
            }
            if killed {
                let grace = lumen_common::proc::TERM_GRACE;
                lumen_common::proc::end_child_asking(child, grace, &mut |child| {
                    unreaped.running(child)
                });
                // The wait may block; from here on nobody else signals the number.
                unreaped.release();
                let _ = child.wait();
                break None;
            }
            thread::sleep(POLL);
        };
        if !killed {
            // Background processes the agent left behind would hold the pipes open.
            lumen_common::proc::kill_tree(child);
        }
        AgentOutput {
            code,
            stdout: self.stdout.join().unwrap_or_default(),
            stderr: self.stderr.join().unwrap_or_default(),
            timed_out,
            usage: None,
            session: None,
            blocked: None,
        }
    }
}

/// Drain a pipe, keeping the start and the end of what passes [`OUTPUT_LIMIT`] bytes: a log
/// says why it failed at its end.
fn capture(pipe: Option<impl Read>, heard: &AtomicU64) -> String {
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let mut kept = lumen_common::proc::Ends::new(OUTPUT_LIMIT);
    let mut buffer = [0_u8; 8_192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                kept.push(&buffer[..read]);
                heard.store(crate::store::now_secs(), Ordering::Relaxed);
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    kept.text()
}

/// Pull the first balanced JSON object or array out of agent output (which may wrap it in
/// prose or a Markdown code fence). Returns the raw JSON slice.
pub(crate) fn extract_json(output: &str) -> Option<&str> {
    let bytes = output.as_bytes();
    for (start, byte) in bytes.iter().enumerate() {
        if *byte != b'{' && *byte != b'[' {
            continue;
        }
        let mut stack: Vec<u8> = Vec::new();
        let mut in_string = false;
        let mut escaped = false;
        for (offset, ch) in bytes[start..].iter().enumerate() {
            let ch = *ch;
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == b'\\' {
                    escaped = true;
                } else if ch == b'"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                b'"' => in_string = true,
                b'{' => stack.push(b'}'),
                b'[' => stack.push(b']'),
                b'}' | b']' => {
                    if stack.pop() != Some(ch) {
                        break;
                    }
                    if stack.is_empty() {
                        let end = start + offset + 1;
                        return output.get(start..end);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a failed expect is a failed test")]
mod env_secret_tests {
    use super::*;

    /// Runs `test` of this module again in a process that holds planted Lumen secrets, standing
    /// in for Lumen; true in the process that only waits for it.
    fn rerun_with_secrets(test: &str) -> bool {
        const PROBE: &str = "LUMEN_ENV_PROBE";
        if lumen_common::proc::login_env::var_os(PROBE).is_some() {
            return false;
        }
        let module = module_path!()
            .split_once("::")
            .map_or("", |(_, module)| module);
        let out = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
            .args([&format!("{module}::{test}"), "--exact"])
            .env(PROBE, "1")
            .env("LUMEN_ASKPASS", "planted")
            .env("LUMEN_REMOTE_PASSWORD", "planted")
            .output()
            .expect("run the test binary");
        let report = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && report.contains("1 passed"),
            "{report}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        true
    }

    fn assert_clean(env: &str) {
        assert!(env.contains("PATH="), "{env}");
        assert!(
            !env.contains("=planted"),
            "a Lumen secret reached the child"
        );
    }

    #[test]
    fn an_orchestrated_agent_gets_no_lumen_secret() {
        if rerun_with_secrets("an_orchestrated_agent_gets_no_lumen_secret") {
            return;
        }
        let config = AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), "env".to_owned()],
        };
        let output = run_agent_until(&config, "", None, &AgentEnv::default(), None, || false)
            .expect("run sh");
        assert_clean(&output.stdout);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Test builds start no installed agent: the name is on many machines' PATH.
    #[test]
    fn an_installed_agent_is_not_started_by_a_test() {
        for name in ["claude", "codex", "/usr/bin/ssh"] {
            let config = AgentConfig {
                program: name.to_owned(),
                args: Vec::new(),
            };
            let started = run_agent(&config, "", None, &AgentEnv::default(), None);
            let refused = started.expect_err(name);
            assert!(refused.contains("cannot start agent"), "{name}: {refused}");
        }
    }
}
