//! `lumen approvals`: list and answer the running app's pending requests. A yes is only
//! given for words that were printed on this terminal.

use std::path::Path;

use serde_json::{Value, json};

use super::control::{data_dir, find, live, print_json};
use super::{invalid_argument, spec};
use crate::error::CliError;

/// What `lumen approvals` has printed in full, request id to the digest of what was printed, so
/// that a yes is only given for words that were on this terminal.
const PRINTED_FILE: &str = "approvals.cli-seen.json";

fn printed(dir: &Path) -> std::collections::BTreeMap<String, String> {
    // lossy-read: what this terminal was shown; losing it asks again.
    std::fs::read(dir.join(PRINTED_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Whether the app sent all of request `row`.
fn whole(row: &Value) -> bool {
    row["cut"].as_bool() != Some(true)
}

/// Note the rows just printed in full; requests that no longer wait are forgotten.
fn note_printed(dir: &Path, listed: &[Value], shown: &[&Value]) -> Result<(), CliError> {
    let mut known = printed(dir);
    known.retain(|id, _| {
        let id = id.parse::<u64>().ok();
        listed.iter().any(|row| row["id"].as_u64() == id)
    });
    for row in shown.iter().filter(|row| whole(row)) {
        let digest = row["seen"].as_str().unwrap_or("").to_owned();
        known.insert(row["id"].to_string(), digest);
    }
    let text = serde_json::to_string(&known).map_err(|err| CliError::from(err.to_string()))?;
    std::fs::write(dir.join(PRINTED_FILE), text)
        .map_err(|err| CliError::from(format!("could not write {PRINTED_FILE}: {err}")))
}

/// Request `row` with everything it would run or write; hidden characters are shown, so that
/// nothing in it can rewrite what the terminal displays.
fn print_request(row: &Value) {
    let shown =
        |key: &str| lumen_core::visible::reveal(row[key].as_str().unwrap_or("")).into_owned();
    let detail = shown("detail");
    let mut lines = detail.lines();
    println!(
        "{}  {}  {}",
        row["id"],
        shown("tool"),
        lines.next().unwrap_or("")
    );
    for line in lines {
        println!("    {line}");
    }
    for line in shown("diff").lines() {
        println!("    {line}");
    }
    if !whole(row) {
        println!("    (not all of this request can be shown here: answer it in the app, or deny)");
    }
}

fn pending(dir: &Path) -> Result<(Value, Vec<Value>), CliError> {
    let listed = live(dir, "approvals.list", json!({}))?;
    let rows = listed["approvals"].as_array().cloned().unwrap_or_default();
    Ok((listed, rows))
}

/// `lumen approvals [approve|deny <id>]`
pub(super) fn run_approvals(args: &[String], dir: Option<&Path>) -> Result<i32, CliError> {
    let dir = data_dir(dir);
    let decision = args
        .first()
        .map(String::as_str)
        .filter(|word| matches!(*word, "approve" | "deny"));
    if let Some(decision) = decision {
        let parsed = spec::parse(find(&["approvals", decision])?, &args[1..])?;
        let [id] = parsed.positionals.as_slice() else {
            return Err(invalid_argument(format!(
                "usage: lumen approvals {decision} <id>"
            )));
        };
        let id: u64 = id
            .parse()
            .map_err(|_| invalid_argument("approval ids are numbers"))?;
        let mut params = json!({ "id": id, "decision": decision });
        if parsed.has("--without-viewing") {
            params["without_viewing"] = json!(true);
        }
        if decision == "approve" {
            match printed(&dir).get(&id.to_string()) {
                Some(digest) if !digest.is_empty() => params["seen"] = json!(digest),
                Some(_) => {}
                None => {
                    // Never printed here: print it now, and approve on the next run.
                    let (_, rows) = pending(&dir)?;
                    let row = rows.iter().find(|row| row["id"].as_u64() == Some(id));
                    let Some(row) = row else {
                        return Err(invalid_argument(format!("no pending request {id}")));
                    };
                    print_request(row);
                    note_printed(&dir, &rows, &[row])?;
                    return Err(CliError::coded(
                        "unread",
                        if whole(row) {
                            format!(
                                "not approved: read request {id} above, then run the command again"
                            )
                        } else {
                            format!("not approved: request {id} cannot be shown in full here")
                        },
                    ));
                }
            }
        }
        let result = live(&dir, "approvals.resolve", params)?;
        if parsed.has("--json") {
            print_json(&result)?;
        } else {
            println!("{decision}d request {id}");
        }
        return Ok(0);
    }
    let parsed = spec::parse(find(&["approvals"])?, args)?;
    let (listed, rows) = pending(&dir)?;
    if parsed.has("--json") {
        print_json(&listed)?;
    } else if rows.is_empty() {
        println!("no approvals pending");
    } else {
        rows.iter().for_each(print_request);
    }
    note_printed(&dir, &rows, &rows.iter().collect::<Vec<_>>())?;
    Ok(0)
}
