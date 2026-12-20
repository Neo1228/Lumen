//! Claude Agent Teams compatibility layer: tmux argument parsing/formatting, the launch plan that
//! points Claude at the `tmux` shim and hands it a team token, and the shim scripts.
//!
//! The shim script runs `lumen agent-teams-tmux "$@"`; the host receives that request and drives
//! real terminal panes for `split-window`, `send-keys`, `list-panes` and the other tmux commands
//! Claude issues. The parsing and launch pieces are pure and tested here without processes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::spec::Platform;

/// Directory named in the synthetic `TMUX` environment variable.
pub const TEAMS_TMUX_DIR: &str = "/tmp/lumen-claude-agent-teams/";
/// Environment variable enabling experimental Agent Teams in Claude.
pub const ENABLE_ENV: &str = "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS";
/// Team id variable passed to the leader and its shim calls.
pub const TEAM_ID_ENV: &str = "LUMEN_AGENT_TEAMS_TEAM_ID";
/// Team token variable (`TEAM_ID_ENV` + token authenticate the shim request).
pub const TEAM_TOKEN_ENV: &str = "LUMEN_AGENT_TEAMS_TOKEN";
/// Leader pane id variable.
pub const LEADER_PANE_ENV: &str = "LUMEN_AGENT_TEAMS_LEADER_PANE";
/// Absolute path of the launcher binary the shim executes.
pub const SHIM_BIN_ENV: &str = "LUMEN_AGENT_TEAMS_SHIM_BIN";

/// How Agent Teams runs for a launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TeamsMode {
    /// No teams flags or shim.
    #[default]
    Off,
    /// Claude runs teammates inside the leader process (no tmux).
    InProcess,
    /// Claude uses tmux commands the shim routes to Lumen panes.
    NativePanesShim,
}

/// Global tmux flags that take a value.
const GLOBAL_VALUE_FLAGS: [&str; 3] = ["-L", "-S", "-f"];
/// Global tmux flags without a value.
const GLOBAL_BOOL_FLAGS: [&str; 2] = ["-V", "-v"];

/// The tmux subcommand and its remaining arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TmuxCommand {
    pub command: String,
    pub args: Vec<String>,
}

/// Split a tmux argv: skip `-L <dir>`, `-S <socket>` and `-f <file>`, keep global `-V`/`-v`, then
/// return the lower-cased command and its arguments.
///
/// # Errors
/// No command word was found before `--`/the end of argv.
pub fn split_tmux_command(argv: &[String]) -> Result<TmuxCommand, String> {
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if arg == "--" {
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            return Ok(TmuxCommand {
                command: arg.to_ascii_lowercase(),
                args: argv[i + 1..].to_vec(),
            });
        }
        if GLOBAL_BOOL_FLAGS.contains(&arg.as_str()) {
            return Ok(TmuxCommand {
                command: arg.clone(),
                args: Vec::new(),
            });
        }
        if GLOBAL_VALUE_FLAGS.contains(&arg.as_str()) {
            i += 2;
            continue;
        }
        i += 1;
    }
    Err("tmux shim requires a command".to_owned())
}

/// Parsed arguments of one tmux subcommand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TmuxArgs {
    pub flags: BTreeSet<String>,
    pub values: BTreeMap<String, Vec<String>>,
    pub positional: Vec<String>,
}

