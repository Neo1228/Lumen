//! Foreground-process fallback: which agent CLI (if any) runs in a terminal's foreground.
//!
//! Headless one-shot invocations (`claude -p`, `codex exec`, ...) are excluded: they are not an
//! interactive agent pane. On unix the terminal's foreground process group comes from the
//! shell's tty (`/proc/<pid>/stat` on Linux, `ps -o tpgid=` on macOS) and the group leader's
//! command line is read from `/proc` or `ps`. Windows returns no process, and the title channel
//! remains the fallback there.

use crate::agents::{AGENT_HOOKS, AgentHooks, Args};

/// Foreground process of a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForegroundProcess {
    pub pid: u32,
    pub argv: Vec<String>,
}

fn basename(arg: &str) -> &str {
    let trimmed = arg.trim_matches(|c| c == '"' || c == '\'');
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .or_else(|| name.strip_suffix(".bat"))
        .or_else(|| name.strip_suffix(".ps1"))
        .unwrap_or(name)
}

fn match_name(name: &str) -> Option<&'static AgentHooks> {
    let lower = name.to_ascii_lowercase();
    AGENT_HOOKS
        .iter()
        .find(|row| row.cli_names.contains(&lower.as_str()))
}

/// Recognise an agent CLI from its argv, excluding headless one-shot invocations.
pub fn agent_from_argv(argv: &[String]) -> Option<&'static str> {
    if argv.is_empty() {
        return None;
    }
    let mut first = basename(&argv[0]);
    let mut index = 0usize;
    // Unwrap common launchers (`node /path/claude`, `env FOO=1 claude`, `npx claude`).
    while matches!(
        first.to_ascii_lowercase().as_str(),
        "node" | "bun" | "deno" | "sh" | "bash" | "zsh" | "env" | "npx" | "command"
    ) {
        index += 1;
        let next = argv.get(index)?.as_str();
        if first == "env" && next.contains('=') {
            continue;
        }
        if next.starts_with('-') {
            continue;
        }
        first = basename(next);
        if index > 6 {
            return None;
        }
    }
    let agent = match_name(first)?;
    let args = argv.get(index + 1..).unwrap_or_default();
    if (agent.headless)(&Args(args)) {
        return None;
    }
    Some(agent.id)
}

/// Whether one of the processes `pids` is an agent CLI, one-shot invocations included. Where the
/// system does not tell, no process is.
#[must_use]
pub fn agent_among(pids: &[u32]) -> bool {
    #[cfg(unix)]
    {
        let list: Vec<String> = pids.iter().map(u32::to_string).collect();
        ps_output(&["-o", "args=", "-p", &list.join(",")])
            .is_some_and(|table| table.lines().any(names_agent))
    }
    #[cfg(not(unix))]
    {
        let _ = pids;
        false
    }
}

/// Whether a command line starts an agent CLI, by itself or through a launcher.
#[cfg(unix)]
fn names_agent(line: &str) -> bool {
    line.split_whitespace()
        .take(3)
        .any(|word| match_name(basename(word)).is_some())
}

/// Read the foreground process of a terminal's shell process group.
#[cfg(target_os = "linux")]
pub fn foreground_process(shell_pid: u32) -> Option<ForegroundProcess> {
    let stat = std::fs::read_to_string(format!("/proc/{shell_pid}/stat")).ok()?;
    let after_comm = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    // Fields after `(comm)`: state, ppid, pgrp, session, tty_nr, tpgid.
    let tpgid = fields
        .get(5)
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(0);
    let pid = if tpgid > 0 {
        u32::try_from(tpgid).ok()?
    } else {
        shell_pid
    };
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let argv: Vec<String> = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect();
    if argv.is_empty() {
        return None;
    }
    Some(ForegroundProcess { pid, argv })
}

/// Read the foreground process of a terminal's shell process group (macOS and other unix).
#[cfg(all(unix, not(target_os = "linux")))]
pub fn foreground_process(shell_pid: u32) -> Option<ForegroundProcess> {
    let tpgid = ps_output(&["-o", "tpgid=", "-p", &shell_pid.to_string()])?
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| *value > 0)? as u32;
    let output = ps_output(&["-o", "pid=,args=", "-p", &tpgid.to_string()])?;
    let line = output.trim();
    let (pid_text, args) = line.split_once(char::is_whitespace)?;
    let pid = pid_text.trim().parse::<u32>().ok()?;
    // `ps` prints args without quoting; recognize and keep the tokens as one command line.
    let argv: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
    if argv.is_empty() {
        return None;
    }
    Some(ForegroundProcess { pid, argv })
}

#[cfg(unix)]
fn ps_output(args: &[&str]) -> Option<String> {
    let output = lumen_common::proc::command("ps")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Windows has no portable foreground-group lookup through std; title hooks remain the fallback.
#[cfg(not(unix))]
pub fn foreground_process(_shell_pid: u32) -> Option<ForegroundProcess> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_command_line_names_its_agent() {
        for line in [
            "claude -p hi",
            "node /opt/bin/codex exec",
            "/bin/sh -c claude",
        ] {
            assert!(names_agent(line), "{line}");
        }
        for line in ["-zsh", "/usr/bin/vim src/main.rs", "cargo test", ""] {
            assert!(!names_agent(line), "{line}");
        }
        assert!(!agent_among(&[1]));
    }

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn recognizes_interactive_agents() {
        assert_eq!(agent_from_argv(&argv(&["claude"])), Some("claude"));
        assert_eq!(
            agent_from_argv(&argv(&["/opt/homebrew/bin/codex"])),
            Some("codex")
        );
        assert_eq!(
            agent_from_argv(&argv(&["node", "/usr/lib/claude", "--resume"])),
            Some("claude")
        );
        assert_eq!(agent_from_argv(&argv(&["gemini", "-i"])), Some("gemini"));
    }

    #[test]
    fn excludes_headless_one_shot_invocations() {
        assert_eq!(agent_from_argv(&argv(&["claude", "-p", "hello"])), None);
        assert_eq!(agent_from_argv(&argv(&["claude", "--print"])), None);
        assert_eq!(agent_from_argv(&argv(&["codex", "exec", "task"])), None);
        assert_eq!(agent_from_argv(&argv(&["opencode", "run", "task"])), None);
        assert_eq!(agent_from_argv(&argv(&["gemini", "-p", "hello"])), None);
        assert_eq!(agent_from_argv(&argv(&["amp", "-x", "task"])), None);
    }
}
