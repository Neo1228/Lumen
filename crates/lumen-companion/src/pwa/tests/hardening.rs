//! Security edge cases: limits, traversal, CSRF, media types, HEAD/OPTIONS, bad cookies.

use super::harness::*;
use crate::pwa::store::lock;
use crate::pwa::take_approvals;

#[test]
fn limits_traversal_and_helper_token() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("limits")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let helper_token = server.pair_device_for_tests("Helper")?;
    let helper_bearer = format!("Authorization: Bearer {helper_token}\r\n");

    if send(addr, "GET", "/api/state", &helper_bearer, None)?.status != 200 {
        return Err("helper device token rejected".into());
    }
    if send(addr, "GET", "/missing", "", None)?.status != 404 {
        return Err("unknown path should be 404".into());
    }
    let traversal = send(addr, "GET", "/../companion.json", "", None)?;
    if traversal.status != 400 && traversal.status != 404 {
        return Err(format!("traversal accepted: {}", traversal.status));
    }
    let encoded_traversal = send(addr, "GET", "/%2e%2e/companion.json", "", None)?;
    if encoded_traversal.status != 400 && encoded_traversal.status != 404 {
        return Err(format!(
            "encoded traversal accepted: {}",
            encoded_traversal.status
        ));
    }
    let wrong_method = send(addr, "POST", "/api/state", "", None)?;
    if wrong_method.status != 405 {
        return Err(format!(
            "expected 405 for POST /api/state, got {}",
            wrong_method.status
        ));
    }
    let wrong_del = send(addr, "GET", "/api/devices/abc", "", None)?;
    if wrong_del.status != 405 {
        return Err(format!(
            "expected 405 for GET /api/devices/id, got {}",
            wrong_del.status
        ));
    }
    let missing_delete = send(addr, "DELETE", "/api/devices/missing", &helper_bearer, None)?;
    if missing_delete.status != 404 {
        return Err(format!(
            "expected 404 for unknown device delete, got {}",
            missing_delete.status
        ));
    }

    let oversized = http_raw(
        addr,
        "POST /api/reply HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAuthorization: Bearer tok\r\nContent-Length: 70000\r\n\r\n",
    )?;
    if oversized.status != 413 {
        return Err(format!(
            "expected 413 for oversized body, got {}",
            oversized.status
        ));
    }
    let bad_json = send(
        addr,
        "POST",
        "/api/reply",
        &format!("{helper_bearer}Content-Type: application/json\r\n"),
        Some("not json"),
    )?;
    if bad_json.status != 400 {
        return Err(format!(
            "expected 400 for invalid json, got {}",
            bad_json.status
        ));
    }
    let control_session = send(
        addr,
        "POST",
        "/api/reply",
        &format!("{helper_bearer}Content-Type: application/json\r\n"),
        Some(r#"{"session":"bad\u0000session","text":"hi"}"#),
    )?;
    if control_session.status != 400 {
        return Err(format!(
            "expected 400 for control session id, got {}",
            control_session.status
        ));
    }
    let bad_decision = send(
        addr,
        "POST",
        "/api/approval",
        &format!("{helper_bearer}Content-Type: application/json\r\n"),
        Some(r#"{"id":1,"decision":"maybe"}"#),
    )?;
    if bad_decision.status != 400 {
        return Err(format!(
            "expected 400 for bad decision, got {}",
            bad_decision.status
        ));
    }

    let code = server.pairing_code().to_string();
    let wrong_code = if code == "000000" { "000001" } else { "000000" };
    let rejected = send(
        addr,
        "POST",
        "/api/pair",
        "Accept: application/json\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={wrong_code}")),
    )?;
    if rejected.status != 403 {
        return Err(format!("wrong pairing code status: {}", rejected.status));
    }

    let paired = send(
        addr,
        "POST",
        "/api/pair",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={code}")),
    )?;
    if paired.status != 302 {
        return Err(format!(
            "expected redirect after pairing, got {}",
            paired.status
        ));
    }
    if paired.header("location") != Some("/") {
        return Err("pairing redirect location mismatch".into());
    }
    let set_cookie = paired
        .header("set-cookie")
        .ok_or("no set-cookie on redirect")?
        .to_string();
    let cookie_hdr = cookie_header_from(&set_cookie);
    if send(addr, "GET", "/api/state", &cookie_hdr, None)?.status != 200 {
        return Err("redirect pairing cookie rejected".into());
    }
    let logout = send(addr, "POST", "/api/logout", &cookie_hdr, None)?;
    if logout.status != 200 {
        return Err(format!("logout failed: {}", logout.status));
    }
    if send(addr, "GET", "/api/state", &cookie_hdr, None)?.status != 401 {
        return Err("cookie accepted after logout".into());
    }

    let companion_text =
        std::fs::read_to_string(dir.0.join("companion.json")).map_err(|err| err.to_string())?;
    let companion_json: serde_json::Value =
        serde_json::from_str(&companion_text).map_err(|err| err.to_string())?;
    let helper_id = companion_json
        .get("devices")
        .and_then(|value| value.as_array())
        .and_then(|devices| devices.first())
        .and_then(|device| device.get("id"))
        .and_then(|value| value.as_str())
        .ok_or("helper device id missing")?
        .to_string();
    let deleted = send(
        addr,
        "DELETE",
        &format!("/api/devices/{helper_id}"),
        &helper_bearer,
        None,
    )?;
    if deleted.status != 200 {
        return Err(format!("DELETE device failed: {}", deleted.status));
    }
    if send(addr, "GET", "/api/state", &helper_bearer, None)?.status != 401 {
        return Err("token accepted after DELETE revoke".into());
    }

    server.stop();
    Ok(())
}

