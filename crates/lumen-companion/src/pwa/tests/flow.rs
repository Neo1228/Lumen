//! End-to-end pairing, actions and revocation over real sockets.

use std::net::TcpStream;
use std::time::Duration;

use super::harness::*;
use crate::pwa::CompanionAction;
use crate::pwa::store::lock;

#[test]
fn companion_reply_rejects_slash_commands_but_allows_path_prompts() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("reply-slash")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
    let blocked = send(
        addr,
        "POST",
        "/api/reply",
        &auth,
        Some(r#"{"session":"s1","text":"/run touch pwned"}"#),
    )?;
    if blocked.status != 400 {
        return Err(format!(
            "slash command accepted: {} {}",
            blocked.status, blocked.body
        ));
    }
    if dir.0.join("cli-queue.json").exists() {
        return Err("rejected command must not be queued".into());
    }
    let allowed = send(
        addr,
        "POST",
        "/api/reply",
        &auth,
        Some(r#"{"session":"s1","text":"/usr/bin/env is missing, why?"}"#),
    )?;
    if allowed.status != 200 {
        return Err(format!(
            "path prompt rejected: {} {}",
            allowed.status, allowed.body
        ));
    }
    Ok(())
}

#[test]
fn pairing_actions_and_revocation_flow() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("flow")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    if addr.port() == 0 {
        return Err("ephemeral port was not resolved".into());
    }
    let code = server.pairing_code().to_string();
    if !(6..=8).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("bad pairing code format: {code}"));
    }
    let pair_url = server.pair_url();
    if !pair_url.starts_with("http://127.0.0.1:")
        || !pair_url.ends_with("/pair")
        || pair_url.contains(&code)
    {
        return Err(format!("pairing code leaked into pair url: {pair_url}"));
    }

    let root = send(addr, "GET", "/", "", None)?;
    if root.status != 200
        || !root.body.contains("viewport")
        || !root.body.contains("manifest.webmanifest")
    {
        return Err(format!("bad root page: {}", root.status));
    }
    if send(addr, "GET", "/manifest.webmanifest", "", None)?.status != 200 {
        return Err("manifest missing".into());
    }
    if send(addr, "GET", "/sw.js", "", None)?.status != 200 {
        return Err("service worker missing".into());
    }
    if send(addr, "GET", "/icon.svg", "", None)?.status != 200 {
        return Err("icon missing".into());
    }

    let unauth = send(addr, "GET", "/api/state", "", None)?;
    if unauth.status != 401 {
        return Err(format!(
            "expected 401 for unpaired state, got {}",
            unauth.status
        ));
    }

    let paired = send(
        addr,
        "POST",
        "/api/pair",
        "Accept: application/json\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={code}&name=Test%20Phone")),
    )?;
    if paired.status != 200 {
        return Err(format!("pair failed: {} {}", paired.status, paired.body));
    }
    let set_cookie = paired
        .header("set-cookie")
        .ok_or("missing set-cookie")?
        .to_string();
    if !set_cookie.contains("HttpOnly") || !set_cookie.contains("SameSite=Strict") {
        return Err(format!("cookie flags missing: {set_cookie}"));
    }
    let paired_json = paired.json()?;
    let token = paired_json
        .get("token")
        .and_then(|value| value.as_str())
        .ok_or("missing token")?
        .to_string();
    let device_id = paired_json
        .get("device_id")
        .and_then(|value| value.as_str())
        .ok_or("missing device id")?
        .to_string();
    if token.len() != 64 {
        return Err(format!("unexpected token length: {}", token.len()));
    }
    if !dir.0.join("companion.json").exists() {
        return Err("companion.json was not written".into());
    }

    let replay = send(
        addr,
        "POST",
        "/api/pair",
        "Accept: application/json\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={code}")),
    )?;
    if replay.status == 200 {
        return Err("pairing code replay was accepted".into());
    }

    let bearer = format!("Authorization: Bearer {token}\r\n");
    let state = send(addr, "GET", "/api/state", &bearer, None)?;
    if state.status != 200 {
        return Err(format!("state with bearer failed: {}", state.status));
    }
    let state_json = state.json()?;
    if state_json.get("status").and_then(|value| value.as_str()) != Some("idle") {
        return Err(format!("unexpected default state: {}", state.body));
    }
    if state_json
        .get("sessions")
        .and_then(|value| value.as_array())
        .map(|items| items.is_empty())
        != Some(true)
    {
        return Err(format!("unexpected default sessions: {}", state.body));
    }
    let cookie_hdr = cookie_header_from(&set_cookie);
    if send(addr, "GET", "/api/state", &cookie_hdr, None)?.status != 200 {
        return Err("cookie auth failed".into());
    }

    let snapshot = r#"{"sessions":[{"id":"s1","title":"Main"}],"approvals":[],"status":"working"}"#;
    std::fs::write(dir.0.join("companion-state.json"), snapshot).map_err(|err| err.to_string())?;
    let state_with_file = send(addr, "GET", "/api/state", &bearer, None)?;
    let state_with_file_json = state_with_file.json()?;
    if state_with_file_json
        .get("status")
        .and_then(|value| value.as_str())
        != Some("working")
    {
        return Err(format!(
            "state snapshot not served: {}",
            state_with_file.body
        ));
    }

    let reply_body = serde_json::json!({"session": "s1", "text": "hello from phone"}).to_string();
    let reply = send(
        addr,
        "POST",
        "/api/reply",
        &format!("{bearer}Content-Type: application/json\r\n"),
        Some(&reply_body),
    )?;
    if reply.status != 200 {
        return Err(format!("reply failed: {} {}", reply.status, reply.body));
    }
    let actions = server.recent_actions();
    if !actions.contains(&CompanionAction::Reply {
        session: "s1".into(),
        text: "hello from phone".into(),
    }) {
        return Err("reply action missing".into());
    }
    let queue_path = dir.0.join("cli-queue.json");
    if !queue_path.exists() {
        return Err("cli-queue.json was not written".into());
    }
    let queue_text = std::fs::read_to_string(&queue_path).map_err(|err| err.to_string())?;
    if !queue_text.contains("send_prompt") || !queue_text.contains("hello from phone") {
        return Err(format!("unexpected queue content: {queue_text}"));
    }

    let approval = send(
        addr,
        "POST",
        "/api/approval",
        &format!("{bearer}Content-Type: application/json\r\n"),
        Some(r#"{"id":42,"decision":"approve"}"#),
    )?;
    if approval.status != 200 {
        return Err(format!(
            "approval failed: {} {}",
            approval.status, approval.body
        ));
    }
    if !server
        .recent_actions()
        .contains(&CompanionAction::Approval {
            id: 42,
            decision: "approve".into(),
        })
    {
        return Err("approval action missing".into());
    }
    let approvals_path = dir.0.join("approvals.queue.json");
    if !approvals_path.exists() {
        return Err("approvals.queue.json was not written".into());
    }
    let approvals_text = std::fs::read_to_string(&approvals_path).map_err(|err| err.to_string())?;
    if !approvals_text.contains("\"id\":42") || !approvals_text.contains("approve") {
        return Err(format!("unexpected approvals content: {approvals_text}"));
    }

    let open = send(
        addr,
        "POST",
        "/api/open",
        &format!("{bearer}Content-Type: application/json\r\n"),
        Some(r#"{"id":"s2"}"#),
    )?;
    if open.status != 200 {
        return Err(format!("open failed: {} {}", open.status, open.body));
    }
    if !server
        .recent_actions()
        .contains(&CompanionAction::OpenSession { id: "s2".into() })
    {
        return Err("open action missing".into());
    }
    let queue_text = std::fs::read_to_string(&queue_path).map_err(|err| err.to_string())?;
    if !queue_text.contains("\"session\": \"s1\"") || !queue_text.contains("open_session") {
        return Err(format!(
            "session routing/open missing in queue: {queue_text}"
        ));
    }

    let revoke_body = serde_json::json!({"id": device_id}).to_string();
    let revoke = send(
        addr,
        "POST",
        "/api/devices/revoke",
        &format!("{bearer}Content-Type: application/json\r\n"),
        Some(&revoke_body),
    )?;
    if revoke.status != 200 {
        return Err(format!("revoke failed: {} {}", revoke.status, revoke.body));
    }
    let reused = send(addr, "GET", "/api/state", &bearer, None)?;
    if reused.status != 401 {
        return Err(format!("revoked token still accepted: {}", reused.status));
    }
    let reused_cookie = send(addr, "GET", "/api/state", &cookie_hdr, None)?;
    if reused_cookie.status != 401 {
        return Err(format!(
            "revoked cookie still accepted: {}",
            reused_cookie.status
        ));
    }

    server.stop();
    // Another test may have been handed the freed ephemeral port, so a bare connect proves
    // nothing: only our own manifest answering means the server is still alive.
    if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
        && send(addr, "GET", "/manifest.webmanifest", "", None).is_ok_and(|r| r.status == 200)
    {
        return Err("server still accepting connections after stop".into());
    }
    Ok(())
}
