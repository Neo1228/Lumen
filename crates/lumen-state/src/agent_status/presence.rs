//! Foreground-process fallback: which agent CLI (if any) runs in a terminal's foreground.
//!
//! Headless one-shot invocations (`claude -p`, `codex exec`, ...) are excluded: they are not an
//! interactive agent pane. On unix the terminal's foreground process group comes from the
//! shell's tty (`/proc/<pid>/stat` on Linux, `ps -o tpgid=` on macOS) and the group leader's
//! command line is read from `/proc` or `ps`. Windows returns no process, and the title channel
//! remains the fallback there.

/// Foreground process of a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForegroundProcess {
    pub pid: u32,
    pub argv: Vec<String>,
}

/// Known agent CLI ids by executable name.
const CLI_NAMES: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("codex", "codex"),
    ("gemini", "gemini"),
    ("opencode", "opencode"),
    ("opencode2", "opencode2"),
    ("cursor-agent", "cursor-agent"),
    ("copilot", "copilot"),
    ("droid", "droid"),
    ("aider", "aider"),
    ("goose", "goose"),
    ("amp", "amp"),
    ("qwen", "qwen-code"),
    ("qodercli", "qoder"),
    ("qoderclicn", "qoder-cn"),
    ("kiro-cli", "kiro"),
    ("kimi", "kimi"),
    ("grok", "grok"),
    ("agy", "antigravity"),
    ("crush", "crush"),
    ("kilo", "kilo"),
    ("cline", "cline"),
    ("devin", "devin"),
    ("hermes", "hermes"),
    ("dsh", "dsh"),
    ("jcode", "jcode"),
    ("muse", "muse"),
    ("zcode", "zcode"),
    ("codebuddy", "codebuddy"),
    ("openclaude", "openclaude"),
    ("autohand", "autohand"),
    ("mimo", "mimo-code"),
    ("mcode", "minimax-code"),
];

fn basename(arg: &str) -> &str {
    let trimmed = arg.trim_matches(|c| c == '"' || c == '\'');
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .or_else(|| name.strip_suffix(".bat"))
        .or_else(|| name.strip_suffix(".ps1"))
        .unwrap_or(name)
}

fn match_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower == "omp" {
        return Some("omp");
    }
    CLI_NAMES
        .iter()
        .find(|(cli, _)| *cli == lower)
        .map(|(_, id)| *id)
}

fn is_headless(id: &str, argv: &[String]) -> bool {
    let args = &argv[1.min(argv.len())..];
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let subcommand = args.first().map(String::as_str).unwrap_or("");
    match id {
        "claude" | "openclaude" => {
            has("-p") || has("--print") || has("--output-format") && has("--input-format")
        }
        "codex" => subcommand == "exec",
        "gemini" => has("-p") || has("--prompt") && args.iter().any(|arg| arg == "--output-format"),
        "opencode" | "opencode2" => subcommand == "run",
        "cursor-agent" => has("-p") || has("--print"),
        "copilot" => has("-p") || has("--prompt"),
        "qwen" => has("-p") || has("--prompt"),
        "amp" => has("-x") || has("--execute"),
        "aider" => has("--message") || has("--yes"),
        "goose" => subcommand == "run",
        "grok" => subcommand == "run" || has("--prompt"),
        _ => false,
    }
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
    let id = match_name(first)?;
    let rest: Vec<String> = argv[index..].to_vec();
    if is_headless(id, &rest) {
        return None;
    }
    Some(id)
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

#[cfg(all(unix, not(target_os = "linux")))]
fn ps_output(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("ps")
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

/// The agent CLI in the terminal's foreground, when one is recognised.
pub fn foreground_agent(shell_pid: u32) -> Option<(&'static str, u32)> {
    let process = foreground_process(shell_pid)?;
    let id = agent_from_argv(&process.argv)?;
    Some((id, process.pid))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn ignores_non_agents() {
        assert_eq!(agent_from_argv(&argv(&["bash"])), None);
        assert_eq!(agent_from_argv(&argv(&["git", "status"])), None);
        assert_eq!(agent_from_argv(&[]), None);
    }
}
