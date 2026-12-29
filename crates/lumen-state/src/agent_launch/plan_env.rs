//! Turning per-agent settings into the environment and command line of a launch.

use super::*;

/// Parse the `KEY=VALUE` environment text. Blank lines are skipped; a malformed line is an error.
pub(crate) fn parse_env(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(lumen_i18n::tr_args(
                "state.msg.environment_line_line_expected_key_value",
                &[(
                    "line",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(index + 1))),
                )],
            ));
        };
        let key = key.trim();
        let mut chars = key.chars();
        let valid = chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if !valid {
            return Err(lumen_i18n::tr_args(
                "state.msg.environment_line_line_invalid_variable_name_key",
                &[
                    (
                        "line",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(index + 1))),
                    ),
                    (
                        "key",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(key))),
                    ),
                ],
            ));
        }
        let value = value.trim();
        if value.contains('\0') {
            return Err(lumen_i18n::tr_args(
                "state.msg.environment_line_line_value_contains_nul",
                &[(
                    "line",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(index + 1))),
                )],
            ));
        }
        out.push((key.to_owned(), value.to_owned()));
    }
    Ok(out)
}

/// Normalize env text (trim lines, drop blank) for storage.
pub(super) fn normalize_env(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Give a terminal agent the other repositories of the task, with its own flag. Agents without
/// one start in the working directory only.
pub(super) fn add_task_roots(agent: &str, args: &mut Vec<String>, roots: &[PathBuf]) {
    let Some(flag) = lumen_agents::spec(agent).and_then(|spec| spec.add_dir_flag) else {
        return;
    };
    // Options must come before a `--` that precedes the prompt.
    let at = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    let flags: Vec<String> = roots
        .iter()
        .flat_map(|root| [flag.to_owned(), root.to_string_lossy().into_owned()])
        .collect();
    args.splice(at..at, flags);
}

pub(super) fn quote_arg(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_./=:".contains(ch))
    {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

pub(super) fn format_command(program: &str, args: &[String]) -> String {
    let mut parts = vec![quote_arg(program)];
    parts.extend(args.iter().map(|arg| quote_arg(arg)));
    parts.join(" ")
}

/// Hash the installed agents in the background, so a later launch does not wait for it.
pub(super) fn warm_agent_digests(statuses: &[(&'static str, AgentCliStatus)]) {
    let paths: Vec<PathBuf> = statuses
        .iter()
        .filter_map(|(_, status)| status.path().map(PathBuf::from))
        .collect();
    if paths.is_empty() {
        return;
    }
    // Without the thread the launch hashes for itself.
    let _ = std::thread::Builder::new()
        .name("lumen-agent-hash".to_owned())
        .spawn(move || paths.iter().for_each(|path| lumen_agents::pins::warm(path)));
}
