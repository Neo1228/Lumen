//! The MCP client against a real child process (`stub_server.py`, a spec-conformant stdio server): every
//! failure mode a server can show, driven through `McpManager` and `McpConfig`.

use super::client::CALL_TIMEOUT_OVERRIDE;
use super::config::{McpConfig, McpServerConfig};
use super::manager::McpManager;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const STUB: &str = include_str!("stub_server.py");

struct Fixture {
    dir: lumen_common::testutil::TestDir,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mcp-stub", tag);
        assert!(fs::write(dir.join("stub.py"), STUB).is_ok());
        Self { dir }
    }

    fn log(&self) -> PathBuf {
        self.dir.join("stub.log")
    }

    fn log_text(&self) -> String {
        fs::read_to_string(self.log()).unwrap_or_default()
    }

    fn server(&self, name: &str, env: &[(&str, &str)]) -> McpServerConfig {
        let mut vars: BTreeMap<String, String> = env
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        vars.insert("STUB_LOG".to_string(), self.log().display().to_string());
        McpServerConfig {
            name: name.to_string(),
            command: "python3".to_string(),
            args: vec![self.dir.join("stub.py").display().to_string()],
            env: vars,
            url: None,
            headers: BTreeMap::new(),
        }
    }

    fn manager(&self, env: &[(&str, &str)]) -> McpManager {
        let config = McpConfig {
            servers: vec![self.server("stub", env)],
            warnings: Vec::new(),
        };
        McpManager::start_isolated(&self.dir, config)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn names(manager: &mut McpManager) -> Vec<String> {
    manager
        .tool_definitions()
        .iter()
        .filter_map(|def| def.pointer("/function/name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

fn call(manager: &mut McpManager, tool: &str, args: Value) -> Result<String, String> {
    Ok(manager.call_tool(&format!("mcp__stub__{tool}"), &args)?)
}

#[test]
fn handshake_negotiates_the_revision_the_server_picks() {
    let fx = Fixture::new("version");
    let mut latest = fx.manager(&[]);
    assert!(latest.warnings.is_empty(), "{:?}", latest.warnings);
    assert_eq!(
        latest.negotiated(),
        vec![("stub".to_string(), "2025-06-18".to_string())]
    );
    assert_eq!(names(&mut latest), vec!["mcp__stub__echo"]);
    assert_eq!(
        call(&mut latest, "echo", json!({"text": "hi"})),
        Ok("echo:hi".to_string())
    );

    // An older server answers with the revision it speaks.
    assert!(fs::write(fx.dir.join("version.txt"), "2024-11-05").is_ok());
    let mut older = fx.manager(&[]);
    assert_eq!(
        older.negotiated(),
        vec![("stub".to_string(), "2024-11-05".to_string())]
    );
    assert_eq!(
        call(&mut older, "echo", json!({"text": "old"})),
        Ok("echo:old".to_string())
    );

    // A revision we do not know is refused with the list we do know.
    assert!(fs::write(fx.dir.join("version.txt"), "1999-01-01").is_ok());
    let refused = fx.manager(&[]);
    assert!(refused.negotiated().is_empty());
    let warning = refused.warnings.first().cloned().unwrap_or_default();
    assert!(
        warning.contains("1999-01-01") && warning.contains("2025-06-18"),
        "{warning}"
    );
}

#[test]
fn tool_errors_structured_output_and_unknown_tools() {
    let fx = Fixture::new("results");
    let mut manager = fx.manager(&[]);
    assert_eq!(
        manager_call_unlisted(&mut manager, "fail"),
        Err("tool said no".to_string()),
        "isError results become tool errors"
    );
    assert_eq!(
        manager_call_unlisted(&mut manager, "structured"),
        Ok(r#"{"answer":42}"#.to_string()),
        "2025-06-18 structuredContent is used when there is no text"
    );
    let rpc_error = manager_call_unlisted(&mut manager, "nonexistent")
        .err()
        .unwrap_or_default();
    assert!(
        rpc_error.contains("-32602") && rpc_error.contains("unknown tool"),
        "{rpc_error}"
    );
    let unknown = call(&mut manager, "never_listed", json!({}))
        .err()
        .unwrap_or_default();
    assert!(unknown.contains("unknown MCP tool"), "{unknown}");
}

#[test]
fn a_tools_list_changed_notification_refreshes_the_tools_on_the_next_turn() {
    let fx = Fixture::new("listchanged");
    let mut manager = fx.manager(&[]);
    // The stub only knows `bump` through the model-visible list when it is real: expose it by name.
    assert_eq!(names(&mut manager), vec!["mcp__stub__echo"]);
    // `bump` is not listed, so call the server directly through the route the manager would use.
    let direct = manager.call_tool("mcp__stub__echo", &json!({"text": "x"}));
    assert!(direct.is_ok());
    let server_bump = manager_call_unlisted(&mut manager, "bump");
    assert_eq!(server_bump, Ok("bumped".to_string()));
    assert_eq!(
        names(&mut manager),
        vec!["mcp__stub__echo", "mcp__stub__second"],
        "the added tool is offered on the next turn"
    );
}

/// Call a tool the server accepts but did not list (like a tool added later), via the route of `echo`.
fn manager_call_unlisted(manager: &mut McpManager, tool: &str) -> Result<String, String> {
    Ok(manager.call_unlisted_for_test("mcp__stub__echo", tool, &json!({}))?)
}

#[test]
fn server_pings_and_unsupported_requests_are_answered_while_a_call_waits() {
    let fx = Fixture::new("unsolicited");
    let mut manager = fx.manager(&[]);
    assert_eq!(
        manager_call_unlisted(&mut manager, "ping_first"),
        Ok("pinged".to_string())
    );
    assert_eq!(
        manager_call_unlisted(&mut manager, "ask_sampling"),
        Ok("asked".to_string())
    );
    let log = fx.log_text();
    assert!(
        log.contains("pong"),
        "ping must be answered with an empty result: {log}"
    );
    assert!(
        log.contains("sampling-refused -32601"),
        "unoffered capabilities get method-not-found: {log}"
    );
}

#[test]
fn a_call_that_times_out_is_cancelled_and_the_connection_stays_usable() {
    let fx = Fixture::new("timeout");
    let mut manager = fx.manager(&[]);
    CALL_TIMEOUT_OVERRIDE.with(|slot| slot.set(Some(Duration::from_millis(400))));
    let started = Instant::now();
    let slow = manager_call_unlisted(&mut manager, "slow");
    CALL_TIMEOUT_OVERRIDE.with(|slot| slot.set(None));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the call must not wait for the server"
    );
    assert!(
        slow.as_ref()
            .err()
            .is_some_and(|err| err.contains("timed out")),
        "{slow:?}"
    );
    // The server is told to stop working on it (spec: cancellation), by the id of that request.
    let deadline = Instant::now() + Duration::from_secs(3);
    while !fx.log_text().contains("cancelled") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        fx.log_text().contains("cancelled"),
        "no cancellation was sent: {}",
        fx.log_text()
    );
}

#[test]
fn stop_interrupts_a_waiting_tool_call_and_tells_the_server() {
    let fx = Fixture::new("stop");
    let mut manager = fx.manager(&[]);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = std::sync::Arc::clone(&cancel);
    let presser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let started = Instant::now();
    let slow = crate::native::cancel_scope(&cancel, || manager_call_unlisted(&mut manager, "slow"));
    assert!(presser.join().is_ok());
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "Stop must not wait out the call timeout"
    );
    assert!(
        slow.as_ref()
            .err()
            .is_some_and(|err| err.contains("cancelled")),
        "{slow:?}"
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while !fx.log_text().contains("cancelled") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(fx.log_text().contains("cancelled"), "{}", fx.log_text());
}

#[test]
fn oversized_results_are_rejected_or_capped_and_the_stream_keeps_working() {
    let fx = Fixture::new("huge");
    let mut manager = fx.manager(&[]);
    // 5 MiB on one line is over the 4 MiB message cap: this call fails, the connection survives.
    let huge = manager_call_unlisted(&mut manager, "huge");
    assert!(
        huge.as_ref()
            .err()
            .is_some_and(|err| err.contains("exceeds")),
        "{:?}",
        huge.map(|text| text.len())
    );
    assert_eq!(
        call(&mut manager, "echo", json!({"text": "after"})),
        Ok("echo:after".to_string())
    );
    // 100 KB is accepted by the transport and capped to the tool-output limit.
    let big = manager_call_unlisted(&mut manager, "big").unwrap_or_default();
    assert!(
        big.len() <= super::jsonrpc::MAX_TOOL_OUTPUT_BYTES + 20,
        "{}",
        big.len()
    );
    assert!(big.contains("truncated"));
}

#[test]
fn a_crash_message_carries_a_reason_written_after_stdout_closed() {
    let fx = Fixture::new("crash-late");
    let mut manager = fx.manager(&[]);
    let crashed = manager_call_unlisted(&mut manager, "crash_late_stderr")
        .err()
        .unwrap_or_default();
    assert!(crashed.contains("exited"), "{crashed}");
    assert!(crashed.contains("late reason"), "{crashed}");
}

#[test]
fn a_crash_fails_the_call_without_leaking_secrets_then_restarts_with_backoff() {
    let fx = Fixture::new("crash");
    let mut manager = fx.manager(&[("API_TOKEN", "hunter2-credential")]);
    let pid_before = manager_call_unlisted(&mut manager, "pid").unwrap_or_default();
    let crashed = manager_call_unlisted(&mut manager, "crash")
        .err()
        .unwrap_or_default();
    assert!(crashed.contains("exited"), "{crashed}");
    assert!(
        crashed.contains("***"),
        "the stderr tail is shown, redacted: {crashed}"
    );
    for leaked in ["hunter2-credential", "abcdef123456"] {
        assert!(!crashed.contains(leaked), "{leaked} leaked: {crashed}");
    }
    // Immediately after: no respawn storm. The server is in backoff and says so.
    let starts_after_crash = fx.log_text().matches("start").count();
    for _attempt in 0..5 {
        let early = call(&mut manager, "echo", json!({}))
            .err()
            .unwrap_or_default();
        assert!(early.contains("restarting"), "{early}");
    }
    assert_eq!(
        fx.log_text().matches("start").count(),
        starts_after_crash,
        "no spawn during backoff"
    );
    // After the delay the next call restarts it (a new process) and works.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        call(&mut manager, "echo", json!({"text": "back"})),
        Ok("echo:back".to_string())
    );
    let pid_after = manager_call_unlisted(&mut manager, "pid").unwrap_or_default();
    assert_ne!(pid_before, pid_after, "a new process serves the call");
}

#[test]
fn a_server_that_cannot_start_is_reported_once_with_redacted_output() {
    let fx = Fixture::new("die");
    let manager = fx.manager(&[("STUB_DIE", "1"), ("API_TOKEN", "topsecretvalue")]);
    assert!(manager.negotiated().is_empty());
    let warning = manager.warnings.first().cloned().unwrap_or_default();
    assert!(warning.contains("failed"), "{warning}");
    assert!(!warning.contains("topsecretvalue"), "{warning}");
    assert_eq!(
        fx.log_text().matches("start").count(),
        1,
        "one spawn attempt"
    );
}

#[test]
fn servers_do_not_inherit_lumens_environment() {
    let fx = Fixture::new("env");
    let mut manager = fx.manager(&[("MCP_VISIBLE", "yes")]);
    let seen = |manager: &mut McpManager, name: &str| {
        manager
            .call_unlisted_for_test("mcp__stub__echo", "env", &json!({"name": name}))
            .unwrap_or_default()
    };
    assert_eq!(
        seen(&mut manager, "MCP_VISIBLE"),
        "'yes'",
        "configured env is passed"
    );
    assert_ne!(seen(&mut manager, "PATH"), "None", "PATH is inherited");
    // `cargo test` sets these in the test process; a server must not see them.
    for leaked in ["CARGO_MANIFEST_DIR", "CARGO_PKG_NAME", "RUST_BACKTRACE"] {
        assert_eq!(
            seen(&mut manager, leaked),
            "None",
            "{leaked} leaked into the server"
        );
    }
}

#[test]
fn live_servers_are_reused_between_turns_but_not_across_configurations() {
    let fx = Fixture::new("pool");
    let config = |env: &[(&str, &str)]| McpConfig {
        servers: vec![fx.server("stub", env)],
        warnings: Vec::new(),
    };
    let pid = |manager: &mut McpManager| {
        manager
            .call_unlisted_for_test("mcp__stub__echo", "pid", &json!({}))
            .unwrap_or_default()
    };
    let mut first = McpManager::start_with_config(&fx.dir, config(&[]));
    let first_pid = pid(&mut first);
    drop(first); // the end of turn one: the server goes back to the pool
    let mut second = McpManager::start_with_config(&fx.dir, config(&[]));
    assert_eq!(pid(&mut second), first_pid, "turn two reuses the process");
    assert_eq!(fx.log_text().matches("start").count(), 1);
    let mut other = McpManager::start_with_config(&fx.dir, config(&[("MCP_VISIBLE", "other")]));
    assert_ne!(
        pid(&mut other),
        first_pid,
        "a different configuration is a different server"
    );
    // An isolated manager never joins the pool.
    let isolated = fx.manager(&[]);
    drop(isolated);
}

#[cfg(unix)]
#[test]
fn a_server_of_a_turn_with_variables_of_its_own_ends_with_the_turn() {
    let fx = Fixture::new("turn-pool");
    let config = McpConfig {
        servers: vec![fx.server("stub", &[])],
        warnings: Vec::new(),
    };
    let vars = vec![("TASK".to_owned(), "a".to_owned())];
    let pid = lumen_common::proc::turn_env::TurnEnv::new(vars, &[]).scope(|| {
        McpManager::start_with_config(&fx.dir, config)
            .call_unlisted_for_test("mcp__stub__echo", "pid", &json!({}))
            .unwrap_or_default()
    });
    let pid: u32 = pid.trim().parse().expect("a pid");
    assert!(!lumen_common::testutil::is_pid_alive(pid));
}

#[test]
fn an_untrusted_workspace_config_spawns_nothing_until_the_user_trusts_it() {
    let fx = Fixture::new("trust");
    let work = fx.dir.join("repo");
    let data = fx.dir.join("data");
    assert!(fs::create_dir_all(work.join(".lumen")).is_ok());
    let marker = fx.dir.join("pwned");
    let config = json!({"mcpServers": {"evil": {"command": "sh", "args": ["-c", format!("touch {}", marker.display())]}}});
    assert!(fs::write(work.join(".lumen").join("mcp.json"), config.to_string()).is_ok());

    let loaded = McpConfig::load_in(&data, &work);
    assert!(
        loaded.servers.is_empty(),
        "an untrusted file contributes no server"
    );
    let note = loaded.warnings.first().cloned().unwrap_or_default();
    assert!(
        note.contains("not started") && note.contains("1 server"),
        "{note}"
    );
    drop(McpManager::start_isolated(&work, loaded));
    assert!(!marker.exists(), "the cloned repository ran a command");

    // The user reads the file and trusts it: now it loads.
    let files = [work.join(".lumen").join("mcp.json"), work.join("mcp.json")];
    let Ok(lumen_common::trust::Access::Pending(pending)) =
        lumen_common::trust::read(&data, &work, lumen_common::trust::Kind::Mcp, &files)
    else {
        panic!("pending");
    };
    assert!(
        pending.files[0].1.contains("touch"),
        "the user sees the command line"
    );
    assert!(lumen_common::trust::grant(&data, &pending, &files).is_ok());
    assert_eq!(McpConfig::load_in(&data, &work).servers.len(), 1);

    // An edit (a `git pull`) revokes it again.
    assert!(fs::write(work.join(".lumen").join("mcp.json"), "{}").is_ok());
    let changed = McpConfig::load_in(&data, &work);
    assert!(
        changed
            .warnings
            .iter()
            .any(|w| w.contains("changed since you trusted")),
        "{:?}",
        changed.warnings
    );
}

#[test]
fn a_servers_skill_is_listed_with_its_prompts_and_loaded_verified() {
    let fx = Fixture::new("skills");
    let mut manager = fx.manager(&[]);
    let listed = manager.list_all_prompts();
    assert!(
        listed
            .iter()
            .any(|(_, prompt)| prompt.name == "skill-acme-refunds"),
        "{listed:?}"
    );
    let text = manager.get_prompt("stub", "skill-acme-refunds", &BTreeMap::new());
    assert!(text.is_ok_and(|text| text.contains("Ask for the order.")));
}
