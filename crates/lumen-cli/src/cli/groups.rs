//! Native handlers for the extended command surface (repos, tabs, terminals, automations,
//! bots, skills, artifacts, computer use, diagnostics and the browser automation verbs).
//! Every group validates its arguments through the shared command table and returns the same
//! JSON envelope and exit codes as the base commands.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{invalid_argument, json_result, spec};
use crate::error::CliError;

#[cfg(test)]
use self::skills::{skill_entries, skill_target};
mod agent;
mod artifacts;
mod automations;
mod file;
mod repo;
mod skills;
mod terminal;
mod worktree;
use self::agent::{agent, terminal_daemon};
use self::artifacts::{artifacts, diagnostics, mcp_list, program_on_path};
use self::automations::automations;
use self::file::file_extra;
use self::repo::{maybe_json, project, repo};
use self::skills::skills;
use self::terminal::{bots, clipboard, hosts, ports, search, terminal};
use self::worktree::worktree;

fn data_dir(dir: Option<&Path>) -> PathBuf {
    dir.map_or_else(lumen_state::default_data_dir, Path::to_path_buf)
}

fn emit(value: &Value, json_out: bool, text: impl FnOnce()) -> Result<i32, CliError> {
    if json_out {
        println!("{}", json_result(value)?);
    } else {
        text();
    }
    Ok(0)
}

fn flag<'a>(parsed: &'a spec::Parsed, name: &str) -> Option<&'a str> {
    parsed.value(name)
}

pub(super) fn needed<'a>(
    parsed: &'a spec::Parsed,
    name: &str,
    what: &str,
) -> Result<&'a str, CliError> {
    parsed
        .value(name)
        .ok_or_else(|| invalid_argument(format!("{what} requires {name}")))
}

fn live(dir: &Path, method: &str, params: Value) -> Result<Value, CliError> {
    let mut client = lumen_platform::ipc::Client::connect(dir)
        .map_err(|err| CliError::coded("unavailable", err.to_string()))?;
    client
        .call(method, params)
        .map_err(|err| CliError::coded("unavailable", err.to_string()))
}

fn unknown(args: &[String]) -> CliError {
    let words: Vec<String> = args
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .cloned()
        .collect();
    spec::unknown_command_error(&words)
}

/// Dispatch one extended command group. Every verb the table lists does its work here or fails.
pub(super) fn run_group(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let Some((command, used)) = spec::find(args) else {
        return Err(unknown(args));
    };
    let parsed = spec::parse(command, &args[used..])?;
    let json_out = parsed.has("--json");
    let out = Out(json_out);
    let dir = data_dir(dir);
    let top = command.path[0];
    let rest = &command.path[1..];
    let sub = rest.first().copied().unwrap_or("");
    let state = || {
        lumen_state::State::headless_with_data_dir(dir.clone(), lumen_state::HeadlessRun::NoAgent)
    };
    match top {
        "repo" => repo(sub, &parsed, &dir, json_out),
        "file" => file_extra(sub, &parsed, &dir, json_out),
        "project" => project(sub, &parsed, &dir, json_out),
        "worktree" if sub == "group" => {
            super::task::run(rest.get(1).copied().unwrap_or(""), &parsed, &dir, json_out)
        }
        "worktree" => worktree(sub, args, &parsed, &dir, json_out),
        "automations" => automations(sub, &parsed, &dir, json_out),
        "bot" => bots(&dir, out),
        "skills" => skills(sub, &parsed, &dir, json_out),
        "artifacts" => artifacts(sub, &parsed, &dir, json_out),
        "diagnostics" => diagnostics(&dir, json_out),
        "computer" => super::tools::run_computer(sub, &parsed, &dir, out),
        "goto" | "snapshot" | "click" | "type" | "screenshot" | "eval" | "wait" | "network"
        | "tab" => super::tools::run_browser(command.path, &parsed, &dir, out),
        "back" | "forward" | "reload" => {
            let value = live(&dir, &format!("browser.{top}"), json!({}))?;
            out.emit(&value, || println!("{value}"))
        }
        "host" => hosts(sub, &parsed, state(), out),
        "terminal" => terminal(sub, &parsed, &dir, out),
        "ports" => ports(out),
        "search" => search(&parsed, &state(), out),
        "clipboard" => clipboard(sub, &parsed, out),
        "terminal-daemon" => terminal_daemon(sub, &parsed, &dir, json_out),
        "mcp" => mcp_list(&dir, out),
        "agent" => agent(sub, &parsed, &dir, json_out),
        "account" => super::accounts::run(sub, &parsed, state(), out),
        "pair" => super::devices::run(sub, &parsed, &dir, out),
        "workspace" => super::cleanup::run(rest.get(1).copied().unwrap_or(""), &parsed, out),
        "linear" | "jira" => super::tracker::run(top, rest, &parsed, out),
        "emulator" => super::emulator::run(sub, &parsed, &dir, json_out),
        other => Err(invalid_argument(format!(
            "unknown command '{other}'. Try: lumen help"
        ))),
    }
}

/// Where a verb's answer goes: `--json` envelope or text.
#[derive(Clone, Copy)]
pub(super) struct Out(bool);

impl Out {
    pub(super) fn emit(self, value: &Value, text: impl FnOnce()) -> Result<i32, CliError> {
        emit(value, self.0, text)
    }
}

#[cfg(test)]
mod skill_target_tests {
    use super::{skill_entries, skill_target};
    use lumen_common::testutil::TestDir;

    #[test]
    fn dot_sources_never_target_the_skills_folder_or_its_parent() {
        let dir = TestDir::with_prefix("lumen-cli", "skill-target");
        let root = dir.join("home").join("skills");
        let skill = dir.join("mine");
        std::fs::create_dir_all(skill.join("sub")).expect("skill");
        std::fs::create_dir_all(&root).expect("root");
        for source in [skill.join("sub").join(".."), skill.join(".")] {
            let (name, target) = skill_target(&root, &source.to_string_lossy()).expect("target");
            assert_eq!(name, "mine");
            assert_eq!(target, root.join("mine"));
        }
        for source in [".", ".."] {
            let (_, target) = skill_target(&root, source).expect("target");
            assert_eq!(target.parent(), Some(root.as_path()), "{source}");
        }
        let home = dir.join("home");
        assert!(skill_target(&root, &home.to_string_lossy()).is_err());
        assert!(skill_target(&root, "https://host.invalid/x/..").is_err());
    }

    #[test]
    fn a_fresh_headless_state_lists_the_skills_on_disk() {
        let dir = TestDir::with_prefix("lumen-cli", "skill-list");
        let workspace = dir.join("workspace");
        let skill = workspace.join(".lumen").join("skills").join("listed-here");
        std::fs::create_dir_all(&skill).expect("skill");
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: listed-here\ndescription: d\n---\n",
        )
        .expect("write");
        let mut state = lumen_state::State::headless_with_data_dir(
            dir.join("data"),
            lumen_state::HeadlessRun::NoAgent,
        );
        state.set_workspace(&workspace);
        assert!(
            skill_entries(&mut state)
                .iter()
                .any(|entry| entry.name == "listed-here")
        );
    }
}
