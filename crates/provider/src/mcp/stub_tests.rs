//! The MCP client against a real child process (`stub_server.py`, a spec-conformant stdio server): every
//! failure mode a server can show, driven through `McpManager` and `McpConfig`.

use super::client::CALL_TIMEOUT_OVERRIDE;
use super::config::{McpConfig, McpServerConfig};
use super::manager::McpManager;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const STUB: &str = include_str!("stub_server.py");

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lumen-mcp-stub-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        assert!(fs::create_dir_all(&dir).is_ok());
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

#[test]
fn list_changed_notifications_refresh_tools_resources_and_prompts() {
    let fx = Fixture::new("listchangedall");
    let mut manager = fx.manager(&[]);
    assert_eq!(manager.list_all_resources().len(), 2);
    assert_eq!(manager.list_all_prompts().len(), 1);
    assert_eq!(
        manager_call_unlisted(&mut manager, "bump_all"),
        Ok("bumped all".to_string())
    );
    assert_eq!(
        names(&mut manager),
        vec!["mcp__stub__echo", "mcp__stub__second"]
    );
    let uris: Vec<String> = manager
        .list_all_resources()
        .into_iter()
        .map(|(_, resource)| resource.uri)
        .collect();
    assert_eq!(uris, ["stub://readme", "stub://data", "stub://extra"]);
    let prompts: Vec<String> = manager
        .list_all_prompts()
        .into_iter()
        .map(|(_, prompt)| prompt.name)
        .collect();
    assert_eq!(prompts, ["review", "second"]);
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
fn partial_writes_noise_and_legacy_framing_all_work() {
    let fx = Fixture::new("framing");
    for env in [
        vec![("STUB_PARTIAL", "1")],
        vec![("STUB_NOISE", "1")],
        vec![("STUB_LEGACY", "1")],
    ] {
        let mut manager = fx.manager(&env);
        assert!(
            manager.warnings.is_empty(),
            "{env:?}: {:?}",
            manager.warnings
        );
        assert_eq!(
            call(&mut manager, "echo", json!({"text": "ok"})),
            Ok("echo:ok".to_string()),
            "{env:?}"
        );
    }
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
fn the_users_own_home_config_needs_no_trust() {
    let fx = Fixture::new("home");
    let data = fx.dir.join("data");
    assert!(fs::create_dir_all(&data).is_ok());
    let config = json!({"mcpServers": {"mine": {"command": "python3", "args": ["x.py"]}}});
    assert!(fs::write(data.join("mcp.json"), config.to_string()).is_ok());
    let loaded = McpConfig::load_in(&data, Path::new(&fx.dir));
    assert_eq!(loaded.servers.len(), 1);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
}

/// The reference SDK server speaks newline-delimited JSON: the interoperability check the stub cannot give.
#[test]
#[ignore = "needs node and network (npx fetches @modelcontextprotocol/server-everything); run with --ignored"]
fn the_reference_everything_server_handshakes_and_echoes() {
    let fx = Fixture::new("everything");
    let config = McpConfig {
        servers: vec![McpServerConfig {
            name: "everything".to_string(),
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-everything".to_string(),
            ],
            env: BTreeMap::new(),
            url: None,
            headers: BTreeMap::new(),
        }],
        warnings: Vec::new(),
    };
    let mut manager = McpManager::start_isolated(&fx.dir, config);
    assert!(manager.warnings.is_empty(), "{:?}", manager.warnings);
    assert_eq!(
        manager
            .negotiated()
            .first()
            .map(|(_, version)| version.as_str()),
        Some("2025-06-18")
    );
    let echoed = manager.call_tool("mcp__everything__echo", &json!({"message": "hello"}));
    assert!(
        echoed.as_ref().is_ok_and(|text| text.contains("hello")),
        "{echoed:?}"
    );
}

#[test]
fn resources_and_prompts_are_listed_read_and_expanded() {
    let fx = Fixture::new("resources");
    let mut manager = fx.manager(&[]);
    let resources = manager.list_all_resources();
    let uris: Vec<&str> = resources
        .iter()
        .map(|(_, resource)| resource.uri.as_str())
        .collect();
    assert_eq!(uris, vec!["stub://readme", "stub://data"]);
    assert_eq!(resources[0].0, "stub");
    assert_eq!(resources[0].1.mime_type, "text/markdown");

    let text = manager
        .read_resource(Some("stub"), "stub://readme")
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(text.contains("# Stub"), "{text}");
    let binary = manager
        .read_resource(None, "stub://data")
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(binary.contains("binary resource omitted"), "{binary}");
    let missing = manager.read_resource(Some("stub"), "stub://nope");
    assert!(
        missing
            .unwrap_err()
            .to_string()
            .contains("unknown resource")
    );

    let prompts = manager.list_all_prompts();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].0, "stub");
    assert_eq!(prompts[0].1.name, "review");
    assert_eq!(prompts[0].1.arguments[0].name, "path");
    assert!(prompts[0].1.arguments[0].required);
    let info = super::api::McpPromptInfo {
        server: "stub".to_string(),
        name: prompts[0].1.name.clone(),
        description: String::new(),
        arguments: vec![super::api::McpPromptArgumentInfo {
            name: "path".to_string(),
            description: String::new(),
            required: true,
        }],
    };
    let args = super::api::map_prompt_arguments(&info, "src/lib.rs");
    let expanded = manager
        .get_prompt("stub", "review", &args)
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(expanded, "Review src/lib.rs");
    let unknown = manager.get_prompt("nope", "review", &BTreeMap::new());
    assert!(unknown.is_err());
}