#[test]
fn csrf_media_type_pair_page_and_approval_queue() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("hardening")?;
    let server = new_server(&dir)?;
    let addr = server.addr();

    let pair_page = send(addr, "GET", "/pair", "", None)?;
    if pair_page.status != 200 || !pair_page.body.contains("Pairing code") {
        return Err(format!(
            "pair page missing: {} {}",
            pair_page.status, pair_page.body
        ));
    }
    let token = server.pair_device_for_tests("Hardening")?;
    let bearer = format!("Authorization: Bearer {token}\r\n");
    let body = r#"{"id":1,"decision":"approve"}"#;
    let cross_origin = send(
        addr,
        "POST",
        "/api/approval",
        &format!("{bearer}Content-Type: application/json\r\nOrigin: http://evil.invalid\r\n"),
        Some(body),
    )?;
    if cross_origin.status != 403 {
        return Err(format!(
            "cross-origin POST should be 403, got {}",
            cross_origin.status
        ));
    }
    let text_plain = send(
        addr,
        "POST",
        "/api/approval",
        &format!("{bearer}Content-Type: text/plain\r\n"),
        Some(body),
    )?;
    if text_plain.status != 415 {
        return Err(format!(
            "text/plain JSON should be 415, got {}",
            text_plain.status
        ));
    }
    let mut pending = Vec::new();
    for id in 0..20u64 {
        let response = send(
            addr,
            "POST",
            "/api/approval",
            &format!("{bearer}Content-Type: application/json\r\n"),
            Some(&format!(r#"{{"id":{id},"decision":"approve"}}"#)),
        )?;
        if response.status != 200 {
            return Err(format!("approval {id} failed: {}", response.status));
        }
        pending.extend(take_approvals(&dir.0));
    }
    if pending.len() != 20 {
        return Err(format!("expected 20 approvals, got {}", pending.len()));
    }
    if dir.0.join("approvals.queue.lock").exists() {
        return Err("approvals lock left behind".into());
    }
    server.stop();
    Ok(())
}

#[test]
fn head_options_and_invalid_cookie_edges() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("head-options")?;
    let server = new_server(&dir)?;
    let addr = server.addr();

    let head = send(addr, "HEAD", "/", "", None)?;
    if head.status != 200 || !head.body.is_empty() {
        return Err(format!("HEAD / should be 200 and empty: {}", head.status));
    }
    if head.header("content-length") == Some("0") {
        return Err("HEAD must report the GET content length".into());
    }
    let options = send(addr, "OPTIONS", "/api/state", "", None)?;
    if options.status != 204 || !options.header("allow").is_some_and(|a| a.contains("GET")) {
        return Err(format!(
            "OPTIONS should be 204 with Allow: {}",
            options.status
        ));
    }
    let head_state = send(addr, "HEAD", "/api/state", "", None)?;
    if head_state.status != 401 {
        return Err(format!(
            "unauthenticated HEAD should be 401: {}",
            head_state.status
        ));
    }
    let bad_cookie = send(
        addr,
        "GET",
        "/api/state",
        "Cookie: lumen_device=not-a-real-token\r\n",
        None,
    )?;
    if bad_cookie.status != 401 {
        return Err(format!(
            "invalid cookie should be 401: {}",
            bad_cookie.status
        ));
    }
    let unknown = send(addr, "GET", "/nope", "", None)?;
    if unknown.status != 404 {
        return Err(format!("unknown route should be 404: {}", unknown.status));
    }
    Ok(())
}
