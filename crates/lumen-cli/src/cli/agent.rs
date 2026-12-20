//! `lumen agent`: managed hook installation and last-status inspection.
//!
//! `hooks on|off|status` installs/removes the managed hook in each agent CLI config under the
//! user's home (explicit user action, the CLI equivalent of the consent dialog) and reports per
//! agent status. `status` prints the persisted per-pane status rows.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::invalid_argument;
use crate::error::CliError;
use lumen_state::agent_status::{
    AgentStatusStore, InstallStatus, agent_hooks_dir, install_all, remove_all, status_all,
    user_home,
};

fn parse_flags(rest: &[String]) -> Result<(bool, Option<PathBuf>, Vec<String>), CliError> {
    let mut json = false;
    let mut home = None;
    let mut positionals = Vec::new();
    let mut index = 0usize;
    while index < rest.len() {
        match rest[index].as_str() {
            "--json" => json = true,
            "--home" => {
                let Some(value) = rest.get(index + 1) else {
                    return Err(invalid_argument("--home needs a directory"));
                };
                home = Some(PathBuf::from(value));
                index += 1;
            }
            other if other.starts_with('-') => {
                return Err(invalid_argument(format!(
                    "unknown flag '{other}' for agent"
                )));
            }
            other => positionals.push(other.to_owned()),
        }
        index += 1;
    }
    Ok((json, home, positionals))
}

fn print_statuses(statuses: &[InstallStatus], json: bool) -> Result<(), CliError> {
    if json {
        let rows: Vec<_> = statuses
            .iter()
            .map(|status| {
                json!({
                    "agent": status.agent,
                    "state": status.state.as_str(),
                    "config_path": status.config_path,
                    "script_path": status.script_path,
                    "installed_events": status.installed_events,
                    "total_events": status.total_events,
                    "detail": status.detail,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).map_err(|err| CliError::from(err.to_string()))?
        );
    } else {
        for status in statuses {
            println!(
                "{:<12} {:<13} {}/{}  {}",
                status.agent,
                status.state.as_str(),
                status.installed_events,
                status.total_events,
                status.config_path
            );
            if let Some(detail) = &status.detail {
                println!("             {detail}");
            }
        }
    }
    Ok(())
}

fn has_error(statuses: &[InstallStatus]) -> bool {
    statuses
        .iter()
        .any(|status| status.state == lumen_state::InstallState::Error)
}

pub(super) fn run_agent(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let (json, home_arg, positionals) = parse_flags(args)?;
    let data_dir: PathBuf = data_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(lumen_state::default_data_dir);
    let home = home_arg.or_else(user_home);
    match positionals
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["hooks", action] => {
            let Some(home) = home else {
                return Err("home directory not found; pass --home DIR".into());
            };
            let statuses = match *action {
                "on" => install_all(&home, &data_dir),
                "off" => remove_all(&home, &data_dir),
                "status" => status_all(&home, &data_dir),
                other => {
                    return Err(invalid_argument(format!(
                        "unknown agent hooks action '{other}' (use on, off or status)"
                    )));
                }
            };
            print_statuses(&statuses, json)?;
            Ok(i32::from(has_error(&statuses)))
        }
        ["status"] => {
            let path = agent_hooks_dir(&data_dir).join("last-status.json");
            let rows = AgentStatusStore::load_from(&path);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows)
                        .map_err(|err| CliError::from(err.to_string()))?
                );
            } else if rows.is_empty() {
                println!("No agent status recorded.");
            } else {
                for row in rows {
                    let state = row
                        .state()
                        .map_or("unknown".to_owned(), |state| state.as_str().to_owned());
                    println!(
                        "{}  {:<8} {:<12} {}",
                        row.pane_key,
                        state,
                        row.agent_type(),
                        row.detail()
                    );
                }
            }
            Ok(0)
        }
        _ => Err(invalid_argument(
            "usage: lumen agent hooks <on|off|status> [--json] [--home DIR] | lumen agent status [--json]",
        )),
    }
}
