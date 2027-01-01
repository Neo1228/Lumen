//! Running a gate's check command the way an agent's own command runs: the administrator policy
//! may refuse it, the workspace's trusted hook gates may deny it, and it is confined at the
//! command sandbox level the user chose. Whatever cannot be enforced fails the check.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumen_common::sandbox::{self, Level, Policy};
use lumen_workspace::hook_gate::Verdict;
use lumen_workspace::tool_pipeline::{GateSet, Outcome, Pipeline, ToolCall};

use crate::agent::{Launched, Watch};
use crate::graph::{FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS};
use crate::model::clip;

/// How a check command is named to the policy and to hooks.
const TOOL: &str = "run_command";

/// The command as one shell-like line, so that rules written for command lines read it.
pub(crate) fn command_line(command: &[String]) -> String {
    command
        .iter()
        .map(|word| {
            let plain = !word.is_empty()
                && word
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || "-_./=:,+@%".contains(ch));
            if plain {
                word.clone()
            } else {
                format!("'{}'", word.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What judges a command in `cwd`, as for the calls of an agent there: the policy, the trusted
/// gates of the folder and of the repository it is a worktree of, and the plugins.
fn pipeline(data_dir: &Path, cwd: &Path, cancel: Arc<AtomicBool>) -> Pipeline {
    let gates = Arc::new(GateSet::load(data_dir, cwd, &[]));
    Pipeline::new(gates, "lumen", cancel).without_stop_checks()
}

/// The process for `program args` in `cwd`, behind the sandbox when a level is chosen, and
/// then also what the sandbox helper is to start.
fn prepare(
    data_dir: &Path,
    cwd: &Path,
    program: &str,
    args: &[String],
) -> Result<(Command, Option<Inside>), CheckResult> {
    // A check that starts an agent CLI obeys the policy for agents too.
    let flags = lumen_common::admin_policy::current()
        .check_agent_command(program, args)
        .map_err(CheckResult::refused)?;
    let args: Vec<OsString> = args.iter().chain(&flags).map(OsString::from).collect();
    let named = program;
    let program = lumen_common::host::program(lumen_common::proc::resolve_program(program));
    let level = sandbox::load_level(data_dir);
    let (mut command, mut confined) = if level == Level::Off {
        let mut command = lumen_common::proc::agent_command(program);
        command.args(args);
        (command, None)
    } else {
        // Behind the helper a missing program would look like a check that failed.
        if let Some(why) = cannot_start(cwd, &program) {
            return Err(CheckResult::unstarted(format!(
                "cannot start check command '{named}': {why}"
            )));
        }
        let confined = confine(data_dir, cwd, &program, &args, level)?;
        let mut command = lumen_common::proc::confined_command(confined.helper.program)
            .map_err(CheckResult::unstarted)?;
        command
            .args(confined.helper.args)
            .env("TMPDIR", confined.tmpdir);
        let inside = Inside {
            token: confined.token,
            hold: confined.helper.hold,
        };
        (command, Some(inside))
    };
    command.current_dir(cwd);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    if let Some(inside) = &mut confined {
        inside.hold.complete(&mut command);
    }
    Ok((command, confined))
}

/// What belongs to a command that runs in the sandbox.
struct Inside {
    /// The token of the launch inside it.
    token: Option<String>,
    /// Kept until the command has ended.
    hold: sandbox::Hold,
}

/// The sandbox helper's command line, the temporary folder of the policy and the token of the
/// launch inside.
struct Confinement {
    helper: sandbox::Confined,
    tmpdir: PathBuf,
    token: Option<String>,
}

fn confine(
    data_dir: &Path,
    cwd: &Path,
    program: &Path,
    args: &[OsString],
    level: Level,
) -> Result<Confinement, CheckResult> {
    let home = lumen_common::host::home_dir()
        .ok_or_else(|| CheckResult::refused(sandbox::refusal("the home folder is unknown")))?;
    let mut policy = Policy::new(cwd, &home, data_dir, &[], level != Level::Offline)
        .map_err(CheckResult::refused)?;
    let secrets = sandbox::secret_root().map_err(CheckResult::refused)?;
    policy.seal(&secrets, None);
    // Inside, the launcher starts the command and says when it cannot.
    let reporter = lumen_common::proc::exec_reporter(&policy.tmpdir, program.as_os_str(), args)
        .map_err(CheckResult::unstarted)?;
    let (helper, token) = match reporter {
        Some(reporter) => (
            sandbox::confine(reporter.program.as_os_str(), &reporter.args, &policy),
            Some(reporter.token),
        ),
        None => (sandbox::confine(program.as_os_str(), args, &policy), None),
    };
    Ok(Confinement {
        helper: helper.map_err(CheckResult::refused)?,
        tmpdir: policy.tmpdir,
        token,
    })
}

/// Why `program`, a path or a name, cannot be started from `cwd`, when that is to be seen.
fn cannot_start(cwd: &Path, program: &Path) -> Option<&'static str> {
    if program.components().count() < 2 && !program.is_absolute() {
        // A name: `resolve_program` gives its path when it is on `PATH`.
        return lumen_common::proc::find_program(program.to_str()?)
            .is_none()
            .then_some("no such program");
    }
    let path = cwd.join(program);
    if lumen_common::proc::is_program(&path) {
        None
    } else if path.exists() {
        Some("not a program that may run")
    } else {
        Some("No such file or directory")
    }
}

/// What one run of a check command came to.
#[derive(Clone, Debug, Default)]
pub(crate) struct CheckResult {
    pub(crate) passed: bool,
    /// The command could not be started at all, which says nothing about the work.
    pub(crate) unstarted: bool,
    pub(crate) code: Option<i32>,
    pub(crate) timed_out: bool,
    pub(crate) output: String,
}

impl CheckResult {
    fn refused(why: String) -> Self {
        Self {
            output: why,
            ..Self::default()
        }
    }

    fn unstarted(why: String) -> Self {
        Self {
            unstarted: true,
            ..Self::refused(why)
        }
    }

    /// The command, how it ended and what it printed, for a person and for the next attempt.
    pub(crate) fn report(&self, command: &[String]) -> String {
        let end = if self.timed_out {
            "timed out".to_owned()
        } else {
            self.code
                .map_or_else(|| "no exit code".to_owned(), |code| format!("exit {code}"))
        };
        format!("$ {}\n{end}\n{}", command_line(command), self.output)
    }
}

/// A check command that the policy and the hooks let run, with its process ready to start.
/// Prepared on the thread that asks, started and awaited on any.
pub(crate) struct Check {
    command: Command,
    /// With the sandbox on.
    confined: Option<Inside>,
    program: String,
    line: String,
    cwd: PathBuf,
    pipeline: Pipeline,
}

impl Check {
    /// Ask the policy and the hooks about `command` (argv, no shell) in `cwd`. `cancel` ends a
    /// hook that runs, also one that runs after the command.
    pub(crate) fn prepare(
        data_dir: &Path,
        command: &[String],
        cwd: &Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, CheckResult> {
        let Some((program, args)) = command.split_first() else {
            return Err(CheckResult::refused("empty gate command".to_owned()));
        };
        let line = command_line(command);
        let pipeline = pipeline(data_dir, cwd, cancel);
        match pipeline.admit(&call(&serde_json::json!({ "command": line }), cwd)) {
            Verdict::Allow => {}
            Verdict::Deny(reason) => return Err(CheckResult::refused(reason)),
            // Nobody is at hand to ask while a gate runs.
            Verdict::Ask(reason) => {
                return Err(CheckResult::refused(format!(
                    "a hook wants a person to allow this command, so it did not run: {reason}"
                )));
            }
        }
        let (prepared, confined) = prepare(data_dir, cwd, program, args)?;
        Ok(Self {
            command: prepared,
            confined,
            program: program.clone(),
            line,
            cwd: cwd.to_path_buf(),
            pipeline,
        })
    }

    /// Start the process.
    pub(crate) fn spawn(self) -> Result<RunningCheck, CheckResult> {
        let launched = Launched::spawn(self.command).map_err(|err| {
            CheckResult::unstarted(format!(
                "cannot start check command '{}': {err}",
                self.program
            ))
        })?;
        Ok(RunningCheck {
            launched,
            confined: self.confined,
            line: self.line,
            cwd: self.cwd,
            pipeline: self.pipeline,
        })
    }
}

/// A started check command.
pub(crate) struct RunningCheck {
    launched: Launched,
    confined: Option<Inside>,
    line: String,
    cwd: PathBuf,
    pipeline: Pipeline,
}

impl RunningCheck {
    pub(crate) fn id(&self) -> u32 {
        self.launched.id()
    }

    pub(crate) fn unreaped(&self) -> lumen_common::proc::Unreaped {
        self.launched.unreaped()
    }

    /// Wait for the end and let the hooks see what it printed.
    pub(crate) fn wait(self, timeout_secs: u64, stop: impl FnMut() -> bool) -> CheckResult {
        let timeout = (timeout_secs != 0).then(|| Duration::from_secs(timeout_secs));
        let mut stop = stop;
        let output = self.launched.wait(
            timeout,
            move || {
                if stop() { Watch::Stop } else { Watch::Go }
            },
        );
        let token = self
            .confined
            .as_ref()
            .and_then(|inside| inside.token.as_deref());
        let failed = match token {
            Some(token) => lumen_common::proc::exec_failure(output.code, &output.stderr, token),
            None => lumen_common::proc::launch_failure(output.code, &output.stderr),
        };
        if let Some(why) = failed {
            return CheckResult::unstarted(format!("cannot start check command {why}"));
        }
        let passed = output.ok();
        let mut text = output.stdout.trim().to_owned();
        let err = output.stderr.trim();
        if !err.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(err);
        }
        let arguments = serde_json::json!({ "command": self.line });
        let outcome = Outcome {
            result: &text,
            failed: !passed,
        };
        let report = self.pipeline.settle(&call(&arguments, &self.cwd), &outcome);
        if let Some(checks) = report.checks {
            text.push('\n');
            text.push_str(&checks);
        }
        CheckResult {
            passed,
            unstarted: false,
            code: output.code,
            timed_out: output.timed_out,
            output: clip(text.trim(), FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS),
        }
    }
}

fn call<'a>(arguments: &'a serde_json::Value, cwd: &'a Path) -> ToolCall<'a> {
    ToolCall {
        agent: "lumen",
        subagent: false,
        name: TOOL,
        args: arguments,
        paths: &[],
        root: cwd,
    }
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
    fn a_check_command_gets_no_lumen_secret() {
        if rerun_with_secrets("a_check_command_gets_no_lumen_secret") {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "check");
        let (mut child, _) = prepare(&dir, &dir, "/usr/bin/env", &[]).expect("prepare");
        let out = child.output().expect("run env");
        assert_clean(&String::from_utf8_lossy(&out.stdout));
    }
}
