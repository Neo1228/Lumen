//! Static assets, response headers, cookies, rate limits and malformed-request handling.

use std::io::Read;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::harness::*;
use crate::pwa::store::lock;
use crate::pwa::{CompanionConfig, start};

const ASSET_ROUTES: [(&str, &str, &str); 5] = [
    ("/", "index.html", "text/html; charset=utf-8"),
    (
        "/manifest.webmanifest",
        "manifest.webmanifest",
        "application/manifest+json",
    ),
    ("/sw.js", "sw.js", "text/javascript; charset=utf-8"),
    ("/icon.svg", "icon.svg", "image/svg+xml"),
    ("/pair", "pair.html", "text/html; charset=utf-8"),
];

#[test]
fn served_assets_are_byte_identical_to_the_files() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("assets")?;
    let server = new_server(&dir)?;
    for (route, file, content_type) in ASSET_ROUTES {
        let path = format!("{}/assets/{file}", env!("CARGO_MANIFEST_DIR"));
        let on_disk = std::fs::read_to_string(&path).map_err(|err| format!("{path}: {err}"))?;
        let response = send(server.addr(), "GET", route, "", None)?;
        assert_eq!(response.status, 200, "{route}");
        assert_eq!(response.body, on_disk, "{route} body differs from {file}");
        assert_eq!(
            response.header("content-type"),
            Some(content_type),
            "{route}"
        );
        assert_eq!(
            response.header("cache-control"),
            Some("no-cache"),
            "{route}"
        );
        let length = on_disk.len().to_string();
        assert_eq!(
            response.header("content-length"),
            Some(length.as_str()),
            "{route}"
        );
        let head = send(server.addr(), "HEAD", route, "", None)?;
        assert_eq!(head.status, 200, "{route}");
        assert!(head.body.is_empty(), "HEAD {route} must not send a body");
        assert_eq!(
            head.header("content-length"),
            Some(length.as_str()),
            "HEAD {route}"
        );
    }
    Ok(())
}

#[test]
fn auth_and_method_errors_set_their_headers() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("error-headers")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let unauthorized = send(addr, "GET", "/api/state", "", None)?;
    assert_eq!(unauthorized.status, 401);
    assert_eq!(unauthorized.header("www-authenticate"), Some("Bearer"));
    assert_eq!(unauthorized.header("cache-control"), Some("no-store"));
    assert_eq!(unauthorized.json()?["error"], "unauthorized");
    for (method, path, allow) in [
        ("POST", "/", "GET"),
        ("GET", "/api/reply", "POST"),
        ("PUT", "/api/state", "GET"),
        ("GET", "/api/devices/x", "DELETE"),
        ("DELETE", "/pair", "GET"),
    ] {
        let response = send(addr, method, path, "", None)?;
        assert_eq!(response.status, 405, "{method} {path}");
        assert_eq!(response.header("allow"), Some(allow), "{method} {path}");
    }
    assert_eq!(send(addr, "PUT", "/nope", "", None)?.status, 404);
    Ok(())
}