/// Parse `args`, taking listed value flags (including `-t foo`, `-tfoo`, clusters like `-Ph`) and
/// boolean flags; everything else is positional.
#[must_use]
pub fn parse_tmux_args(args: &[String], value_flags: &[&str], bool_flags: &[&str]) -> TmuxArgs {
    let mut out = TmuxArgs::default();
    let mut i = 0;
    let mut past_terminator = false;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if past_terminator {
            out.positional.push(arg.clone());
            continue;
        }
        if arg == "--" {
            past_terminator = true;
            continue;
        }
        if !arg.starts_with('-') || arg == "-" || arg.starts_with("--") {
            out.positional.push(arg.clone());
            continue;
        }
        let chars: Vec<char> = arg.chars().skip(1).collect();
        let mut cursor = 0;
        let mut recognized = true;
        while cursor < chars.len() {
            let flag = format!("-{}", chars[cursor]);
            if bool_flags.contains(&flag.as_str()) {
                out.flags.insert(flag);
                cursor += 1;
                continue;
            }
            if value_flags.contains(&flag.as_str()) {
                let remainder: String = chars[cursor + 1..].iter().collect();
                let value = if remainder.is_empty() {
                    let next = args.get(i).cloned().unwrap_or_default();
                    if i < args.len() {
                        i += 1;
                    }
                    next
                } else {
                    remainder
                };
                out.values.entry(flag).or_default().push(value);
                cursor = chars.len();
                continue;
            }
            recognized = false;
            break;
        }
        if !recognized {
            out.positional.push(arg.clone());
        }
    }
    out
}

/// The last value given for `flag`.
#[must_use]
pub fn tmux_value<'a>(parsed: &'a TmuxArgs, flag: &str) -> Option<&'a str> {
    parsed.values.get(flag)?.last().map(String::as_str)
}

/// Replace `#{key}` with its context value and drop unknown format variables; empty falls back.
#[must_use]
pub fn render_tmux_format(
    format: Option<&str>,
    context: &BTreeMap<String, String>,
    fallback: &str,
) -> String {
    let Some(format) = format else {
        return fallback.to_owned();
    };
    let mut rendered = format.to_owned();
    for (key, value) in context {
        rendered = rendered.replace(&format!("#{{{key}}}"), value);
    }
    // Strip any remaining `# {name}` placeholders.
    let mut out = String::with_capacity(rendered.len());
    let mut rest = rendered.as_str();
    while let Some(start) = rest.find("#{") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find('}') {
            Some(end) => rest = &rest[start + 2 + end + 1..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    let trimmed = out.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Turn `send-keys` arguments into text: literal mode joins them directly, otherwise named keys
/// become their control characters and other tokens stay as typed.
#[must_use]
pub fn send_keys_text(tokens: &[String], literal: bool) -> String {
    if literal {
        return tokens.concat();
    }
    let mut out = String::new();
    for token in tokens {
        match special_key(token) {
            Some(text) => out.push_str(text),
            None => out.push_str(token),
        }
    }
    out
}

fn special_key(token: &str) -> Option<&'static str> {
    match token.to_ascii_lowercase().as_str() {
        "enter" | "c-m" | "kpenter" => Some("\r"),
        "tab" | "c-i" => Some("\t"),
        "space" => Some(" "),
        "bspace" | "backspace" => Some("\x7f"),
        "escape" | "esc" | "c-[" => Some("\x1b"),
        "c-c" => Some("\x03"),
        "c-d" => Some("\x04"),
        "c-z" => Some("\x1a"),
        "c-l" => Some("\x0c"),
        _ => None,
    }
}

fn plain_shell_word(arg: &str) -> bool {
    !arg.is_empty()
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'/' | b'.' | b'_' | b'-' | b':' | b'@' | b'+' | b'=' | b'%'
                )
        })
}

