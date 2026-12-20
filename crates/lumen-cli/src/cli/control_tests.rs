//! The control commands against a live endpoint (a fake app loop answering IPC calls) and the
//! queue fallback when nothing is running.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;

use lumen_platform::ipc::{Cap, RpcError, Server};

use super::run_with_data_dir;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

struct App {
    dir: lumen_core::testutil::TestDir,
    server: Arc<Server>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    seen: Arc<std::sync::Mutex<Vec<(String, serde_json::Value)>>>,
}

impl App {
    fn start() -> Self {
        let dir = lumen_core::testutil::short_temp_dir();
        let server = Arc::new(Server::start(&dir, "9.9.9").expect("server"));
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let worker = {
            let (server, stop, seen) = (server.clone(), stop.clone(), seen.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    for call in server.poll(8) {
                        if let Ok(mut log) = seen.lock() {
                            log.push((call.method.clone(), call.params.clone()));
                        }
                        let reply = match call.method.as_str() {
                            "status" => {
                                Ok(json!({"provider": "fake", "cwd": "/w/a", "sessions": 3}))
                            }
                            "workspaces.list" => Ok(
                                json!({"current": "/w/a", "windows": [{"path": "/w/a"}], "projects": []}),
                            ),
                            "approvals.list" => Ok(
                                json!({"approvals": [{"id": 7, "tool": "bash", "detail": "ls"}]}),
                            ),
                            "approvals.resolve" | "prompt.send" | "open.file"
                            | "open.workspace" | "app.quit" => Ok(json!({"ok": true})),
                            "notes.list" => Ok(
                                json!({"notes": [{"file": "a.md", "title": "A", "modified": 1, "size": 2}]}),
                            ),
                            "notes.add" => Ok(json!({"file": "a.md", "title": "A"})),
                            "runs.list" => {
                                Ok(json!({"busy": false, "active_agents": 2, "queued_prompts": 1}))
                            }
                            "sessions.read" => Ok(
                                json!({"id": "s1", "title": "First", "messages": [{"role": "user", "text": "hi"}]}),
                            ),
                            "browser.tabs" => Ok(
                                json!({"tabs": [{"id": "b1", "title": "Docs", "url": "https://lumen.test"}]}),
                            ),
                            "browser.navigate" => Ok(json!({"requested": true})),
                            _ => Err(RpcError::new("not_implemented", "fake")),
                        };
                        call.reply(reply);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
        };
        Self {
            dir,
            server,
            stop,
            worker: Some(worker),
            seen,
        }
    }

    fn run(&self, words: &[&str]) -> Result<i32, crate::error::CliError> {
        run_with_data_dir(&args(words), Some(&self.dir))
    }

    fn methods(&self) -> Vec<String> {
        self.seen
            .lock()
            .map(|log| log.iter().map(|(method, _)| method.clone()).collect())
            .unwrap_or_default()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn workspaces_and_approvals_talk_to_the_running_app() {
    let app = App::start();
    assert_eq!(app.run(&["workspaces", "--json"]).expect("workspaces"), 0);
    assert_eq!(app.run(&["approvals"]).expect("list"), 0);
    assert_eq!(app.run(&["approvals", "approve", "7"]).expect("approve"), 0);
    assert_eq!(app.run(&["approvals", "deny", "7"]).expect("deny"), 0);
    assert!(app.run(&["approvals", "approve", "x"]).is_err());
    assert_eq!(
        app.methods(),
        [
            "workspaces.list",
            "approvals.list",
            "approvals.resolve",
            "approvals.resolve"
        ]
    );
}

#[test]
fn session_send_and_open_prefer_the_endpoint_and_skip_the_queue() {
    let app = App::start();
    assert_eq!(
        app.run(&["session", "send", "do the thing"]).expect("send"),
        0
    );
    let work = app.dir.join("w");
    std::fs::create_dir_all(&work).expect("dir");
    assert_eq!(
        app.run(&["open", work.to_str().expect("utf8")])
            .expect("open"),
        0
    );
    assert!(app.methods().contains(&"prompt.send".to_owned()));
    assert!(app.methods().contains(&"open.workspace".to_owned()));
    assert!(
        !lumen_companion::cli_queue::queue_path(&app.dir).exists(),
        "nothing was queued"
    );
}

#[test]
fn without_a_running_app_prompts_and_opens_fall_back_to_the_queue() {
    let dir = lumen_core::testutil::short_temp_dir();
    assert_eq!(
        run_with_data_dir(&args(&["session", "send", "later"]), Some(&dir)).expect("send"),
        0
    );
    assert!(lumen_companion::cli_queue::queue_path(&dir).exists());
    let err = run_with_data_dir(&args(&["workspaces"]), Some(&dir)).expect_err("needs the app");
    assert!(err.to_string().contains("not running"), "{err}");
    assert_eq!(
        run_with_data_dir(&args(&["ipc", "status"]), Some(&dir)).expect("status"),
        1
    );
}

#[test]
fn ipc_tokens_are_issued_listed_and_revoked_through_the_cli() {
    let app = App::start();
    assert_eq!(
        app.run(&[
            "ipc",
            "issue",
            "--label",
            "ci",
            "--caps",
            "read,prompt",
            "--ttl",
            "600"
        ])
        .expect("issue"),
        0
    );
    assert!(app.run(&["ipc", "issue", "--caps", "root"]).is_err());
    let tokens = app.server.tokens().list();
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].caps, [Cap::Read, Cap::Prompt]);
    assert_eq!(app.run(&["ipc", "tokens"]).expect("list"), 0);
    assert_eq!(
        app.run(&["ipc", "revoke", &tokens[0].id]).expect("revoke"),
        0
    );
    assert!(app.server.tokens().list().is_empty());
    assert_eq!(app.run(&["ipc", "status"]).expect("status"), 0);
    let before = app.server.tokens().master().expect("master");
    assert_eq!(app.run(&["ipc", "rotate"]).expect("rotate"), 0);
    assert_ne!(app.server.tokens().master().expect("master"), before);
}

#[test]
fn update_signing_tools_round_trip_and_refuse_to_overwrite_keys() {
    let dir = lumen_core::testutil::temp_dir("cli-update-keys");
    let out = dir.join("keys");
    let out_s = out.to_str().expect("utf8");
    assert_eq!(
        run_with_data_dir(&args(&["update", "keygen", "--out", out_s]), Some(&dir))
            .expect("keygen"),
        0
    );
    assert!(run_with_data_dir(&args(&["update", "keygen", "--out", out_s]), Some(&dir)).is_err());
    let file = dir.join("SHA256SUMS");
    std::fs::write(&file, "abc  file\n").expect("write");
    let key = out.join("lumen-update.key");
    let file_s = file.to_str().expect("utf8");
    assert_eq!(
        run_with_data_dir(
            &args(&[
                "update",
                "sign",
                "--key",
                key.to_str().expect("utf8"),
                file_s
            ]),
            Some(&dir)
        )
        .expect("sign"),
        0
    );
    let pubkey = out.join("lumen-update.pub");
    let verify = |path: &str| {
        run_with_data_dir(
            &args(&[
                "update",
                "verify",
                "--pub",
                pubkey.to_str().expect("utf8"),
                path,
            ]),
            Some(&dir),
        )
    };
    assert_eq!(verify(file_s).expect("verify"), 0);
    std::fs::write(&file, "tampered  file\n").expect("write");
    assert!(verify(file_s).is_err());
}

#[test]
fn telemetry_command_reports_off_by_default() {
    let dir = lumen_core::testutil::temp_dir("cli-telemetry");
    assert_eq!(
        run_with_data_dir(&args(&["telemetry"]), Some(&dir)).expect("status"),
        0
    );
    assert_eq!(
        run_with_data_dir(&args(&["telemetry", "log"]), Some(&dir)).expect("log"),
        0
    );
    assert_eq!(
        run_with_data_dir(&args(&["telemetry", "delete"]), Some(&dir)).expect("delete"),
        0
    );
    assert!(
        run_with_data_dir(&args(&["telemetry", "enable"]), Some(&dir)).is_err(),
        "consent is given in the app, not the CLI"
    );
}

#[test]
fn mcp_serve_rejects_bad_capabilities() {
    let dir = lumen_core::testutil::temp_dir("cli-mcp");
    assert!(
        run_with_data_dir(&args(&["mcp", "serve", "--caps", "read,root"]), Some(&dir)).is_err()
    );
    assert!(run_with_data_dir(&args(&["mcp"]), Some(&dir)).is_err());
}

#[test]
fn crash_and_telemetry_endpoints_validate_and_reports_can_be_listed_and_deleted() {
    let dir = lumen_core::testutil::temp_dir("cli-crash");
    let store = lumen_platform::crash::Store::new(&dir);
    store
        .add(lumen_platform::crash::Report::new(
            "boom",
            "x.rs:1:1",
            "main",
            "",
            vec![],
            10,
        ))
        .expect("add");
    assert_eq!(
        run_with_data_dir(&args(&["crash"]), Some(&dir)).expect("list"),
        0
    );
    let id = store.all()[0].id.clone();
    assert_eq!(
        run_with_data_dir(&args(&["crash", "show", &id]), Some(&dir)).expect("show"),
        0
    );
    assert!(run_with_data_dir(&args(&["crash", "show", "nope"]), Some(&dir)).is_err());
    assert!(
        run_with_data_dir(
            &args(&["crash", "endpoint", "http://collector.invalid/x"]),
            Some(&dir)
        )
        .is_err()
    );
    assert_eq!(
        run_with_data_dir(
            &args(&["crash", "endpoint", "https://collector.invalid/x"]),
            Some(&dir)
        )
        .expect("endpoint"),
        0
    );
    assert_eq!(
        run_with_data_dir(&args(&["crash", "delete", &id]), Some(&dir)).expect("delete"),
        0
    );
    assert!(store.all().is_empty());
    assert!(
        run_with_data_dir(
            &args(&["telemetry", "endpoint", "http://collector.invalid/x"]),
            Some(&dir)
        )
        .is_err()
    );
    assert_eq!(
        run_with_data_dir(
            &args(&["telemetry", "endpoint", "https://collector.invalid/in"]),
            Some(&dir)
        )
        .expect("endpoint"),
        0
    );
    assert_eq!(
        run_with_data_dir(&args(&["telemetry", "endpoint"]), Some(&dir)).expect("clear"),
        0
    );
}

#[test]
fn status_prefers_the_running_app_and_falls_back_to_stored_state() {
    let app = App::start();
    assert_eq!(app.run(&["status", "--json"]).expect("live status"), 0);
    assert!(app.methods().contains(&"status".to_owned()));
    let idle = lumen_core::testutil::short_temp_dir();
    assert_eq!(
        run_with_data_dir(&args(&["status"]), Some(&idle)).expect("stored status"),
        0
    );
}

#[test]
fn live_commands_reach_the_running_app() {
    let app = App::start();
    assert_eq!(
        app.run(&["notes", "list", "--json"]).expect("notes list"),
        0
    );
    assert_eq!(
        app.run(&["notes", "add", "remember", "this"])
            .expect("notes add"),
        0
    );
    assert_eq!(app.run(&["runs"]).expect("runs"), 0);
    assert_eq!(
        app.run(&["sessions", "show", "s1", "--limit", "5", "--json"])
            .expect("session show"),
        0
    );
    assert_eq!(app.run(&["browser", "tabs"]).expect("tabs"), 0);
    assert_eq!(
        app.run(&["browser", "navigate", "https://lumen.test"])
            .expect("navigate"),
        0
    );
    assert_eq!(app.run(&["quit"]).expect("quit"), 0);
    assert_eq!(
        app.run(&["open-url", "--url", "https://lumen.test/docs"])
            .expect("open-url"),
        0
    );
    assert_eq!(
        app.run(&["https://lumen.test/as-browser"])
            .expect("bare url"),
        0
    );
    assert!(
        app.run(&["open-url", "--url", "file:///etc/passwd"])
            .is_err()
    );
    assert!(app.run(&["notes", "add"]).is_err());
    let methods = app.methods();
    for want in [
        "notes.list",
        "notes.add",
        "runs.list",
        "sessions.read",
        "browser.tabs",
        "browser.navigate",
        "app.quit",
    ] {
        assert!(
            methods.iter().any(|m| m == want),
            "missing {want} in {methods:?}"
        );
    }
    let seen = app.seen.lock().map(|log| log.clone()).unwrap_or_default();
    assert!(
        seen.iter()
            .any(|(m, p)| m == "notes.add" && p["text"] == "remember this")
    );
    assert!(
        seen.iter()
            .any(|(m, p)| m == "sessions.read" && p["id"] == "s1" && p["limit"] == 5)
    );
}

#[test]
fn window_and_project_commands_read_registry_and_project_store() {
    let dir = lumen_core::testutil::short_temp_dir();
    let workspace = dir.join("proj");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let handle = lumen_state::window_registry::WindowHandle::register(&dir, Some(&workspace))
        .expect("window registered");
    let id = handle.id().to_owned();
    let run = |words: &[&str]| run_with_data_dir(&args(words), Some(&dir));
    assert_eq!(run(&["window", "list", "--json"]).expect("window list"), 0);
    assert_eq!(
        run(&["window", "focus", &id, "--json"]).expect("window focus"),
        0
    );
    assert_eq!(
        run(&["window", "focus", workspace.to_str().expect("utf8")]).expect("focus by workspace"),
        0
    );
    assert!(run(&["window", "focus", "nope"]).is_err());
    assert!(run(&["window", "bogus"]).is_err());

    let projects = dir.join("projects.json");
    std::fs::write(
        &projects,
        r#"{"active":"p1","projects":[{"id":"p1","name":"Alpha","task_root":"/tmp","members":[{"name":"core","path":"/tmp/core","base_ref":"main"}]}]}"#,
    )
    .expect("projects file");
    assert_eq!(
        run(&["project", "list", "--json"]).expect("project list"),
        0
    );
    assert!(run(&["project", "bogus"]).is_err());
    drop(handle);
}