#[test]
fn unauthenticated_requests_never_reach_handlers() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("no-auth")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let json = "Content-Type: application/json\r\n";
    for (method, path, body) in [
        ("POST", "/api/reply", r#"{"session":"s","text":"hi"}"#),
        ("POST", "/api/approval", r#"{"id":1,"decision":"approve"}"#),
        ("POST", "/api/open", r#"{"id":"s"}"#),
        ("POST", "/api/devices/revoke", r#"{"id":"x"}"#),
        ("POST", "/api/logout", "{}"),
        ("DELETE", "/api/devices/x", ""),
    ] {
        let response = send(addr, method, path, json, Some(body))?;
        assert_eq!(response.status, 401, "{method} {path}");
    }
    assert!(!dir.0.join("cli-queue.json").exists());
    assert!(!dir.0.join("approvals.queue.json").exists());
    assert!(server.recent_actions().is_empty());
    Ok(())
}

#[test]
fn redirect_pairing_cookie_and_logout_flags() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("cookie-flags")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let code = server.pairing_code().to_owned();
    let paired = send(
        addr,
        "POST",
        "/api/pair",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={code}&name=Ph%0Aone")),
    )?;
    assert_eq!(paired.status, 302);
    let cookie = paired
        .header("set-cookie")
        .ok_or("missing set-cookie")?
        .to_owned();
    for flag in [
        "lumen_device=",
        "HttpOnly",
        "SameSite=Strict",
        "Path=/",
        "Max-Age=2592000",
    ] {
        assert!(cookie.contains(flag), "{flag} missing in {cookie}");
    }
    assert_eq!(paired.header("cache-control"), Some("no-store"));
    let saved = std::fs::read_to_string(dir.0.join("companion.json")).map_err(|e| e.to_string())?;
    let saved: serde_json::Value = serde_json::from_str(&saved).map_err(|e| e.to_string())?;
    assert_eq!(
        saved["devices"][0]["name"], "Phone",
        "control characters are stripped"
    );
    let token = cookie
        .trim_start_matches("lumen_device=")
        .split(';')
        .next()
        .unwrap_or_default();
    assert!(
        !saved.to_string().contains(token),
        "the raw token must never be stored"
    );

    let logout = send(
        addr,
        "POST",
        "/api/logout",
        &cookie_header_from(&cookie),
        None,
    )?;
    assert_eq!(logout.status, 200);
    let cleared = logout
        .header("set-cookie")
        .ok_or("logout must clear the cookie")?;
    assert!(
        cleared.starts_with("lumen_device=;") && cleared.contains("Max-Age=0"),
        "{cleared}"
    );
    Ok(())
}

#[test]
fn pairing_code_is_rate_limited_and_single_use() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("rate-limit")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let code = server.pairing_code().to_owned();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    let accept_json = "Accept: application/json\r\n";
    for attempt in 0..10 {
        let response = send(
            addr,
            "POST",
            "/api/pair",
            &format!("{accept_json}Content-Type: application/x-www-form-urlencoded\r\n"),
            Some(&format!("code={wrong}")),
        )?;
        assert_eq!(response.status, 403, "attempt {attempt}");
    }
    // The cap is hit: even the right code is refused until the window passes.
    let locked = send(
        addr,
        "POST",
        "/api/pair",
        &format!("{accept_json}Content-Type: application/x-www-form-urlencoded\r\n"),
        Some(&format!("code={code}")),
    )?;
    assert_eq!(locked.status, 429);
    assert!(
        server.pair_device_for_tests("helper").is_ok(),
        "helper pairing bypasses HTTP"
    );
    Ok(())
}

#[test]
fn consumed_pairing_code_cannot_pair_again() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("single-use")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let code = server.pairing_code().to_owned();
    let accept_json = "Accept: application/json\r\n";
    let pair = |code: &str| {
        send(
            addr,
            "POST",
            "/api/pair",
            &format!("{accept_json}Content-Type: application/x-www-form-urlencoded\r\n"),
            Some(&format!("code={code}")),
        )
    };
    assert_eq!(pair(&code)?.status, 200);
    let again = pair(&code)?;
    assert_eq!(again.status, 403);
    assert_eq!(again.json()?["error"], "pairing code already used");
    let page = send(addr, "GET", "/pair", accept_json, None)?;
    assert_eq!(page.status, 200, "the pairing page stays public");
    assert!(page.body.contains("/api/pair"));
    Ok(())
}

#[test]
fn traversal_attempts_never_leak_files() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("traversal")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    server.pair_device_for_tests("Phone")?;
    for path in [
        "/../companion.json",
        "/%2e%2e/companion.json",
        "/%2e%2e%2fcompanion.json",
        "/..%5ccompanion.json",
        "/assets/../index.html",
        "/%00",
        "//etc/passwd",
        "/static/../../etc/passwd",
        "/api/devices/..%2f..%2fcompanion.json",
    ] {
        let response = send(addr, "GET", path, "", None)?;
        assert!(
            matches!(response.status, 400 | 404 | 405),
            "{path}: {}",
            response.status
        );
        assert!(
            !response.body.contains("token_hash"),
            "{path} leaked the device file"
        );
    }
    Ok(())
}

#[test]
fn malformed_requests_are_rejected_with_the_right_status() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("malformed")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let too_many_headers = format!(
        "GET / HTTP/1.1\r\nHost: x\r\n{}\r\n",
        (0..70).map(|i| format!("X-{i}: v\r\n")).collect::<String>()
    );
    let huge_header = format!(
        "GET / HTTP/1.1\r\nHost: x\r\nX-Big: {}\r\n\r\n",
        "a".repeat(20_000)
    );
    let long_line = format!("GET /{} HTTP/1.1\r\nHost: x\r\n\r\n", "a".repeat(5000));
    let cases: [(&str, &str, u16); 7] = [
        ("too many headers", &too_many_headers, 431),
        ("request line over 4 KiB", &long_line, 400),
        (
            "duplicate content-length",
            "POST /api/reply HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nx",
            400,
        ),
        (
            "unsupported transfer coding",
            "POST /api/reply HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\n0\r\n\r\n",
            400,
        ),
        (
            "non-numeric length",
            "POST /api/reply HTTP/1.1\r\nContent-Length: ten\r\n\r\n",
            400,
        ),
        ("lowercase method", "get / HTTP/1.1\r\nHost: x\r\n\r\n", 400),
        (
            "header without colon",
            "GET / HTTP/1.1\r\nHost x\r\n\r\n",
            400,
        ),
    ];
    for (name, raw, status) in cases {
        let response = http_raw(addr, raw)?;
        assert_eq!(response.status, status, "{name}");
    }
    // The server answers 431 as soon as the header block passes 16 KiB; it must then drain and
    // close cleanly so the client sees the status, never a connection reset.
    for round in 0..10 {
        let response =
            http_raw(addr, &huge_header).map_err(|err| format!("round {round}: {err}"))?;
        assert_eq!(response.status, 431, "round {round}");
    }
    Ok(())
}

