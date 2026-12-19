//! Read-only transcript, device list/revocation and live update endpoints.

use super::harness::*;
use crate::pwa::store::lock;

fn seed_sessions(dir: &TempDir, count: usize) -> Result<(), String> {
    let messages: Vec<serde_json::Value> = (0..count)
        .map(|index| {
            serde_json::json!({
                "role": if index % 2 == 0 { "User" } else { "Assistant" },
                "text": format!("message {index}"),
                "error": false,
            })
        })
        .collect();
    let store = serde_json::json!({
        "version": 4,
        "sessions": [{"id": "s1", "title": "Main", "messages": messages}],
    });
    std::fs::write(dir.0.join("sessions.json"), store.to_string()).map_err(|err| err.to_string())
}

#[test]
fn transcript_devices_and_events_require_auth_and_support_etag() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("api-live")?;
    seed_sessions(&dir, 300)?;
    let server = new_server(&dir)?;
    let addr = server.addr();
    for path in [
        "/api/transcript?session=s1",
        "/api/transcript?session=s1&limit=5",
        "/api/devices",
        "/api/events",
        "/api/state",
    ] {
        assert_eq!(send(addr, "GET", path, "", None)?.status, 401, "{path}");
    }

    let token = server.pair_device_for_tests("Phone")?;
    let auth = format!("Authorization: Bearer {token}\r\n");

    // Device list is scoped to metadata: no token hash is exposed.
    let devices = send(addr, "GET", "/api/devices", &auth, None)?;
    assert_eq!(devices.status, 200);
    let body = devices.json()?;
    let listed = body["devices"].as_array().ok_or("devices array")?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["name"], "Phone");
    assert!(listed[0].get("token_hash").is_none());

    // Transcript is read-only and bounded.
    let transcript = send(
        addr,
        "GET",
        "/api/transcript?session=s1&limit=5",
        &auth,
        None,
    )?;
    assert_eq!(transcript.status, 200);
    let body = transcript.json()?;
    assert_eq!(body["total"], 300);
    assert_eq!(body["truncated"], true);
    let messages = body["messages"].as_array().ok_or("messages")?;
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[4]["text"], "message 299");
    assert_eq!(transcript.header("cache-control"), Some("no-store"));
    let etag = transcript.header("etag").ok_or("etag")?.to_owned();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    let not_modified = send(
        addr,
        "GET",
        "/api/transcript?session=s1&limit=5",
        &format!("{auth}If-None-Match: {etag}\r\n"),
        None,
    )?;
    assert_eq!(not_modified.status, 304);
    assert_eq!(not_modified.header("etag"), Some(etag.as_str()));
    assert!(not_modified.body.is_empty());

    let missing = send(addr, "GET", "/api/transcript?session=nope", &auth, None)?;
    assert_eq!(missing.status, 404);
    let no_session = send(addr, "GET", "/api/transcript", &auth, None)?;
    assert_eq!(no_session.status, 400);
    // A paired device cannot mutate anything through the read-only endpoint.
    let write = send(
        addr,
        "POST",
        "/api/transcript?session=s1",
        &format!("{auth}Content-Type: application/json\r\n"),
        Some("{}"),
    )?;
    assert_eq!(write.status, 405);

    let events = send(addr, "GET", "/api/events", &auth, None)?;
    assert_eq!(events.status, 200);
    assert_eq!(
        events.header("content-type"),
        Some("text/event-stream; charset=utf-8")
    );
    assert!(events.body.contains("retry: 2000"));
    assert!(events.body.contains("event: state"));
    assert!(events.body.contains("data: {"));
    Ok(())
}

#[test]
fn basic_auth_is_limited_to_loopback_or_explicit_insecure_http() -> Result<(), String> {
    use crate::pwa::CompanionConfig;
    use crate::pwa::auth::token::issue_device;
    use crate::pwa::http::{Header, Headers, Method, Request};
    use crate::pwa::inner::Inner;

    let dir = TempDir::new("basic-auth")?;
    let make = |bind: &str, insecure_http, tag: &str| {
        let data_dir = dir.0.join(tag);
        std::fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
        let config = CompanionConfig {
            bind: bind.to_owned(),
            data_dir,
            workspace: dir.0.clone(),
            insecure_http,
            tls_proxy: false,
        };
        let inner = Inner::new(config, "123456".into())?;
        let (token, device) = issue_device("Phone");
        let id = device.id.clone();
        inner
            .devices
            .add(device)
            .map_err(|err| format!("{err:?}"))?;
        let raw = lumen_integrations_base64(format!("{id}:{token}").as_bytes());
        let header = format!("Basic {raw}");
        let headers = Headers::default().with(Header::Authorization, &header);
        let req = Request {
            method: Method::Get,
            target: "/api/devices".into(),
            headers,
            body: Vec::new(),
        };
        let authed = crate::pwa::auth::authenticate(&inner, &req.headers);
        if insecure_http && authed.is_none() {
            return Err(format!("basic rejected for {header} id={id} token={token}"));
        }
        Ok::<(bool, Option<String>), String>((inner.basic_auth_allowed(), authed))
    };
    let loopback = make("127.0.0.1:7341", false, "loopback")?;
    assert!(loopback.0 && loopback.1.is_some(), "loopback Basic works");
    let lan = make("0.0.0.0:7341", false, "lan")?;
    assert!(!lan.0 && lan.1.is_none(), "LAN Basic is not even offered");
    let opted_in = make("0.0.0.0:7341", true, "optin")?;
    assert!(
        opted_in.0 && opted_in.1.is_some(),
        "explicit --insecure-http"
    );
    // A wrong id must not authenticate even with a valid token.
    let inner = Inner::new(
        CompanionConfig {
            bind: "127.0.0.1:7341".into(),
            data_dir: dir.0.join("wrong-id"),
            workspace: dir.0.clone(),
            insecure_http: false,
            tls_proxy: false,
        },
        "123456".into(),
    )?;
    let (token, device) = issue_device("Phone");
    inner
        .devices
        .add(device)
        .map_err(|err| format!("{err:?}"))?;
    let raw = lumen_integrations_base64(format!("wrong-id:{token}").as_bytes());
    let headers = Headers::default().with(Header::Authorization, &format!("Basic {raw}"));
    assert!(crate::pwa::auth::authenticate(&inner, &headers).is_none());
    Ok(())
}

fn lumen_integrations_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |acc, (i, byte)| {
            acc | u32::from(*byte) << (16 - 8 * i)
        });
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((bits >> (18 - 6 * i)) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}
