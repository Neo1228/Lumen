//! `lumen session send`: queue a prompt for the running desktop app.

use crate::error::CliError;
use std::path::{Path, PathBuf};

use serde_json::json;

use lumen_companion::cli_queue::{self, CliRequest};

use super::{invalid_argument, spec};

pub(super) fn run_session(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(invalid_argument(
            "usage: lumen session send <prompt> [options]",
        ));
    };
    if subcommand != "send" {
        return Err(invalid_argument(format!(
            "unknown session subcommand '{subcommand}'. Try: lumen help"
        )));
    }
    let Some((command, _)) = spec::find(&["session".to_owned(), "send".to_owned()]) else {
        return Err("internal: `session send` is missing from the command table".into());
    };
    let parsed = spec::parse(command, &args[1..])?;
    let json_out = parsed.has("--json");
    let workspace = parsed.value("--workspace").map(str::to_owned);
    let prompt = parsed.positionals.join(" ");
    if prompt.trim().is_empty() {
        return Err(invalid_argument(format!(
            "usage: lumen {}",
            command.usage()
        )));
    }
    let workspace = match workspace {
        Some(dir) => {
            let path = PathBuf::from(&dir);
            if !path.is_dir() {
                return Err(invalid_argument(format!(
                    "workspace is not a directory: {dir}"
                )));
            }
            Some(
                std::fs::canonicalize(&path)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned(),
            )
        }
        None => None,
    };
    let data_dir = data_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(lumen_state::default_data_dir);
    if let Some(live) = super::control::try_live(
        &data_dir,
        "prompt.send",
        json!({ "text": prompt, "workspace": workspace }),
    ) {
        live?;
        let payload =
            json!({ "queued": true, "via": "ipc", "prompt": prompt, "workspace": workspace });
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
            );
        } else {
            println!("Sent prompt to the running app");
        }
        return Ok(0);
    }
    let file = cli_queue::enqueue(
        &data_dir,
        CliRequest::SendPrompt {
            text: prompt.clone(),
            workspace: workspace.clone(),
            session: None,
        },
    )?;
    let payload = json!({
        "queued": true,
        "file": file.to_string_lossy(),
        "prompt": prompt,
        "workspace": workspace,
    });
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        println!("Queued prompt for the desktop app: {}", file.display());
    }
    Ok(0)
}
