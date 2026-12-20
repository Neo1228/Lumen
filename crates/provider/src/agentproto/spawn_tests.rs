//! Real child processes (tiny `sh` scripts) behind the same drivers: spawn, stderr capture,
//! exit status and teardown.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::acp::{AcpAgent, send_acp};
use super::testkit::{collect, deltas, request};
use crate::types::{ChatEvent, HarnessMode, ProviderError};

fn script(name: &str, body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lumen-agent-spawn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("agent.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn agent(path: PathBuf) -> AcpAgent {
    AcpAgent {
        label: "Script".to_string(),
        command: path,
        args: Vec::new(),
        env: Vec::new(),
        quirks: super::acp_quirks::Quirks::NONE,
    }
}

#[test]
fn a_real_process_speaks_acp_end_to_end() {
    let path = script(
        "ok",
        r#"read l
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}'
read l
echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read l
echo 'banner noise on stdout'
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hi from sh"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
sleep 30"#,
    );
    let mut events = Vec::new();
    send_acp(
        &agent(path.clone()),
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    )
    .unwrap();
    assert_eq!(deltas(&events), "hi from sh");
    assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
    // The trailing `sleep 30` child must be gone once the turn returned.
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn exit_status_and_stderr_tail_explain_a_crash() {
    let path = script("crash", "echo 'fatal: bad config' >&2\nexit 3");
    let mut events = Vec::new();
    let result = send_acp(
        &agent(path.clone()),
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    let Err(ProviderError::Other(message)) = result else {
        panic!("expected a crash error, got {result:?}");
    };
    assert!(message.contains("Script exited unexpectedly"), "{message}");
    assert!(message.contains("exit status 3"), "{message}");
    assert!(message.contains("fatal: bad config"), "{message}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_missing_executable_is_a_clean_error() {
    let mut events = Vec::new();
    let result = send_acp(
        &agent(PathBuf::from("/definitely/not/here")),
        &request(HarnessMode::Build, None),
        &mut collect(&mut events),
    );
    assert!(matches!(result, Err(ProviderError::Io { .. })));
    assert!(matches!(events.last(), Some(ChatEvent::Error(_))));
}

#[test]
fn claude_gets_a_private_mcp_config_file_for_the_turn_and_it_is_removed_after() {
    use super::claude::send_claude_stream;
    use crate::mcp::McpServerConfig;
    use std::collections::BTreeMap;
    let out = std::env::temp_dir().join(format!("lumen-claude-mcp-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let body = format!(
        r#"args="$*"
while [ $# -gt 0 ]; do
  if [ "$1" = "--mcp-config" ]; then cp "$2" '{dir}/config.json'; printf %s "$2" > '{dir}/path.txt'; fi
  shift
done
printf %s "$args" > '{dir}/args.txt'
read l
read l
echo '{{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s"}}'"#,
        dir = out.display()
    );
    let path = script("claude-mcp", &body);
    let (hook, _) = super::testkit::recording_hook(|_| crate::types::ApprovalDecision::Approve);
    let mut req = request(HarnessMode::Build, Some(hook));
    req.mcp_servers = vec![McpServerConfig {
        name: "files".into(),
        command: "node".into(),
        args: vec!["srv.js".into()],
        env: BTreeMap::from([("TOKEN".to_string(), "secret".to_string())]),
        url: None,
        headers: BTreeMap::new(),
    }];
    let mut events = Vec::new();
    send_claude_stream(&path, &req, &mut collect(&mut events)).unwrap();
    let args = std::fs::read_to_string(out.join("args.txt")).unwrap();
    assert!(args.contains("--mcp-config"), "{args}");
    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("config.json")).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["files"]["command"], "node");
    assert_eq!(config["mcpServers"]["files"]["env"]["TOKEN"], "secret");
    let used = std::fs::read_to_string(out.join("path.txt")).unwrap();
    assert!(
        !std::path::Path::new(&used).exists(),
        "the config file is removed"
    );
    // No server, no flag.
    let mut plain = request(
        HarnessMode::Build,
        Some(super::testkit::recording_hook(|_| crate::types::ApprovalDecision::Approve).0),
    );
    plain.mcp_servers.clear();
    let mut events = Vec::new();
    send_claude_stream(&path, &plain, &mut collect(&mut events)).unwrap();
    let args = std::fs::read_to_string(out.join("args.txt")).unwrap();
    assert!(!args.contains("--mcp-config"), "{args}");
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn grok_and_antigravity_get_their_full_access_flags_only_in_full_access_mode() {
    use super::acp_quirks::for_agent;
    for (id, base, expected_full) in [
        (
            "grok",
            vec!["agent", "stdio"],
            "agent --always-approve stdio",
        ),
        (
            "antigravity",
            vec!["acp"],
            "acp --dangerously-skip-permissions",
        ),
    ] {
        let out = std::env::temp_dir().join(format!("lumen-acp-args-{id}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let body = format!(
            r#"printf %s "$*" > '{dir}/args.txt'
printf %s "$AGY_CLI_DISABLE_AUTO_UPDATE" > '{dir}/env.txt'
read l
echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}'
read l
echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
read l
echo '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"end_turn"}}}}'
sleep 30"#,
            dir = out.display()
        );
        let path = script(&format!("args-{id}"), &body);
        let mut spec = agent(path.clone());
        spec.args = base.iter().map(|a| (*a).to_string()).collect();
        spec.quirks = for_agent(id);
        for (mode, expected) in [
            (HarnessMode::Build, base.join(" ")),
            (HarnessMode::Full, expected_full.to_string()),
        ] {
            let mut events = Vec::new();
            send_acp(&spec, &request(mode, None), &mut collect(&mut events)).unwrap();
            assert_eq!(
                std::fs::read_to_string(out.join("args.txt")).unwrap(),
                expected,
                "{id} {mode:?}"
            );
        }
        if id == "antigravity" {
            assert_eq!(
                std::fs::read_to_string(out.join("env.txt")).unwrap(),
                "true"
            );
        }
        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