fn quote_shell_arg(arg: &str) -> String {
    if plain_shell_word(arg) {
        return arg.to_owned();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// The command tmux's `split-window` starts: one argument is a shell command, several are direct
/// argv; Windows joins verbatim.
#[must_use]
pub fn pane_command(positional: &[String], platform: Platform) -> String {
    if platform == Platform::Windows || positional.len() < 2 {
        return positional.join(" ");
    }
    positional
        .iter()
        .map(|arg| quote_shell_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Split a shell command into words with their byte spans, respecting single/double quotes and
/// backslash escapes. `None` on an unclosed quote.
fn shell_tokens(command: &str) -> Option<Vec<(String, usize, usize)>> {
    let mut tokens = Vec::new();
    let bytes = command.as_bytes();
    let mut i = 0;
    let mut start = None;
    let mut word = String::new();
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let ch = bytes[i];
        if quote.is_none() && ch.is_ascii_whitespace() {
            if let Some(begin) = start.take() {
                tokens.push((std::mem::take(&mut word), begin, i));
            }
            i += 1;
            continue;
        }
        if start.is_none() {
            start = Some(i);
        }
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                    i += 1;
                } else if ch == b'\\' && q == b'"' && i + 1 < bytes.len() {
                    word.push(bytes[i + 1] as char);
                    i += 2;
                } else {
                    let ch = command[i..].chars().next()?;
                    word.push(ch);
                    i += ch.len_utf8();
                }
            }
            None => match ch {
                b'\'' | b'"' => {
                    quote = Some(ch);
                    i += 1;
                }
                b'\\' => {
                    if i + 1 < bytes.len() {
                        let ch = command[i + 1..].chars().next()?;
                        word.push(ch);
                        i += 1 + ch.len_utf8();
                    } else {
                        i += 1;
                    }
                }
                _ => {
                    let ch = command[i..].chars().next()?;
                    word.push(ch);
                    i += ch.len_utf8();
                }
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if let Some(begin) = start {
        tokens.push((word, begin, i));
    }
    Some(tokens)
}

fn is_claude_launch_word(word: &str) -> bool {
    let base = word.trim_matches(|c| c == '\'' || c == '"');
    base == "claude" || base.ends_with("/claude") || base.ends_with("\\claude")
}

/// A prefix assignment Claude launch allows before the `claude` word: an absolute config folder or
/// the system-default profile pointer. Any other leading assignment makes the command indirect.
fn is_resume_folder_word(word: &str) -> bool {
    word.starts_with("CLAUDE_CONFIG_DIR=/")
        || word == "LUMEN_CLAUDE_PROFILE_POINTER=/dev/null"
        || word == "ORCA_CLAUDE_PROFILE_POINTER=/dev/null"
}

/// The `claude` token and its byte span when `command` is direct.
fn claude_launch_span(command: &str) -> Option<(String, usize, usize)> {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed.contains([';', '&', '|', '<', '>', '`', '\n']) {
        return None;
    }
    let tokens = shell_tokens(trimmed)?;
    let index = tokens
        .iter()
        .position(|(word, _, _)| is_claude_launch_word(word))?;
    if index > 0
        && !tokens[..index]
            .iter()
            .all(|(word, _, _)| is_resume_folder_word(word))
    {
        return None;
    }
    // A leading assignment after a previous non-assignment stays indirect.
    let (word, begin, end) = tokens[index].clone();
    Some((word, begin, end))
}

/// Whether `command` starts Claude directly (possibly after an allowed config-folder assignment).
#[must_use]
pub fn is_direct_claude_command(command: &str) -> bool {
    claude_launch_span(command).is_some()
}

fn add_teammate_mode(command: &str, mode: &str) -> String {
    if command.contains("--teammate-mode") {
        return command.to_owned();
    }
    let trimmed = command.trim_start();
    let leading = &command[..command.len() - trimmed.len()];
    let Some((_, _, end)) = claude_launch_span(trimmed) else {
        return command.to_owned();
    };
    let rest = &trimmed[end..];
    let space = if rest.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let claude = format!("{} --teammate-mode {mode}", &trimmed[..end]);
    format!("{leading}{claude}{space}{rest}")
}

/// Add `--teammate-mode auto` after the `claude` word (unless already present).
#[must_use]
pub fn add_teammate_mode_auto(command: &str) -> String {
    add_teammate_mode(command, "auto")
}

/// Add `--teammate-mode in-process`.
#[must_use]
pub fn add_teammate_mode_in_process(command: &str) -> String {
    add_teammate_mode(command, "in-process")
}

/// The team environment handed to the leader terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchEnv {
    pub team_id: String,
    pub token: String,
    pub leader_pane: String,
    pub tmux_value: String,
    pub env: Vec<(String, String)>,
}

/// Build the environment for a NativePanesShim launch.
#[must_use]
pub fn team_launch_env(
    team_id: &str,
    token: &str,
    shim_dir: &Path,
    shim_bin: &str,
    base_path: &str,
    platform: Platform,
) -> LaunchEnv {
    let leader_pane = "%1".to_owned();
    let tmux_value = format!("{TEAMS_TMUX_DIR}{team_id},0,1");
    let path_key = if platform == Platform::Windows {
        "Path"
    } else {
        "PATH"
    };
    let separator = if platform == Platform::Windows {
        ";"
    } else {
        ":"
    };
    let shim_dir = shim_dir.display().to_string();
    let path_value = if base_path.is_empty() {
        shim_dir.clone()
    } else {
        format!("{shim_dir}{separator}{base_path}")
    };
    let mut env = vec![
        (ENABLE_ENV.to_owned(), "1".to_owned()),
        (path_key.to_owned(), path_value),
        ("TMUX".to_owned(), tmux_value.clone()),
        ("TMUX_PANE".to_owned(), leader_pane.clone()),
        ("TERM".to_owned(), "screen-256color".to_owned()),
        (TEAM_ID_ENV.to_owned(), team_id.to_owned()),
        (TEAM_TOKEN_ENV.to_owned(), token.to_owned()),
        (LEADER_PANE_ENV.to_owned(), leader_pane.clone()),
        (SHIM_BIN_ENV.to_owned(), shim_bin.to_owned()),
    ];
    env.sort();
    LaunchEnv {
        team_id: team_id.to_owned(),
        token: token.to_owned(),
        leader_pane,
        tmux_value,
        env,
    }
}

/// The POSIX `tmux` shim script (absolute launcher required; cwd-relative binaries refused).
#[must_use]
pub fn unix_shim_script() -> String {
    [
        "#!/usr/bin/env sh",
        "set -eu",
        "lumen_bin=${LUMEN_AGENT_TEAMS_SHIM_BIN:-}",
        "case $lumen_bin in",
        "  /*|[A-Za-z]:[\\\\/]*) ;;",
        "  *)",
        "    echo \"lumen agent-teams tmux shim: LUMEN_AGENT_TEAMS_SHIM_BIN must be an absolute path\" >&2",
        "    exit 127",
        "    ;;",
        "esac",
        "exec \"$lumen_bin\" agent-teams-tmux \"$@\"",
        "",
    ]
    .join("\n")
}

/// The Windows `tmux.cmd` shim script.
#[must_use]
pub fn windows_shim_script() -> String {
    [
        "@echo off",
        "setlocal",
        "set \"LUMEN_SHIM_BIN=%LUMEN_AGENT_TEAMS_SHIM_BIN%\"",
        "if not defined LUMEN_SHIM_BIN goto :unqualified",
        "if \"%LUMEN_SHIM_BIN:~1,1%\"==\":\" goto :run",
        "if \"%LUMEN_SHIM_BIN:~0,2%\"==\"\\\\\" goto :run",
        "goto :unqualified",
        ":run",
        "\"%LUMEN_SHIM_BIN%\" agent-teams-tmux %*",
        "exit /b %ERRORLEVEL%",
        ":unqualified",
        "echo lumen agent-teams tmux shim: LUMEN_AGENT_TEAMS_SHIM_BIN must be an absolute path 1>&2",
        "exit /b 127",
        "",
    ]
    .join("\r\n")
}

/// Ensure the shim directory exists and contains the `tmux` scripts (unix + `tmux.cmd`).
///
/// # Errors
/// The folder or script could not be written.
pub fn ensure_shim_dir(root: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let tmux = root.join("tmux");
    if std::fs::read_to_string(&tmux).ok().as_deref() != Some(unix_shim_script().as_str()) {
        std::fs::write(&tmux, unix_shim_script())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmux, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    let cmd = root.join("tmux.cmd");
    if std::fs::read_to_string(&cmd).ok().as_deref() != Some(windows_shim_script().as_str()) {
        std::fs::write(&cmd, windows_shim_script())?;
    }
    Ok(root.to_path_buf())
}

/// The result of an executable search on PATH (`None` when absent or relative).
#[must_use]
pub fn find_shim_bin(
    override_bin: Option<&str>,
    path_value: Option<&str>,
    fallback: &str,
) -> Option<String> {
    let absolute = |candidate: &str| Path::new(candidate).is_absolute();
    if let Some(bin) = override_bin.filter(|bin| !bin.trim().is_empty())
        && absolute(bin)
    {
        return Some(bin.to_owned());
    }
    for dir in path_value.unwrap_or_default().split([':', ';']) {
        if dir.is_empty() || !Path::new(dir).is_absolute() {
            continue;
        }
        let candidate = Path::new(dir).join(fallback);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    absolute(fallback).then(|| fallback.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn global_flags_are_skipped_and_the_command_is_lower_cased() {
        let parsed = split_tmux_command(&words(&[
            "-L",
            "/tmp/sock",
            "-f",
            "/dev/null",
            "Split-Window",
            "-h",
        ]))
        .unwrap();
        assert_eq!(parsed.command, "split-window");
        assert_eq!(parsed.args, ["-h"]);
        assert_eq!(split_tmux_command(&words(&["-V"])).unwrap().command, "-V");
        assert!(split_tmux_command(&words(&["-L", "/tmp/sock"])).is_err());
    }

    #[test]
    fn arguments_support_clusters_and_attached_values() {
        let parsed = parse_tmux_args(
            &words(&[
                "-Ph",
                "-t",
                "%2",
                "-F",
                "#{pane_id}",
                "bash",
                "-x",
                "echo hi",
            ]),
            &["-F", "-l", "-t"],
            &["-P", "-h"],
        );
        assert!(parsed.flags.contains("-P") && parsed.flags.contains("-h"));
        assert_eq!(tmux_value(&parsed, "-t"), Some("%2"));
        assert_eq!(tmux_value(&parsed, "-F"), Some("#{pane_id}"));
        assert_eq!(parsed.positional, ["bash", "-x", "echo hi"]);
        let attached = parse_tmux_args(&words(&["-t%5", "-F#{pane_id}"]), &["-F", "-t"], &[]);
        assert_eq!(tmux_value(&attached, "-t"), Some("%5"));
        assert_eq!(tmux_value(&attached, "-F"), Some("#{pane_id}"));
    }

    #[test]
    fn format_substitution_and_send_keys_follow_tmux_rules() {
        let mut context = BTreeMap::new();
        context.insert("pane_id".to_owned(), "%3".to_owned());
        context.insert("session_name".to_owned(), "lumen".to_owned());
        assert_eq!(
            render_tmux_format(
                Some("#{session_name}/#{pane_id}#{unknown}"),
                &context,
                "fallback"
            ),
            "lumen/%3"
        );
        assert_eq!(render_tmux_format(None, &context, "%1"), "%1");
        assert_eq!(
            send_keys_text(&words(&["hello", " world", "Enter"]), false),
            "hello world\r"
        );
        assert_eq!(
            send_keys_text(&words(&["a", "b", "Enter"]), true),
            "abEnter"
        );
        assert_eq!(
            send_keys_text(&words(&["C-c", "Escape"]), false),
            "\x03\x1b"
        );
    }

    #[test]
    fn claude_mode_is_added_after_assignments_and_not_for_indirect_commands() {
        let resume = "CLAUDE_CONFIG_DIR='/opt/a'\"'\"'s' claude '--resume' 's-1'";
        assert!(is_direct_claude_command(resume));
        assert_eq!(
            add_teammate_mode_auto(resume),
            "CLAUDE_CONFIG_DIR='/opt/a'\"'\"'s' claude --teammate-mode auto '--resume' 's-1'"
        );
        assert_eq!(
            add_teammate_mode_in_process("LUMEN_CLAUDE_PROFILE_POINTER=/dev/null claude '-c'"),
            "LUMEN_CLAUDE_PROFILE_POINTER=/dev/null claude --teammate-mode in-process '-c'"
        );
        assert!(!is_direct_claude_command(
            "CLAUDE_CONFIG_DIR='/a' claude; rm -rf x"
        ));
        assert!(!is_direct_claude_command("CLAUDE_CONFIG_DIR=$(x) claude"));
        assert!(!is_direct_claude_command("FOO=bar claude"));
        assert!(!is_direct_claude_command("FOO=bar claude --version"));
        assert!(!is_direct_claude_command(
            "CLAUDE_CONFIG_DIR=~/.claude-work claude"
        ));
        assert!(is_direct_claude_command("/usr/local/bin/claude --resume x"));
    }

    #[test]
    fn pane_commands_only_quote_shell_words_that_need_it() {
        assert_eq!(
            pane_command(&words(&["echo one && echo two"]), Platform::Macos),
            "echo one && echo two"
        );
        let argv = words(&[
            "/opt/node@20/bin/node",
            "--agent-id",
            "researcher@team",
            "./x/y:z",
            "a b",
            "",
        ]);
        assert_eq!(
            pane_command(&argv, Platform::Linux),
            "/opt/node@20/bin/node --agent-id researcher@team ./x/y:z 'a b' ''"
        );
        assert_eq!(
            pane_command(&words(&["cmd", "a b"]), Platform::Windows),
            "cmd a b"
        );
    }

    #[test]
    fn launch_env_places_shim_first_and_carries_the_team_token() {
        let env = team_launch_env(
            "team-1",
            "token-1",
            Path::new("/opt/lumen/shim"),
            "/opt/lumen/bin/lumen",
            "/usr/bin",
            Platform::Linux,
        );
        let get = |key: &str| {
            env.env
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get(ENABLE_ENV), Some("1"));
        assert_eq!(get("PATH"), Some("/opt/lumen/shim:/usr/bin"));
        assert_eq!(
            get("TMUX"),
            Some("/tmp/lumen-claude-agent-teams/team-1,0,1")
        );
        assert_eq!(get("TMUX_PANE"), Some("%1"));
        assert_eq!(get(LEADER_PANE_ENV), Some("%1"));
        assert_eq!(get(TEAM_TOKEN_ENV), Some("token-1"));
        assert_eq!(get(SHIM_BIN_ENV), Some("/opt/lumen/bin/lumen"));
        let windows = team_launch_env(
            "team-2",
            "t",
            Path::new("C:\\shim"),
            "C:\\lumen.exe",
            "C:\\Windows",
            Platform::Windows,
        );
        assert!(
            windows
                .env
                .iter()
                .any(|(k, v)| k == "Path" && v == "C:\\shim;C:\\Windows")
        );
    }

    #[test]
    fn shim_dir_is_written_once_with_an_executable_unix_script() {
        let dir = lumen_core::testutil::TestDir::new("teams-shim");
        let root = dir.join("bin");
        ensure_shim_dir(&root).expect("shim dir");
        let unix = std::fs::read_to_string(root.join("tmux")).expect("tmux");
        assert!(unix.contains("exec \"$lumen_bin\" agent-teams-tmux \"$@\""));
        assert!(root.join("tmux.cmd").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(root.join("tmux"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        let before = std::fs::metadata(root.join("tmux"))
            .unwrap()
            .modified()
            .ok();
        ensure_shim_dir(&root).expect("again");
        let after = std::fs::metadata(root.join("tmux"))
            .unwrap()
            .modified()
            .ok();
        assert_eq!(before, after, "matching scripts are not rewritten");
        assert_eq!(
            find_shim_bin(Some("relative"), Some("/usr/bin"), "/bin/lumen"),
            Some("/bin/lumen".to_owned())
        );
    }
}
