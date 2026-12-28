//! Matching of denied tool names and shell commands.
//!
//! Command matching reads text, not behaviour. It errs on the side of refusing: a denied word
//! anywhere in a command counts, and constructs that hide the program name are refused. A script
//! or program that runs the denied command itself is out of reach.

/// Tools that do the same thing under different names in Lumen and in agent CLIs. A rule naming
/// any one of them covers the whole group.
const GROUPS: [&[&str]; 4] = [
    &[
        "run_command",
        "bash",
        "shell",
        "execute",
        "powershell",
        "monitor",
    ],
    &[
        "write_file",
        "replace_in_file",
        "apply_patch",
        "edit",
        "write",
        "multiedit",
        "notebookedit",
    ],
    &["web_fetch", "webfetch", "fetch"],
    &["read_file", "read"],
];

/// Programs that run the command named by their arguments.
const WRAPPERS: [&str; 16] = [
    "sudo", "doas", "env", "command", "builtin", "exec", "nohup", "nice", "time", "timeout",
    "xargs", "setsid", "stdbuf", "then", "do", "else",
];

const SHELLS: [&str; 8] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "cmd",
    "pwsh",
    "powershell",
];

pub(super) fn is_shell_tool(tool: &str) -> bool {
    let tool = tool.to_ascii_lowercase();
    GROUPS[0].contains(&tool.as_str())
}

/// The rule that denies `tool`.
pub(super) fn denied_tool<'a>(rules: &'a [String], tool: &str) -> Option<&'a str> {
    let tool = tool.to_ascii_lowercase();
    let names: &[&str] = GROUPS
        .iter()
        .find(|group| group.contains(&tool.as_str()))
        .copied()
        .unwrap_or(&[]);
    rules
        .iter()
        .find(|rule| {
            let rule = rule.to_ascii_lowercase();
            super::wildcard(&rule, &tool) || names.iter().any(|name| super::wildcard(&rule, name))
        })
        .map(String::as_str)
}

/// The program name a word refers to: its last path component, without a Windows suffix.
fn program(word: &str) -> &str {
    let name = word.rsplit('/').next().unwrap_or(word);
    [".exe", ".cmd", ".bat", ".com"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name)
}

/// The command as lists of words, one list per simple command. Shells disagree on what `\` and
/// `` ` `` mean, so `backslash_is_path` and `backtick_splits` pick one reading each.
fn segments(command: &str, backslash_is_path: bool, backtick_splits: bool) -> Vec<Vec<String>> {
    let mut text = String::with_capacity(command.len());
    for c in command.chars() {
        match c {
            '\'' | '"' | '^' => {}
            '\\' if backslash_is_path => text.push('/'),
            '\\' => {}
            '`' if backtick_splits => text.push('\n'),
            '`' => {}
            ';' | '&' | '|' | '(' | ')' | '<' | '>' | '\r' => {
                text.push('\n');
                if c == '|' {
                    // Marks that the next command reads a pipe.
                    text.push('|');
                    text.push(' ');
                }
            }
            other => text.extend(other.to_lowercase()),
        }
    }
    text.split('\n')
        .map(|segment| segment.split_whitespace().map(str::to_owned).collect())
        .filter(|words: &Vec<String>| !words.is_empty())
        .collect()
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
    })
}

/// Why a segment hides what it runs, if it does.
fn hidden(words: &[String]) -> Option<&'static str> {
    let piped = words.first().is_some_and(|word| word == "|");
    let mut rest = words
        .iter()
        .map(String::as_str)
        .filter(|word| !matches!(*word, "|" | "{" | "}" | "!" | "$" | "if" | "while"));
    let mut wrapped = false;
    let head = loop {
        let word = rest.next()?;
        if is_assignment(word) {
            continue;
        }
        if WRAPPERS.contains(&program(word)) {
            wrapped = true;
            continue;
        }
        // Options and numbers belonging to a wrapper (`nice -n 5`, `timeout 10s`).
        if wrapped && (word.starts_with('-') || word.starts_with(|c: char| c.is_ascii_digit())) {
            continue;
        }
        break word;
    };
    if head.contains(['$', '*', '?', '{']) || (head.contains('[') && head != "[" && head != "[[") {
        return Some("the program name is built by the shell");
    }
    let name = program(head);
    if matches!(name, "eval" | "iex" | "invoke-expression") {
        return Some("it evaluates text as a command");
    }
    if SHELLS.contains(&name) {
        let args: Vec<&str> = rest.collect();
        let inline = args
            .iter()
            .position(|arg| matches!(*arg, "-c" | "-lc" | "-ic" | "/c" | "/k" | "-command"));
        match inline {
            Some(at) => {
                if args.get(at + 1).is_some_and(|word| word.contains('$')) {
                    return Some("a shell runs text held in a variable");
                }
            }
            None if piped
                || args
                    .iter()
                    .any(|arg| matches!(*arg, "-s" | "-encodedcommand")) =>
            {
                return Some("a shell reads its commands from input");
            }
            None => {}
        }
    }
    None
}

fn matches_rule(words: &[String], rule: &[&str]) -> bool {
    let Some((first, others)) = rule.split_first() else {
        return false;
    };
    words.iter().enumerate().any(|(at, word)| {
        // `name=value` keeps its value visible (`--exec=curl`, `CMD=curl`).
        let value = word.rsplit('=').next().unwrap_or(word);
        if program(word) != *first && program(value) != *first {
            return false;
        }
        let mut after = words.iter().skip(at + 1);
        others
            .iter()
            .all(|expected| after.any(|word| word == expected))
    })
}

pub(super) fn check(rules: &[String], command: &str) -> Result<(), String> {
    if rules.is_empty() {
        return Ok(());
    }
    // Details cut for display cannot be checked in full.
    if command.contains("…[truncated]") || command.contains("more characters not shown]") {
        return Err(
            "Your administrator denies some commands, and this one is too long to check."
                .to_owned(),
        );
    }
    let joined = command.replace("\\\r\n", "").replace("\\\n", "");
    for (path, splits) in [(false, true), (true, false), (false, false)] {
        for words in segments(&joined, path, splits) {
            for rule in rules {
                let lowered = rule.to_lowercase();
                let parts: Vec<&str> = lowered.split_whitespace().collect();
                if matches_rule(&words, &parts) {
                    return Err(format!(
                        "Your administrator does not allow this command (rule \"{rule}\")."
                    ));
                }
            }
            if let Some(why) = hidden(&words) {
                return Err(format!(
                    "Your administrator denies some commands, and Lumen cannot check this one: \
                     {why}."
                ));
            }
        }
    }
    Ok(())
}
