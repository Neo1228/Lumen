//! Running a gate's check command the way an agent's own command runs: the administrator policy
//! may refuse it, the workspace's trusted hook gates may deny it, and it is confined at the
//! command sandbox level the user chose. Whatever cannot be enforced fails the check.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumen_common::sandbox::{self, Level, Policy};
use lumen_workspace::hook_gate::{GateCall, HookGate, Verdict, main_checkout};

use crate::agent::Launched;
use crate::model::truncate;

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
        policy.seal(&sandbox::secret_root(), None);
        let wrapped = sandbox::confine(program.as_os_str(), &args, &policy)?;
        let mut command = lumen_common::proc::command(wrapped.program);
        command.args(wrapped.args).env("TMPDIR", &policy.tmpdir);
        command
    };
    command.current_dir(cwd);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    Ok(command)
}

/// Run `command` (argv, no shell) in `cwd`. Returns whether it exited zero and what it printed,
/// or why it did not run. `started` is told the process id before the wait.
pub(crate) fn run_check(
    data_dir: &Path,
    command: &[String],
    cwd: &Path,
    timeout_secs: u64,
    started: impl FnOnce(u32),
    stop: impl FnMut() -> bool,
) -> (bool, String) {
    let Some((program, args)) = command.split_first() else {
        return (false, "empty gate command".to_owned());
    };
    let line = command_line(command);
    if let Err(reason) = lumen_common::admin_policy::current().check_tool(TOOL, Some(&line)) {
        return (false, reason);
    }
    let cancel = AtomicBool::new(false);
    let arguments = serde_json::json!({ "command": line });
    let call = GateCall {
        tool: TOOL,
        arguments: &arguments,
        agent: "lumen",
        subagent: false,
    };
    let gates = gates(data_dir, cwd);
    for gate in &gates {
        match gate.before_tool(call, cwd, &cancel) {
            Verdict::Allow => {}
            Verdict::Deny(reason) => return (false, reason),
            // Nobody is at hand to ask while a gate runs.
            Verdict::Ask(reason) => {
                return (
                    false,
                    format!(
                        "a hook wants a person to allow this command, so it did not run: {reason}"
                    ),
                );
            }
        }
    }
    let prepared = match prepare(data_dir, cwd, program, args) {
        Ok(prepared) => prepared,
        Err(reason) => return (false, reason),
    };
    let timeout = (timeout_secs != 0).then(|| Duration::from_secs(timeout_secs));
    let run = Launched::spawn(prepared, program).map(|launched| {
        started(launched.id());
        launched.wait(timeout, stop)
    });
    let (passed, mut text) = match run {
        Ok(output) => {
            let mut text = output.stdout.trim().to_owned();
            let err = output.stderr.trim();
            if !err.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(err);
            }
            if output.timed_out {
                text.push_str("\ntimed out");
            }
            (output.ok(), text)
        }
        Err(err) => (false, err),
    };
    for gate in &gates {
        if let Some(report) = gate.after_tool(call, &text, !passed, cwd, &cancel) {
            text.push('\n');
            text.push_str(&report);
        }
    }
    (passed, truncate(text.trim(), 2_000))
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
