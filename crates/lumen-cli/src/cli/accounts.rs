//! `lumen account`: managed Claude and Codex sign-ins (the same store as the Accounts pane).

use lumen_state::{CliKind, State};
use serde_json::{Value, json};

use super::groups::{Out, needed};
use super::{invalid_argument, spec};
use crate::error::CliError;

fn kind_of(parsed: &spec::Parsed) -> Result<CliKind, CliError> {
    let agent = needed(parsed, "--agent", "account")?;
    CliKind::from_id(agent).ok_or_else(|| invalid_argument("--agent must be claude or codex"))
}

fn known(state: &mut State, kind: CliKind, id: &str) -> Result<(), CliError> {
    if state.cli_accounts_list(kind).iter().any(|row| row.id == id) {
        return Ok(());
    }
    Err(CliError::coded(
        "not_found",
        format!("no {} account '{id}'", kind.id()),
    ))
}

pub(super) fn run(
    sub: &str,
    parsed: &spec::Parsed,
    mut state: State,
    out: Out,
) -> Result<i32, CliError> {
    match sub {
        "list" => {
            let kinds = match parsed.value("--agent") {
                Some(_) => vec![kind_of(parsed)?],
                None => CliKind::ALL.to_vec(),
            };
            let mut rows: Vec<Value> = Vec::new();
            for kind in kinds {
                for row in state.cli_accounts_list(kind) {
                    rows.push(json!({
                        "agent": kind.id(), "id": row.id, "name": row.name,
                        "active": row.active, "signed_in": row.signed_in, "email": row.email,
                    }));
                }
            }
            out.emit(&json!({"accounts": rows}), || {
                if rows.is_empty() {
                    println!("no managed accounts; agents use their own login");
                }
                for row in &rows {
                    println!(
                        "{} {}{}{}",
                        row["agent"].as_str().unwrap_or(""),
                        row["id"].as_str().unwrap_or(""),
                        if row["active"] == json!(true) {
                            " (active)"
                        } else {
                            ""
                        },
                        if row["signed_in"] == json!(true) {
                            ""
                        } else {
                            " (not signed in)"
                        },
                    );
                }
            })
        }
        "select" => {
            let kind = kind_of(parsed)?;
            // `default` returns to the CLI's own login.
            let id = needed(parsed, "--account", "account select")?;
            let choice = (id != "default").then_some(id);
            if let Some(id) = choice {
                known(&mut state, kind, id)?;
            }
            state.cli_account_select(kind, choice);
            let applied = state
                .cli_accounts_list(kind)
                .iter()
                .find(|row| row.active)
                .map_or_else(|| "default".to_owned(), |row| row.id.clone());
            if applied != id {
                return Err(CliError::coded("io", "could not save the account choice"));
            }
            out.emit(&json!({"agent": kind.id(), "active": applied}), || {
                println!("{} now uses {applied}", kind.id());
            })
        }
        "rm" => {
            let kind = kind_of(parsed)?;
            let id = needed(parsed, "--account", "account rm")?;
            known(&mut state, kind, id)?;
            if !state.cli_account_forget(kind, id) {
                return Err(CliError::coded("io", format!("could not remove {id}")));
            }
            out.emit(&json!({"agent": kind.id(), "removed": id}), || {
                println!("removed {id}");
            })
        }
        "add" => add(kind_of(parsed)?, state, out),
        other => Err(invalid_argument(format!(
            "unknown account subcommand '{other}'"
        ))),
    }
}

/// Run the CLI's own login in this terminal; the account is kept only when it signed in.
fn add(kind: CliKind, mut state: State, out: Out) -> Result<i32, CliError> {
    let failed = |message: String| CliError::coded("unavailable", message);
    let id = state
        .cli_account_create(kind)
        .ok_or_else(|| failed("could not create the account".to_owned()))?;
    let Some((program, args, env)) = state.cli_account_login_command(kind, &id) else {
        state.cli_account_forget(kind, &id);
        return Err(failed(format!("the {} CLI is not installed", kind.id())));
    };
    let status = lumen_common::proc::command(lumen_common::host::program(&program))
        .args(&args)
        .envs(env)
        .status();
    let signed_in = state
        .cli_accounts_list(kind)
        .iter()
        .any(|row| row.id == id && row.signed_in);
    if !signed_in {
        state.cli_account_forget(kind, &id);
        let why = match status {
            Ok(status) => format!("login ended with {status}"),
            Err(err) => format!("could not run {program}: {err}"),
        };
        return Err(failed(format!("not signed in: {why}")));
    }
    state.cli_account_select(kind, Some(&id));
    out.emit(&json!({"agent": kind.id(), "added": id}), || {
        println!("added {id} and made it active");
    })
}
