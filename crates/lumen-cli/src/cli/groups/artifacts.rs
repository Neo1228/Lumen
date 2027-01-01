//! `lumen artifacts`.

use super::*;

pub(crate) fn artifacts(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let mut state = lumen_state::State::headless_with_data_dir(
        dir.to_path_buf(),
        lumen_state::HeadlessRun::NoAgent,
    );
    state.artifacts_refresh();
    match sub {
        "list" => {
            let rows: Vec<Value> = state
                .artifacts()
                .iter()
                .map(|artifact| json!({"path": artifact.path, "abs_path": artifact.abs_path.display().to_string(), "action": artifact.action}))
                .collect();
            emit(&json!({"artifacts": rows}), json_out, || {
                for row in &rows {
                    println!("{}", row["path"]);
                }
            })
        }
        "delete" => {
            let id = parsed
                .value("--id")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("artifacts delete requires an artifact id"))?;
            let link = state.share_links().into_iter().find(|link| {
                link.id == id || link.local_path.as_deref() == Some(id.as_str()) || link.url == id
            });
            let Some(link) = link else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no shared artifact '{id}'"),
                ));
            };
            if !state.sharing_revoke(&link.id) {
                return Err(CliError::coded(
                    "io",
                    format!("could not delete shared artifact '{id}'"),
                ));
            }
            emit(&json!({"deleted": link.id}), json_out, || {
                println!("deleted {}", link.id)
            })
        }
        "share" | "update" => {
            let file = parsed
                .value("--file")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument(format!("artifacts {sub} requires --file FILE")))?;
            let artifacts = state.artifacts();
            let Some(index) = artifacts.iter().position(|artifact| {
                artifact.path == file
                    || artifact.abs_path.display().to_string() == file
                    || artifact.abs_path == Path::new(&file)
            }) else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no artifact '{file}'"),
                ));
            };
            if sub == "update"
                && let Some(previous) = state.share_links().into_iter().find(|link| {
                    link.local_path.as_deref() == Some(file.as_str()) || link.url == file
                })
            {
                state.sharing_revoke(&previous.id);
            }
            state.artifacts_select(index);
            let link = state
                .share_active_artifact()
                .ok_or_else(|| CliError::coded("io", "could not publish the artifact bundle"))?;
            let shown = if link.destination == lumen_state::DestinationKind::FileExport {
                link.local_path.clone().unwrap_or_else(|| link.url.clone())
            } else {
                link.url.clone()
            };
            emit(
                &json!({"id": link.id, "url": link.url, "path": link.local_path, "shown": shown}),
                json_out,
                || println!("{shown}"),
            )
        }
        "unshare" => {
            let file = parsed
                .value("--file")
                .map(str::to_owned)
                .or_else(|| parsed.positionals.first().cloned())
                .ok_or_else(|| invalid_argument("artifacts unshare requires --file FILE"))?;
            let Some(link) = state.share_links().into_iter().find(|link| {
                link.id == file
                    || link.local_path.as_deref() == Some(file.as_str())
                    || link.url == file
            }) else {
                return Err(CliError::coded(
                    "not_found",
                    format!("no shared artifact '{file}'"),
                ));
            };
            if !state.sharing_revoke(&link.id) {
                return Err(CliError::coded(
                    "io",
                    "could not revoke the shared artifact",
                ));
            }
            emit(&json!({"unshared": link.id}), json_out, || {
                println!("unshared {}", link.id)
            })
        }
        other => Err(invalid_argument(format!(
            "unknown artifacts subcommand '{other}'"
        ))),
    }
}

pub(crate) fn diagnostics(dir: &Path, json_out: bool) -> Result<i32, CliError> {
    let pid = std::process::id();
    let rss_kb = lumen_common::proc::command("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0);
    let state = lumen_state::State::headless_with_data_dir(
        dir.to_path_buf(),
        lumen_state::HeadlessRun::NoAgent,
    );
    let doc = json!({
        "pid": pid,
        "rss_bytes": rss_kb * 1024,
        "sessions": state.sessions().len(),
        "app": "lumen-cli",
    });
    emit(&doc, json_out, || {
        println!(
            "pid {pid}, {} MiB RSS, {} sessions",
            rss_kb / 1024,
            state.sessions().len()
        );
    })
}

pub(crate) fn program_on_path(name: &str) -> bool {
    lumen_common::proc::login_env::var_os("PATH")
        .is_some_and(|paths| lumen_core::proc::find_on_path(name, &paths).is_some())
}

pub(crate) fn mcp_list(dir: &Path, out: Out) -> Result<i32, CliError> {
    let config: Value = match std::fs::read_to_string(dir.join("mcp.json")) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|err| CliError::coded("invalid", format!("mcp.json: {err}")))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(err) => return Err(CliError::coded("io", format!("mcp.json: {err}"))),
    };
    let servers: Vec<Value> = config["mcpServers"]
        .as_object()
        .map(|servers| {
            servers
                .iter()
                .map(|(id, spec)| json!({"id": id, "command": spec["command"], "url": spec["url"]}))
                .collect()
        })
        .unwrap_or_default();
    out.emit(&json!({"servers": servers}), || {
        if servers.is_empty() {
            println!("no MCP servers configured");
        }
        for server in &servers {
            println!(
                "{} {}",
                server["id"].as_str().unwrap_or(""),
                server["command"]
                    .as_str()
                    .or_else(|| server["url"].as_str())
                    .unwrap_or("")
            );
        }
    })
}
