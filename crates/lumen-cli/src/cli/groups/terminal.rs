//! Bots, hosts, terminals, ports, search and clipboard.

use super::*;

pub(crate) fn bots(dir: &Path, out: Out) -> Result<i32, CliError> {
    let state = lumen_state::State::headless_with_data_dir(
        dir.to_path_buf(),
        lumen_state::HeadlessRun::NoAgent,
    );
    let rows: Vec<Value> = state
        .bots_list()
        .iter()
        .map(|bot| json!({"id": bot.id, "name": bot.name}))
        .collect();
    out.emit(&json!({"bots": rows}), || {
        if rows.is_empty() {
            println!("no bots");
        }
        for row in &rows {
            println!(
                "{} {}",
                row["id"].as_str().unwrap_or(""),
                row["name"].as_str().unwrap_or("")
            );
        }
    })
}

pub(crate) fn hosts(
    sub: &str,
    parsed: &spec::Parsed,
    mut state: lumen_state::State,
    out: Out,
) -> Result<i32, CliError> {
    match sub {
        "list" => {
            let saved: Vec<Value> = state
                .remote_hosts()
                .iter()
                .map(|host| json!({"name": host.label, "host": host.host, "port": host.port}))
                .collect();
            out.emit(&json!({"hosts": saved}), || {
                if state.remote_hosts().is_empty() {
                    println!("no saved SSH hosts");
                }
                for host in state.remote_hosts() {
                    println!("ssh:{} {}", host.label, host.ssh_command());
                }
            })
        }
        "rm" => {
            let host = needed(parsed, "--host", "host rm")?;
            let matches: Vec<usize> = state
                .remote_hosts()
                .iter()
                .enumerate()
                .filter(|(_, saved)| saved.label == host || saved.host == host)
                .map(|(index, _)| index)
                .collect();
            match matches.as_slice() {
                [index] => {
                    let before = state.remote_hosts().len();
                    state.settings_remote_remove(*index);
                    if state.remote_hosts().len() == before {
                        return Err(CliError::coded("io", format!("could not remove {host}")));
                    }
                    out.emit(&json!({"removed": host}), || println!("removed {host}"))
                }
                [] => Err(CliError::coded(
                    "not_found",
                    format!("no saved host named {host}"),
                )),
                _ => Err(CliError::coded(
                    "ambiguous",
                    format!("several saved hosts match {host}; remove it in the app"),
                )),
            }
        }
        other => Err(invalid_argument(format!(
            "unknown host subcommand '{other}'"
        ))),
    }
}

pub(crate) fn terminal(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    out: Out,
) -> Result<i32, CliError> {
    let number = |name: &str| -> Result<Option<u64>, CliError> {
        flag(parsed, name)
            .map(|text| {
                text.parse()
                    .map_err(|_| invalid_argument(format!("{name} expects a number")))
            })
            .transpose()
    };
    let (method, params) = match sub {
        "list" | "create" | "close" => (sub, json!({})),
        "read" => (
            "read",
            json!({"cursor": number("--cursor")?, "limit": number("--limit")?}),
        ),
        "send" => (
            "send",
            json!({"text": needed(parsed, "--text", "terminal send")?, "enter": parsed.has("--enter")}),
        ),
        "switch" => (
            "selectTab",
            json!({"index": number("--index")?.ok_or_else(|| invalid_argument("terminal switch requires --index"))?}),
        ),
        "rename" => (
            "rename",
            json!({"title": needed(parsed, "--title", "terminal rename")?}),
        ),
        other => {
            return Err(invalid_argument(format!(
                "unknown terminal subcommand '{other}'"
            )));
        }
    };
    // Absent options stay absent, so the app applies its own defaults.
    let params: serde_json::Map<String, Value> = params
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let value = live(dir, &format!("terminal.{method}"), Value::Object(params))?;
    out.emit(&value, || println!("{value}"))
}

pub(crate) fn ports(out: Out) -> Result<i32, CliError> {
    let cwd = std::env::current_dir().map_err(|err| CliError::coded("io", err.to_string()))?;
    let rows: Vec<Value> = lumen_workspace::ports::scan(std::slice::from_ref(&cwd))
        .iter()
        .map(|found| {
            json!({
                "port": found.listener.port, "pid": found.listener.pid,
                "process": found.listener.process, "address": found.listener.address,
            })
        })
        .collect();
    out.emit(&json!({"ports": rows}), || {
        if rows.is_empty() {
            println!("no listening ports belong to this folder");
        }
        for row in &rows {
            println!(
                "{} {} (pid {})",
                row["port"],
                row["process"].as_str().unwrap_or(""),
                row["pid"]
            );
        }
    })
}

pub(crate) fn search(
    parsed: &spec::Parsed,
    state: &lumen_state::State,
    out: Out,
) -> Result<i32, CliError> {
    let query = parsed
        .positionals
        .first()
        .ok_or_else(|| invalid_argument("search requires a query"))?
        .to_lowercase();
    let rows: Vec<Value> = state
        .sessions()
        .iter()
        .filter(|session| session.title.to_lowercase().contains(&query))
        .map(|session| json!({"id": session.id, "title": session.title}))
        .collect();
    out.emit(&json!({"results": rows}), || {
        for row in &rows {
            println!(
                "{} {}",
                row["id"].as_str().unwrap_or(""),
                row["title"].as_str().unwrap_or("")
            );
        }
    })
}

pub(crate) fn clipboard(sub: &str, parsed: &spec::Parsed, out: Out) -> Result<i32, CliError> {
    let unavailable = |err: std::io::Error| CliError::coded("unavailable", err.to_string());
    let macos = cfg!(target_os = "macos");
    if sub == "write" {
        let text = needed(parsed, "--text", "clipboard write")?;
        let (program, args): (&str, &[&str]) = if macos {
            ("pbcopy", &[])
        } else {
            ("xclip", &["-selection", "clipboard"])
        };
        let mut child = lumen_common::proc::command(program)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(unavailable)?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write as _;
            stdin.write_all(text.as_bytes()).map_err(unavailable)?;
        }
        if !child.wait().map_err(unavailable)?.success() {
            return Err(CliError::coded("unavailable", format!("{program} failed")));
        }
        return out.emit(&json!({"written": text.len()}), || {
            println!("copied {} characters", text.chars().count());
        });
    }
    let (program, args): (&str, &[&str]) = if macos {
        ("pbpaste", &[])
    } else {
        ("xclip", &["-o", "-selection", "clipboard"])
    };
    let output = lumen_common::proc::command(program)
        .args(args)
        .output()
        .map_err(unavailable)?;
    if !output.status.success() {
        return Err(CliError::coded("unavailable", format!("{program} failed")));
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    out.emit(&json!({"text": text}), || print!("{text}"))
}
