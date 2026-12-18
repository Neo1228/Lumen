//! The device cookie behind a TLS proxy, and incremental `/api/events` with `Last-Event-ID`.

use super::harness::*;
use crate::pwa::store::lock;
use crate::pwa::{CompanionConfig, start};

fn pair(server: &crate::pwa::CompanionServer, extra_headers: &str) -> Result<TestResponse, String> {
    send(
        server.addr(),
        "POST",
        "/api/pair",
        &format!("Content-Type: application/x-www-form-urlencoded\r\n{extra_headers}"),
        Some(&format!("code={}&name=Phone", server.pairing_code())),
    )
}

fn server_with(dir: &TempDir, tls_proxy: bool) -> Result<crate::pwa::CompanionServer, String> {
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
    start(CompanionConfig {
        bind: "127.0.0.1:0".to_owned(),
        data_dir: dir.0.clone(),
        workspace,
        insecure_http: false,
        tls_proxy,
    })
}

#[test]
fn plain_http_pairs_with_a_strict_cookie_that_is_not_secure() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("cookie-plain")?;
    let server = server_with(&dir, false)?;
    let paired = pair(&server, "")?;
    let cookie = paired.header("set-cookie").ok_or("set-cookie")?;
    for flag in ["HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(cookie.contains(flag), "{flag} in {cookie}");
    }
    assert!(!cookie.contains("Secure"), "{cookie}");
    Ok(())
}

#[test]
fn a_request_the_proxy_marked_https_gets_a_secure_cookie_and_so_does_its_logout()
-> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("cookie-xfp")?;
    let server = server_with(&dir, false)?;
    let paired = pair(&server, "X-Forwarded-Proto: https\r\n")?;
    let cookie = paired.header("set-cookie").ok_or("set-cookie")?.to_owned();
    for flag in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(cookie.contains(flag), "{flag} in {cookie}");
    }
    let logout = send(
        server.addr(),
        "POST",
        "/api/logout",
        &format!(
            "{}X-Forwarded-Proto: https\r\n",
            cookie_header_from(&cookie)
        ),
        None,
    )?;
    let cleared = logout.header("set-cookie").ok_or("clearing cookie")?;
    assert!(
        cleared.contains("Secure") && cleared.contains("Max-Age=0"),
        "{cleared}"
    );
    Ok(())
}

#[test]
fn x_forwarded_proto_http_or_a_list_starting_with_http_stays_plain() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    for (tag, value) in [("a", "http"), ("b", "http, https"), ("c", "")] {
        let dir = TempDir::new(&format!("cookie-xfp-http-{tag}"))?;
        let server = server_with(&dir, false)?;
        let paired = pair(&server, &format!("X-Forwarded-Proto: {value}\r\n"))?;
        let cookie = paired.header("set-cookie").ok_or("set-cookie")?;
        assert!(!cookie.contains("Secure"), "{value:?}: {cookie}");
    }
    Ok(())
}

#[test]
fn the_tls_proxy_flag_marks_every_cookie_secure() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("cookie-flag")?;
    let server = server_with(&dir, true)?;
    let paired = pair(&server, "")?;
    let cookie = paired.header("set-cookie").ok_or("set-cookie")?.to_owned();
    assert!(
        cookie.contains("Secure") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    // The cookie still authenticates (a TLS proxy forwards it as an ordinary header).
    let state = send(
        server.addr(),
        "GET",
        "/api/state",
        &cookie_header_from(&cookie),
        None,
    )?;
    assert_eq!(state.status, 200);
    Ok(())
}

fn seed_state(dir: &TempDir, status: &str) -> Result<(), String> {
    let state = serde_json::json!({
        "workspace": "/w",
        "status": status,
        "detail": "Ready",
        "sessions": [{"id": "s1", "title": "One"}],
        "approvals": [],
    });
    std::fs::write(dir.0.join("companion-state.json"), state.to_string())
        .map_err(|err| err.to_string())
}

fn event_data(body: &str) -> serde_json::Value {
    body.lines()
        .find_map(|line| line.strip_prefix("data: "))
        .and_then(|data| serde_json::from_str(data).ok())
        .unwrap_or_default()
}

fn event_id(body: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.strip_prefix("id: "))
        .map(str::to_owned)
}

#[test]
fn events_resume_from_last_event_id_and_send_only_what_changed() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("events-resume")?;
    seed_state(&dir, "idle")?;
    let server = server_with(&dir, false)?;
    let addr = server.addr();
    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\n");

    let first = send(addr, "GET", "/api/events", &auth, None)?;
    assert_eq!(first.status, 200);
    assert!(first.body.contains("retry: 2000"), "{}", first.body);
    let full = event_data(&first.body);
    assert_eq!(full["status"], "idle");
    assert_eq!(
        full["sessions"][0]["id"], "s1",
        "the first connection gets every key"
    );
    let id = event_id(&first.body).ok_or("the event has an id")?;

    // Same state, resumed: no state event, a comment, and the client keeps its id.
    let resumed = send(
        addr,
        "GET",
        "/api/events",
        &format!("{auth}Last-Event-ID: {id}\r\n"),
        None,
    )?;
    assert_eq!(resumed.status, 200);
    assert!(!resumed.body.contains("event: state"), "{}", resumed.body);
    assert!(resumed.body.contains(": no change"), "{}", resumed.body);
    assert!(event_id(&resumed.body).is_none());

    // One key changed: only that key comes, with the new id.
    seed_state(&dir, "working")?;
    let delta = send(
        addr,
        "GET",
        "/api/events",
        &format!("{auth}Last-Event-ID: {id}\r\n"),
        None,
    )?;
    assert_eq!(
        event_data(&delta.body),
        serde_json::json!({"status": "working"}),
        "{}",
        delta.body
    );
    let next = event_id(&delta.body).ok_or("new id")?;
    assert_ne!(next, id);
    let quiet = send(
        addr,
        "GET",
        "/api/events",
        &format!("{auth}Last-Event-ID: {next}\r\n"),
        None,
    )?;
    assert!(!quiet.body.contains("event: state"));

    // A damaged id never hides the state.
    let damaged = send(
        addr,
        "GET",
        "/api/events",
        &format!("{auth}Last-Event-ID: nonsense\r\n"),
        None,
    )?;
    assert_eq!(event_data(&damaged.body)["status"], "working");
    Ok(())
}
