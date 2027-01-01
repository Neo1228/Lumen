//! `lumen agent` and `lumen terminal-daemon`.

use super::*;

pub(crate) fn agent(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    if matches!(sub, "hooks" | "status" | "") {
        return super::super::agent::run_agent(
            &[sub.to_owned(), maybe_json(json_out)]
                .into_iter()
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>(),
            Some(dir),
        );
    }
    match sub {
        "list" => {
            let value = live(dir, "runs.list", json!({}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "send" => {
            let id = needed(parsed, "--id", "agent send")?;
            let text = needed(parsed, "--text", "agent send")?;
            let value = live(dir, "prompt.send", json!({"session": id, "text": text}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "read" => {
            let id = needed(parsed, "--id", "agent read")?;
            let value = live(
                dir,
                "sessions.read",
                json!({"id": id, "limit": parsed.value("--limit").and_then(|value| value.parse::<u64>().ok())}),
            )?;
            emit(&value, json_out, || println!("{value}"))
        }
        "show" => {
            let id = needed(parsed, "--id", "agent show")?;
            let value = live(dir, "sessions.read", json!({"id": id, "limit": 1}))?;
            emit(&value, json_out, || println!("{value}"))
        }
        "models" => {
            let state = lumen_state::State::headless_with_data_dir(
                dir.to_path_buf(),
                lumen_state::HeadlessRun::NoAgent,
            );
            let status = state.status_json();
            emit(
                &json!({"provider": status["provider"], "model": status["model"]}),
                json_out,
                || {
                    println!(
                        "{}  {}",
                        status["provider"].as_str().unwrap_or(""),
                        status["model"].as_str().unwrap_or("")
                    );
                },
            )
        }
        "installed" => {
            let names = ["claude", "codex", "gemini", "opencode", "aider"];
            let rows: Vec<Value> = names
                .iter()
                .map(|name| json!({"agent": name, "installed": program_on_path(name)}))
                .collect();
            emit(&json!({"agents": rows}), json_out, || {
                for row in &rows {
                    println!(
                        "{}  {}",
                        row["agent"].as_str().unwrap_or(""),
                        if row["installed"] == json!(true) {
                            "installed"
                        } else {
                            "missing"
                        }
                    );
                }
            })
        }
        other => Err(invalid_argument(format!(
            "unknown agent subcommand '{other}'"
        ))),
    }
}

pub(crate) fn terminal_daemon(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let failed = |err: String| CliError::coded("unavailable", err);
    match sub {
        "run" => {
            lumen_core::scratch::sweep_in_background();
            lumen_state::run_terminal_daemon(dir).map_err(failed)?;
            Ok(0)
        }
        "restart" => {
            let sessions = lumen_state::terminal_daemon_status(dir)
                .ok()
                .map(|report| report.sessions.len());
            if let Some(count) = sessions {
                if count > 0 && !parsed.has("--yes") {
                    return Err(invalid_argument(format!(
                        "this stops {count} running terminal session(s); pass --yes to confirm"
                    )));
                }
                lumen_state::stop_terminal_daemon(dir).map_err(failed)?;
            }
            emit(
                &json!({"stopped": sessions.is_some(), "sessions": sessions.unwrap_or(0)}),
                json_out,
                || match sessions {
                    Some(count) => println!(
                        "terminal daemon stopped ({count} session(s)); the next terminal starts a new one"
                    ),
                    None => println!("terminal daemon: not running"),
                },
            )
        }
        _ => match lumen_state::terminal_daemon_status(dir) {
            Ok(report) => {
                let sessions: Vec<Value> = report
                    .sessions
                    .iter()
                    .map(|info| {
                        json!({
                            "key": info.key,
                            "pid": info.pid,
                            "rows": info.rows,
                            "cols": info.cols,
                            "exited": info.exited,
                            "attached": info.attached,
                        })
                    })
                    .collect();
                emit(
                    &json!({
                        "running": true,
                        "pid": report.pid,
                        "version": report.build,
                        "protocol": report.protocol,
                        "socket": report.socket,
                        "sessions": sessions,
                    }),
                    json_out,
                    || {
                        println!(
                            "terminal daemon: running, pid {}, version {}, {} session(s)",
                            report.pid,
                            report.build,
                            report.sessions.len()
                        );
                        for info in &report.sessions {
                            let state = if info.exited {
                                "exited"
                            } else if info.attached {
                                "attached"
                            } else {
                                "detached"
                            };
                            println!("  {}  {state}", info.key);
                        }
                    },
                )
            }
            Err(reason) => emit(
                &json!({"running": false, "reason": reason}),
                json_out,
                || println!("terminal daemon: not running"),
            ),
        },
    }
}
