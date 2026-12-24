//! Security headers, generic 500s and the legacy device-hash migration, over real sockets.

use super::harness::*;
use crate::pwa::store::lock;

const SECURITY_HEADERS: [(&str, &str); 4] = [
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    ("x-frame-options", "DENY"),
    (
        "content-security-policy",
        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
    ),
];

#[test]
fn every_response_carries_the_security_headers() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("security-headers")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
    let code = server.pairing_code().to_owned();
    let responses = [
        ("asset", send(addr, "GET", "/", "", None)?),
        (
            "manifest",
            send(addr, "GET", "/manifest.webmanifest", "", None)?,
        ),
        ("pair page", send(addr, "GET", "/pair", "", None)?),
        ("head", send(addr, "HEAD", "/", "", None)?),
        ("options", send(addr, "OPTIONS", "/api/state", "", None)?),
        ("404", send(addr, "GET", "/nope", "", None)?),
        ("401", send(addr, "GET", "/api/state", "", None)?),
        ("405", send(addr, "POST", "/", "", None)?),
        ("api state", send(addr, "GET", "/api/state", &auth, None)?),
        (
            "api post",
            send(addr, "POST", "/api/open", &auth, Some(r#"{"id":"s"}"#))?,
        ),
        ("400", send(addr, "GET", "/%zz", "", None)?),
        (
            "413",
            http_raw(
                addr,
                "POST /api/reply HTTP/1.1\r\nContent-Length: 70000\r\n\r\n",
            )?,
        ),
        (
            "redirect",
            send(
                addr,
                "POST",
                "/api/pair",
                "Content-Type: application/x-www-form-urlencoded\r\n",
                Some(&format!("code={code}")),
            )?,
        ),
    ];
    for (name, response) in &responses {
        for (header, value) in SECURITY_HEADERS {
            assert_eq!(response.header(header), Some(value), "{name}: {header}");
        }
    }
    for (name, response) in &responses {
        if response.header("content-type") == Some("application/json") {
            assert_eq!(response.header("cache-control"), Some("no-store"), "{name}");
        }
    }
    Ok(())
}

#[test]
fn csp_allows_the_inline_app_and_nothing_remote() {
    let (_, csp) = SECURITY_HEADERS[3];
    for needed in [
        "script-src 'self' 'unsafe-inline'",
        "style-src 'self' 'unsafe-inline'",
        "connect-src 'self'",
    ] {
        assert!(csp.contains(needed), "{needed}");
    }
    assert!(!csp.contains("http:") && !csp.contains("https:") && !csp.contains("*"));
}

#[test]
fn storage_failures_return_a_generic_500_without_paths() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("generic-500")?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
    // A directory where the queue file belongs makes the append fail.
    std::fs::create_dir(dir.0.join("approvals.queue.json")).map_err(|e| e.to_string())?;
    let approval = send(
        addr,
        "POST",
        "/api/approval",
        &auth,
        Some(r#"{"id":1,"decision":"approve"}"#),
    )?;
    assert_eq!(approval.status, 500);
    let leaks = |body: &str| {
        let data_dir = dir.0.display().to_string();
        body.contains(&data_dir)
            || body.contains("io:")
            || body.contains("approvals")
            || body.contains("os error")
    };
    assert!(!leaks(&approval.body), "500 leaked: {}", approval.body);
    assert_eq!(approval.json()?["error"], "internal error");

    let dir2 = TempDir::new("generic-500-pair")?;
    let server2 = new_server(&dir2)?;
    std::fs::create_dir(dir2.0.join("companion.json")).map_err(|e| e.to_string())?;
    let code = server2.pairing_code().to_owned();
    let pair = send(
        server2.addr(),
        "POST",
        "/api/pair",
        "Accept: application/json\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={code}")),
    )?;
    assert_eq!(pair.status, 500);
    assert!(
        !leaks(&pair.body) && !pair.body.contains(&dir2.0.display().to_string()),
        "{}",
        pair.body
    );
    assert_eq!(pair.json()?["error"], "internal error");
    Ok(())
}

#[test]
fn legacy_fnv_devices_migrate_to_sha256_on_first_use_and_can_be_revoked() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("migrate")?;
    let token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let legacy = format!("{:016x}", lumen_core::textutil::fnv1a64(token.as_bytes()));
    let seeded = serde_json::json!({"devices": [{
        "id": "legacy-device", "name": "Old phone", "token_hash": legacy,
        "created_unix": 1, "last_seen_unix": 1
    }]});
    std::fs::write(dir.0.join("companion.json"), seeded.to_string()).map_err(|e| e.to_string())?;
    let stored = |dir: &TempDir| -> Result<String, String> {
        let text =
            std::fs::read_to_string(dir.0.join("companion.json")).map_err(|e| e.to_string())?;
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        Ok(value["devices"][0]["token_hash"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    };
    let bearer = format!("Authorization: Bearer {token}\r\n");
    {
        let server = new_server(&dir)?;
        assert_eq!(
            send(
                server.addr(),
                "GET",
                "/api/state",
                "Authorization: Bearer wrong\r\n",
                None
            )?
            .status,
            401
        );
        assert_eq!(
            stored(&dir)?,
            legacy,
            "a failed login must not migrate anything"
        );
        assert_eq!(
            send(server.addr(), "GET", "/api/state", &bearer, None)?.status,
            200
        );
        let migrated = stored(&dir)?;
        assert_eq!(migrated.len(), 64, "rewritten as SHA-256: {migrated}");
        assert_ne!(migrated, legacy);
        assert_eq!(
            send(server.addr(), "GET", "/api/state", &bearer, None)?.status,
            200
        );
    }
    // The phone stays paired across a restart, now on the SHA-256 entry.
    let server = new_server(&dir)?;
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &bearer, None)?.status,
        200
    );
    let migrated = stored(&dir)?;
    // The stored hash itself is not a credential.
    let as_token = format!("Authorization: Bearer {migrated}\r\n");
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &as_token, None)?.status,
        401
    );
    let revoked = send(
        server.addr(),
        "DELETE",
        "/api/devices/legacy-device",
        &bearer,
        None,
    )?;
    assert_eq!(revoked.status, 200);
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &bearer, None)?.status,
        401
    );
    Ok(())
}

