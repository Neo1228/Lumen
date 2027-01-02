//! A fake plugin for tests: the test binary itself, re-run with `LUMEN_FAKE_PLUGIN=<mode>`. The
//! "test" below is a no-op in a normal run and becomes the plugin's main loop when the variable is
//! set, speaking the real stdio JSON-RPC protocol.

#[cfg(unix)]
use super::process::SpawnSpec;
use super::rpc::{self, Incoming};
use serde_json::{Value, json};
use std::io::{BufRead as _, Write as _};
#[cfg(unix)]
use std::path::PathBuf;
use std::time::Duration;

#[cfg(unix)]
pub(crate) fn spec(mode: &str, data_dir: &std::path::Path, cwd: &std::path::Path) -> SpawnSpec {
    SpawnSpec {
        program: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lumen-workspace-tests")),
        args: [
            "--exact",
            "plugins::v2::fakeplugin::fake_plugin_main",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(str::to_owned)
        .to_vec(),
        env: vec![("LUMEN_FAKE_PLUGIN".to_owned(), mode.to_owned())],
        cwd: cwd.to_path_buf(),
        data_dir: data_dir.to_path_buf(),
        init_timeout: Duration::from_secs(3),
        sandbox: super::sandbox::SandboxMode::Off,
    }
}

fn send(line: &str) {
    let mut out = std::io::stdout().lock();
    // The harness prints "test name ... " without a newline first; start on a fresh line.
    let _ = writeln!(out, "\n{line}");
    let _ = out.flush();
}

/// Call a host method and wait for its answer (lines for other ids are skipped).
fn call(
    lines: &mut impl Iterator<Item = String>,
    id: u64,
    method: &str,
    params: &Value,
) -> Result<Value, i64> {
    send(&rpc::request(id, method, params));
    for line in lines.by_ref() {
        if let Ok(Incoming::Response { id: got, result }) = rpc::parse_line(&line)
            && got == json!(id)
        {
            return result.map_err(|err| err.code);
        }
    }
    Err(-1)
}

#[test]
fn fake_plugin_main() {
    let Ok(mode) = lumen_common::proc::login_env::var("LUMEN_FAKE_PLUGIN") else {
        return;
    };
    if mode == "crash-at-start" {
        std::process::exit(3);
    }
    if mode == "silent" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    eprintln!("fake plugin started in mode {mode}");
    if mode == "noisy" {
        for line in 0..2000 {
            eprintln!("noise {line}");
        }
    }
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines().map_while(Result::ok);
    let mut next_id = 1000;
    while let Some(line) = lines.next() {
        match rpc::parse_line(&line) {
            Ok(Incoming::Request { id, method, params }) => match method.as_str() {
                "initialize" => {
                    send(&rpc::response_ok(&id, &json!({"ready": true})));
                    send(&rpc::notification(
                        "log",
                        &json!({"message": "initialized"}),
                    ));
                    if mode == "deaf" {
                        std::thread::sleep(Duration::from_secs(30));
                    }
                    if mode == "crash-after-init" {
                        std::process::exit(4);
                    }
                }
                "commands/run" => {
                    next_id += 1;
                    let command = params["command"].as_str().unwrap_or_default().to_owned();
                    let answer = match command.as_str() {
                        "store" => {
                            let stored = call(
                                &mut lines,
                                next_id,
                                "storage.set",
                                &json!({"key": "last", "value": params["args"]}),
                            );
                            json!({"stored": stored.is_ok()})
                        }
                        "forbidden" => {
                            let result = call(
                                &mut lines,
                                next_id,
                                "fs.read",
                                &json!({"root": "workspace", "path": "x"}),
                            );
                            json!({"code": result.err()})
                        }
                        "status" => {
                            let result = call(
                                &mut lines,
                                next_id,
                                "statusBar.update",
                                &json!({"id": "s", "text": "from plugin"}),
                            );
                            json!({"ok": result.is_ok()})
                        }
                        _ => json!({"echo": params["args"]}),
                    };
                    send(&rpc::response_ok(&id, &answer));
                }
                "shutdown" => {
                    send(&rpc::response_ok(&id, &Value::Null));
                }
                "hook" if mode == "gate-error" => send(&rpc::response_err(
                    &id,
                    -32000,
                    &format!("\u{1b}[2Jred\nline\u{202e} {}", "x".repeat(5_000)),
                    None,
                )),
                "hook" if mode.starts_with("gate-") => {
                    let call = &params["payload"];
                    let refuse = |reason: &str| json!({"decision": "refuse", "reason": reason});
                    let answer = match mode.as_str() {
                        "gate-exit" => std::process::exit(5),
                        "gate-silent" => continue,
                        "gate-no-rm" if call["arguments"]["command"] == "rm -r build" => {
                            refuse(&format!("{} may not remove", call["agent"]))
                        }
                        "gate-no-rm" => json!({"decision": "pass"}),
                        "gate-allow" => json!({"decision": "allow", "arguments": {}}),
                        _ => json!("fine"),
                    };
                    send(&rpc::response_ok(&id, &answer));
                }
                other => send(&rpc::response_err(
                    &id,
                    -32601,
                    &format!("unknown {other}"),
                    None,
                )),
            },
            Ok(Incoming::Notification { method, params }) => {
                if method == "exit" {
                    return;
                }
                if method == "hook" || method == "event" {
                    next_id += 1;
                    let _ = call(
                        &mut lines,
                        next_id,
                        "storage.set",
                        &json!({"key": format!("seen-{method}"), "value": params}),
                    );
                }
            }
            _ => {}
        }
    }
}
