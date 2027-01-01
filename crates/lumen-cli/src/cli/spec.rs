//! The command table: one place that says which commands and flags exist. `--help`, the shell
//! completions and the argument parser all read it, so they cannot drift apart (a test walks every flag of
//! the table through the real parser).

use std::sync::LazyLock;

use super::invalid_argument;
use crate::error::CliError;

#[cfg(test)]
pub(crate) use self::help::command_help;
mod completions;
mod help;
mod parse;
mod permission_flags;
mod surface_table;
mod table;
pub(crate) use self::completions::completions;
pub(crate) use self::help::{help_text, resolve_help, wants_help};
pub(crate) use self::parse::{Parsed, parse, unknown_command_error};
pub(crate) use self::surface_table::SURFACE_COMMANDS;
use self::table::BASE_COMMANDS;

/// A flag of a command. `value` is the placeholder of its argument (`None` for a plain switch).
#[derive(Debug, Clone, Copy)]
pub(super) struct Flag {
    pub(super) long: &'static str,
    pub(super) short: Option<&'static str>,
    pub(super) value: Option<&'static str>,
    pub(super) help: &'static str,
}

/// A (sub)command: `path` is `["ask"]` or `["worktree", "create"]`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Command {
    pub(super) path: &'static [&'static str],
    pub(super) aliases: &'static [&'static str],
    /// Positional arguments as shown in usage (`<prompt>`), empty for none.
    pub(super) positional: &'static str,
    pub(super) flags: &'static [Flag],
    pub(super) summary: &'static str,
}

pub(super) const fn switch(
    long: &'static str,
    short: Option<&'static str>,
    help: &'static str,
) -> Flag {
    Flag {
        long,
        short,
        value: None,
        help,
    }
}

pub(super) const fn valued(
    long: &'static str,
    short: Option<&'static str>,
    value: &'static str,
    help: &'static str,
) -> Flag {
    Flag {
        long,
        short,
        value: Some(value),
        help,
    }
}

const JSON: Flag = switch("--json", None, "Machine-readable output on stdout");
const GLOBAL_JSON: Flag = switch("--json", None, "Machine-readable output on stdout");
const GLOBAL_HELP: Flag = switch("--help", Some("-h"), "Show help for this command");
const WORKSPACE: Flag = valued("--workspace", Some("-w"), "DIR", "Workspace directory");
const REPO: Flag = valued("--repo", None, "PATH", "Repository root");

/// The full table: the base rows plus the additional command groups.
pub(super) static COMMANDS: LazyLock<Vec<Command>> = LazyLock::new(|| {
    let mut all = BASE_COMMANDS.to_vec();
    all.extend_from_slice(SURFACE_COMMANDS);
    all
});

impl Command {
    pub(super) fn name(&self) -> String {
        self.path.join(" ")
    }

    pub(super) fn usage(&self) -> String {
        let mut out = self.name();
        for flag in self.flags {
            let spelling = flag.long;
            match flag.value {
                Some(value) => out.push_str(&format!(" [{spelling} {value}]")),
                None => out.push_str(&format!(" [{spelling}]")),
            }
        }
        if !self.positional.is_empty() {
            out.push(' ');
            out.push_str(self.positional);
        }
        out
    }

    fn flag(&self, spelling: &str) -> Option<&Flag> {
        self.flags
            .iter()
            .find(|flag| flag.long == spelling || flag.short == Some(spelling))
    }
}

/// The command whose path starts `args` (longest match), and how many words it used.
pub(super) fn find(args: &[String]) -> Option<(&'static Command, usize)> {
    COMMANDS
        .iter()
        .filter_map(|command| {
            let words = command.path.len();
            let names_it =
                args.len() >= words && command.path.iter().zip(args).all(|(want, got)| want == got);
            let alias = words == 1
                && args
                    .first()
                    .is_some_and(|got| command.aliases.contains(&got.as_str()));
            (names_it || alias).then_some((command, if alias { 1 } else { words }))
        })
        .max_by_key(|(_, used)| *used)
}