#[test]
fn the_approval_card_shows_what_the_tool_will_do_not_just_its_name() {
    let app = crate::pwa::assets::APP.text();
    assert!(
        app.contains("item.detail"),
        "the page never reads the approval detail"
    );
    assert!(app.contains(r#"class="detail""#));
    // The detail is model-controlled text: it must be escaped before it becomes HTML.
    assert!(
        app.contains("esc(item.detail)"),
        "unescaped approval detail would be an XSS sink"
    );
}

#[test]
fn a_paired_device_cannot_unpair_another_one() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("revoke-other")?;
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let hash = crate::pwa::auth::token::hash_token;
    let seeded = serde_json::json!({"devices": [
        {"id": "device-a", "name": "A", "token_hash": hash(&a), "created_unix": 1, "last_seen_unix": 1},
        {"id": "device-b", "name": "B", "token_hash": hash(&b), "created_unix": 1, "last_seen_unix": 1},
    ]});
    std::fs::write(dir.0.join("companion.json"), seeded.to_string()).map_err(|e| e.to_string())?;
    let server = new_server(&dir)?;
    let bearer_a = format!("Authorization: Bearer {a}\r\n");
    let bearer_b = format!("Authorization: Bearer {b}\r\n");
    // A tries both revoke routes against B.
    let delete = send(
        server.addr(),
        "DELETE",
        "/api/devices/device-b",
        &bearer_a,
        None,
    )?;
    assert_eq!(delete.status, 403, "{}", delete.body);
    let body = serde_json::json!({"id": "device-b"}).to_string();
    let post = send(
        server.addr(),
        "POST",
        "/api/devices/revoke",
        &format!("{bearer_a}Content-Type: application/json\r\n"),
        Some(&body),
    )?;
    assert_eq!(post.status, 403, "{}", post.body);
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &bearer_b, None)?.status,
        200,
        "B is still paired"
    );
    // The list says which row is the caller, so the page offers "unpair" only there.
    let listed = send(server.addr(), "GET", "/api/devices", &bearer_a, None)?;
    let listed: serde_json::Value =
        serde_json::from_str(&listed.body).map_err(|e| e.to_string())?;
    for device in listed["devices"].as_array().ok_or("no devices")? {
        assert_eq!(device["current"], device["id"] == "device-a", "{device}");
    }
    // A can unpair itself.
    assert_eq!(
        send(
            server.addr(),
            "DELETE",
            "/api/devices/device-a",
            &bearer_a,
            None
        )?
        .status,
        200
    );
    assert_eq!(
        send(server.addr(), "GET", "/api/state", &bearer_a, None)?.status,
        401
    );
    Ok(())
}

#[test]
fn pairing_code_is_never_put_in_a_url_or_a_get_form() {
    let pair = crate::pwa::assets::PAIR.text();
    assert!(pair.contains("fetch('/api/pair'"));
    assert!(pair.contains("method: 'POST'"));
    assert!(!pair.contains("method=\"get\""));
    assert!(!pair.contains("?code="));
    assert!(!pair.contains("URLSearchParams"));
    let app = crate::pwa::assets::APP.text();
    assert!(app.contains("/api/devices"));
    // Unpairing is offered for this phone only, through logout, never for another id.
    assert!(app.contains("data-unpair") && app.contains("/api/logout"));
    assert!(!app.contains("data-revoke="));
    assert!(!app.contains("navigator.sendBeacon('/api/pair'"));
}

#[test]
fn a_rebound_host_name_is_refused_on_loopback() -> Result<(), String> {
    let (_dir, server) = start_test_server("rebind")?;
    let raw = |host: &str| {
        http_raw(
            server.addr(),
            &format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
    };
    assert_eq!(raw("attacker.invalid:7341")?.status, 403);
    assert_eq!(raw("localhost:7341")?.status, 200);
    assert_eq!(raw("box.tailnet.ts.net")?.status, 200);
    server.stop();
    Ok(())
}

#[test]
fn the_pair_page_drops_the_secret_before_it_loads_anything() {
    let pair = crate::pwa::assets::PAIR.text();
    let cleared = pair.find("history.replaceState").unwrap_or(usize::MAX);
    for request in ["src=", "href=", "fetch("] {
        assert!(cleared < pair.find(request).unwrap_or(0), "{request}");
    }
    assert!(
        !crate::pwa::assets::SERVICE_WORKER
            .text()
            .contains("cache.put")
    );
}
