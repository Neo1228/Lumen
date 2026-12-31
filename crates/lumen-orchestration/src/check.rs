//! Running a gate's check command the way an agent's own command runs: the administrator policy
//! may refuse it, the workspace's trusted hook gates may deny it, and it is confined at the
//! command sandbox level the user chose. Whatever cannot be enforced fails the check.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumen_common::sandbox::{self, Level, Policy};
use lumen_workspace::hook_gate::{GateCall, HookGate, Verdict, main_checkout};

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

/// The trusted gates that apply to a command in `cwd`: its own, and those of the repository it
/// is a worktree of, so that a task's worktree does not escape them.
fn gates(data_dir: &Path, cwd: &Path) -> Vec<HookGate> {
    let mut found = vec![HookGate::load(data_dir, cwd)];
    if let Some(main) = main_checkout(cwd) {
        found.push(HookGate::load(data_dir, &main).restrictions_only());
    }
    found.retain(HookGate::is_active);
    found
}

/// The process for `program args` in `cwd`, behind the sandbox when a level is chosen.
fn prepare(data_dir: &Path, cwd: &Path, program: &str, args: &[String]) -> Result<Command, String> {
    // A check that starts an agent CLI obeys the policy for agents too.
    let flags = lumen_common::admin_policy::current().check_agent_command(program, args)?;
    let args: Vec<OsString> = args.iter().chain(&flags).map(OsString::from).collect();
    let program = lumen_common::host::program(lumen_common::proc::resolve_program(program));
    let level = sandbox::load_level(data_dir);
    let mut command = if level == Level::Off {
        let mut command = lumen_common::proc::command(program);
        command.args(args);
        command
    } else {
        let home = lumen_common::host::home_dir()
            .ok_or_else(|| sandbox::refusal("the home folder is unknown"))?;
        let mut policy = Policy::new(cwd, &home, data_dir, &[], level != Level::Offline)?;
        policy.seal(&sandbox::secret_root()?, None);
        let wrapped = sandbox::confine(program.as_os_str(), &args, &policy)?;
        let mut command = lumen_common::proc::command(wrapped.program);
        command.args(wrapped.args).env("TMPDIR", &policy.tmpdir);
        command
    };
    command.current_dir(cwd);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    Ok(command)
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
    program: String,
    line: String,
    cwd: PathBuf,
    gates: Vec<HookGate>,
}

impl Check {
    /// Ask the policy and the hooks about `command` (argv, no shell) in `cwd`. `cancel` ends a
    /// hook that runs.
    pub(crate) fn prepare(
        data_dir: &Path,
        command: &[String],
        cwd: &Path,
        cancel: &AtomicBool,
    ) -> Result<Self, CheckResult> {
        let Some((program, args)) = command.split_first() else {
            return Err(CheckResult::refused("empty gate command".to_owned()));
        };
        let line = command_line(command);
        lumen_common::admin_policy::current()
            .check_tool(TOOL, Some(&line))
            .map_err(CheckResult::refused)?;
        let gates = gates(data_dir, cwd);
        let arguments = serde_json::json!({ "command": line });
        for gate in &gates {
            match gate.before_tool(call(&arguments), cwd, cancel) {
                Verdict::Allow => {}
                Verdict::Deny(reason) => return Err(CheckResult::refused(reason)),
                // Nobody is at hand to ask while a gate runs.
                Verdict::Ask(reason) => {
                    return Err(CheckResult::refused(format!(
                        "a hook wants a person to allow this command, so it did not run: {reason}"
                    )));
                }
            }
        }
        let prepared = prepare(data_dir, cwd, program, args).map_err(CheckResult::refused)?;
        Ok(Self {
            command: prepared,
            program: program.clone(),
            line,
            cwd: cwd.to_path_buf(),
            gates,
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
            line: self.line,
            cwd: self.cwd,
            gates: self.gates,
        })
    }
}

/// A started check command.
pub(crate) struct RunningCheck {
    launched: Launched,
    line: String,
    cwd: PathBuf,
    gates: Vec<HookGate>,
}

impl RunningCheck {
    pub(crate) fn id(&self) -> u32 {
        self.launched.id()
    }

    pub(crate) fn unreaped(&self) -> lumen_common::proc::Unreaped {
        self.launched.unreaped()
    }

    /// Wait for the end and let the hooks see what it printed. `cancel` ends a hook that runs.
    pub(crate) fn wait(
        self,
        timeout_secs: u64,
        cancel: &AtomicBool,
        stop: impl FnMut() -> bool,
    ) -> CheckResult {
        let timeout = (timeout_secs != 0).then(|| Duration::from_secs(timeout_secs));
        let mut stop = stop;
        let output = self.launched.wait(
            timeout,
            move || {
                if stop() { Watch::Stop } else { Watch::Go }
            },
        );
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
        for gate in &self.gates {
            if let Some(report) =
                gate.after_tool(call(&arguments), &text, !passed, &self.cwd, cancel)
            {
                text.push('\n');
                text.push_str(&report);
            }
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

fn call(arguments: &serde_json::Value) -> GateCall<'_> {
    GateCall {
        tool: TOOL,
        arguments,
        agent: "lumen",
        subagent: false,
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
        let mut child = prepare(&dir, &dir, "/usr/bin/env", &[]).expect("prepare");
        let out = child.output().expect("run env");
        assert_clean(&String::from_utf8_lossy(&out.stdout));
    }
}
