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
