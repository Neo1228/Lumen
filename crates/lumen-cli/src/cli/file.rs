//! `lumen file open`: read a workspace file (bounded) and queue it for the desktop app.

use crate::error::CliError;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::json;

use lumen_companion::cli_queue::{self, CliRequest};

use super::{invalid_argument, spec};

const MAX_FILE_BYTES: u64 = 512 * 1024;

pub(super) fn run_file(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(invalid_argument("usage: lumen file open <path> [options]"));
    };
    if subcommand != "open" {
        return Err(invalid_argument(format!(
            "unknown file subcommand '{subcommand}'. Try: lumen help"
        )));
    }
    let Some((command, _)) = spec::find(&["file".to_owned(), "open".to_owned()]) else {
        return Err("internal: `file open` is missing from the command table".into());
    };
    let parsed = spec::parse(command, &args[1..])?;
    let json_out = parsed.has("--json");
    let workspace = parsed.value("--workspace").map(str::to_owned);
    let line = parsed
        .value("--line")
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|_| invalid_argument("--line expects a positive number"))
        })
        .transpose()?;
    let column = parsed
        .value("--column")
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|_| invalid_argument("--column expects a positive number"))
        })
        .transpose()?;
    let mut paths = parsed.positionals.clone().into_iter();
    let target = paths
        .next()
        .ok_or_else(|| invalid_argument("file open requires <path>"))?;
    if paths.next().is_some() {
        return Err(invalid_argument("file open accepts one path"));
    }
    let workspace_dir = match workspace {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir()
            .map_err(|err| format!("error: io: could not determine current directory: {err}"))?,
    };
    let workspace_canon = lumen_core::paths::canonicalize(&workspace_dir).map_err(|err| {
        invalid_argument(format!(
            "workspace is not accessible: {}: {err}",
            workspace_dir.display()
        ))
    })?;
    if !workspace_canon.is_dir() {
        return Err(invalid_argument(format!(
            "workspace is not a directory: {}",
            workspace_canon.display()
        )));
    }
    let candidate = {
        let path = Path::new(&target);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            workspace_canon.join(path)
        }
    };
    let canonical = lumen_core::paths::canonicalize(&candidate)
        .map_err(|err| format!("error: not_found: {}: {err}", candidate.display()))?;
    if !canonical.starts_with(&workspace_canon) {
        return Err(format!(
            "error: permission_denied: path is outside workspace: {}",
            canonical.display()
        )
        .into());
    }
    let metadata = std::fs::metadata(&canonical)
        .map_err(|err| format!("error: io: {}: {err}", canonical.display()))?;
    if !metadata.is_file() {
        return Err(invalid_argument(format!(
            "not a regular file: {}",
            canonical.display()
        )));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(format!(
            "error: too_large: file is {} bytes (limit {} bytes)",
            metadata.len(),
            MAX_FILE_BYTES
        )
        .into());
    }
    let file = std::fs::File::open(&canonical)
        .map_err(|err| format!("error: io: {}: {err}", canonical.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("error: io: {}: {err}", canonical.display()))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("error: too_large: file exceeds {} bytes", MAX_FILE_BYTES).into());
    }
    if std::str::from_utf8(&bytes).is_err() {
        return Err(format!(
            "error: invalid_utf8: file is not valid UTF-8: {}",
            canonical.display()
        )
        .into());
    }
    let size = bytes.len() as u64;
    let lines =
        bytes.iter().filter(|byte| **byte == b'\n').count() + usize::from(!bytes.is_empty());
    let path_string = canonical.to_string_lossy().into_owned();
    let data_dir = data_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(lumen_state::default_data_dir);
    let mut params = json!({ "path": path_string });
    if let Some(line) = line {
        params["line"] = json!(line);
    }
    if let Some(column) = column {
        params["column"] = json!(column);
    }
    // Only fall back to the queue when no app answers; a live error is the user's answer.
    let queued = match super::control::try_live(&data_dir, "open.file", params) {
        Some(Ok(_)) => true,
        Some(Err(err)) => return Err(err),
        None => cli_queue::enqueue(
            &data_dir,
            CliRequest::OpenFile {
                path: path_string.clone(),
            },
        )
        .is_ok(),
    };
    let payload = json!({
        "path": path_string,
        "size": size,
        "lines": lines,
        "line": line,
        "column": column,
        "focus": parsed.has("--focus"),
        "queued": queued,
    });
    if json_out {
        println!("{}", super::json_result(&payload)?);
    } else {
        println!(
            "{} ({lines} lines, {size} bytes, queued={queued})",
            canonical.display()
        );
    }
    Ok(0)
}