#[test]
fn json_field_validation_rejects_bad_input() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("validation")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
    let long_text = format!(r#"{{"session":"s","text":"{}"}}"#, "x".repeat(16_001));
    let long_session = format!(r#"{{"session":"{}","text":"hi"}}"#, "s".repeat(257));
    let cases: [(&str, &str, &str, u16); 12] = [
        ("/api/reply", r#"{"text":"hi"}"#, "missing session", 400),
        ("/api/reply", r#"{"session":"s"}"#, "missing text", 400),
        (
            "/api/reply",
            r#"{"session":"s","text":7}"#,
            "non-string text",
            400,
        ),
        (
            "/api/reply",
            r#"{"session":" ","text":"hi"}"#,
            "blank session",
            400,
        ),
        (
            "/api/reply",
            r#"{"session":"s","text":"  "}"#,
            "blank text",
            400,
        ),
        ("/api/reply", &long_text, "text over 16000 chars", 400),
        ("/api/reply", &long_session, "session over 256 chars", 400),
        (
            "/api/reply",
            r#"{"session":"s","text":"/git push"}"#,
            "slash command",
            400,
        ),
        (
            "/api/approval",
            r#"{"id":"1","decision":"approve"}"#,
            "string id",
            400,
        ),
        ("/api/approval", r#"{"id":1}"#, "missing decision", 400),
        ("/api/open", r#"{"id":"a\nb"}"#, "control char id", 400),
        (
            "/api/devices/revoke",
            r#"{"id":" "}"#,
            "blank revoke id",
            400,
        ),
    ];
    for (path, body, name, status) in cases {
        let response = send(addr, "POST", path, &auth, Some(body))?;
        assert_eq!(response.status, status, "{name}: {}", response.body);
    }
    assert!(
        !dir.0.join("cli-queue.json").exists(),
        "rejected input must not be queued"
    );
    assert!(!dir.0.join("approvals.queue.json").exists());
    assert!(server.recent_actions().is_empty());
    Ok(())
}

#[test]
fn paired_devices_and_actions_survive_a_restart() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("restart")?;
    let (token, device_id) = {
        let server = new_server(&dir)?;
        let token = server.pair_device_for_tests("Phone")?;
        let auth = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
        let open = send(
            server.addr(),
            "POST",
            "/api/open",
            &auth,
            Some(r#"{"id":"s9"}"#),
        )?;
        assert_eq!(open.status, 200);
        let saved =
            std::fs::read_to_string(dir.0.join("companion.json")).map_err(|e| e.to_string())?;
        let saved: serde_json::Value = serde_json::from_str(&saved).map_err(|e| e.to_string())?;
        let id = saved["devices"][0]["id"]
            .as_str()
            .ok_or("device id")?
            .to_owned();
        (token, id)
    };
    let server = new_server(&dir)?;
    let auth = format!("Authorization: Bearer {token}\r\n");
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &auth, None)?.status,
        200
    );
    assert_eq!(server.recent_actions().len(), 1);
    let revoked = send(
        server.addr(),
        "DELETE",
        &format!("/api/devices/{device_id}"),
        &auth,
        None,
    )?;
    assert_eq!(revoked.status, 200);
    drop(server);
    let server = new_server(&dir)?;
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &auth, None)?.status,
        401,
        "revocation must survive a restart"
    );
    Ok(())
}

#[test]
fn connections_over_the_limit_are_dropped_and_slots_are_released() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("conn-limit")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let idle: Vec<TcpStream> = (0..32)
        .map(|_| TcpStream::connect(addr).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while server.open_connections() < 32 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.open_connections(), 32);
    // The 33rd connection is accepted by the OS but closed by the server without a response.
    let mut extra = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    extra
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let _ = extra.read_to_end(&mut buf);
    assert!(buf.is_empty(), "over-limit connection got a response");
    drop(idle);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.open_connections() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        server.open_connections(),
        0,
        "slots must be released when clients leave"
    );
    assert_eq!(
        send(addr, "GET", "/manifest.webmanifest", "", None)?.status,
        200
    );
    Ok(())
}

#[test]
fn failed_start_reports_bind_error_and_leaves_the_disk_untouched() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("bind")?;
    let first = new_server(&dir)?;
    let busy = start(CompanionConfig {
        bind: first.addr().to_string(),
        data_dir: dir.0.join("other"),
        workspace: dir.0.clone(),
        insecure_http: false,
        tls_proxy: false,
    });
    assert!(busy.is_err_and(|err| err.starts_with("bind ")));
    assert!(
        !dir.0.join("other").exists(),
        "a failed start must not touch the disk"
    );
    Ok(())
}

#[test]
fn index_page_marks_error_messages_and_leaves_on_401_and_on_return_to_the_tab() -> Result<(), String>
{
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("index-page")?;
    let server = new_server(&dir)?;
    let page = send(server.addr(), "GET", "/", "", None)?.body;
    for needle in [
        "m.error === true",
        "class=\"session error\" role=\"alert\"",
        "location.replace('/pair')",
        "visibilitychange",
        "document.hidden",
        "EventSource.CLOSED",
    ] {
        assert!(page.contains(needle), "index.html lacks {needle}");
    }
    assert!(!page.contains("gradient"), "error styling must stay flat");
    Ok(())
}
