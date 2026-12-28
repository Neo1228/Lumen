//! What `tailscale serve` adds to a request: who may pass, and what a forged header gets.

use super::harness::{TEST_GUARD, TempDir, TestResponse, new_server, send};
use crate::pwa::{CompanionConfig, CompanionServer, start_for_tailnet};

const OWNER: &str = "owner@mail.test";

fn config(dir: &TempDir, bind: &str) -> CompanionConfig {
    CompanionConfig {
        bind: bind.to_owned(),
        data_dir: dir.to_path_buf(),
        workspace: dir.to_path_buf(),
        insecure_http: false,
        tls_proxy: true,
    }
}

/// A server as the app starts it behind `tailscale serve`, with a paired device.
fn served(tag: &str) -> Result<(TempDir, CompanionServer, String), String> {
    let dir = TempDir::new(tag)?;
    let server = start_for_tailnet(config(&dir, "127.0.0.1:0"), vec![OWNER.to_owned()])?;
    let token = server.pair_device_for_tests("phone")?;
    Ok((dir, server, format!("Authorization: Bearer {token}\r\n")))
}

/// The marks the Serve proxy puts on a request, with `identity` lines added.
fn proxied(identity: &str) -> String {
    format!("X-Forwarded-For: 100.64.0.9\r\nX-Forwarded-Host: box.tailnet.ts.net\r\n{identity}")
}

fn state(server: &CompanionServer, headers: &str) -> Result<TestResponse, String> {
    send(server.addr(), "GET", "/api/state", headers, None)
}

#[test]
fn through_serve_only_the_owner_passes_and_still_needs_pairing() -> Result<(), String> {
    let _guard = TEST_GUARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_dir, server, bearer) = served("tailnet-owner")?;
    let owner = format!("Tailscale-User-Login: {OWNER}\r\n");
    let with = |identity: &str| state(&server, &format!("{}{bearer}", proxied(identity)));
    assert_eq!(with(&owner)?.status, 200);
    // The header names the owner but nothing else proves anything.
    assert_eq!(state(&server, &proxied(&owner))?.status, 401);
    for (case, identity) in [
        (
            "another member",
            "Tailscale-User-Login: guest@mail.test\r\n".to_owned(),
        ),
        (
            "a tagged machine, which Serve gives no identity",
            String::new(),
        ),
        ("two logins", format!("{owner}{owner}")),
        (
            "a CGI look-alike name",
            format!("Tailscale_User_Login: {OWNER}\r\n"),
        ),
        (
            "an internet visitor",
            "Tailscale-Funnel-Request: ?1\r\n".to_owned(),
        ),
    ] {
        assert_eq!(with(&identity)?.status, 403, "{case}");
    }
    // Not even the page that offers pairing.
    let pair = send(server.addr(), "GET", "/pair", &proxied(""), None)?;
    assert_eq!(pair.status, 403);
    // The proxied host name alone marks a request as proxied.
    let by_name = format!("Host: box.tailnet.ts.net\r\n{bearer}");
    assert_eq!(state(&server, &by_name)?.status, 403);
    // A program on this computer connects without a proxy and pairs as before.
    assert_eq!(state(&server, &bearer)?.status, 200);
    server.stop();
    Ok(())
}

#[test]
fn a_direct_client_gains_nothing_from_forged_identity_headers() -> Result<(), String> {
    let _guard = TEST_GUARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let forged = format!(
        "Tailscale-User-Login: {OWNER}\r\nTailscale-User-Name: Owner\r\nX-Forwarded-For: 127.0.0.1\r\n"
    );
    // Served: the login passes the account check and is then refused for want of a device.
    let (_dir, server, _) = served("tailnet-forged")?;
    assert_eq!(state(&server, &forged)?.status, 401);
    server.stop();
    // Not served: the headers mean nothing.
    let dir = TempDir::new("tailnet-plain")?;
    let plain = new_server(&dir)?;
    assert_eq!(state(&plain, &forged)?.status, 401);
    plain.stop();
    Ok(())
}

#[test]
fn the_account_check_is_refused_where_anyone_could_write_the_header() {
    let dir = TempDir::new("tailnet-network");
    let Ok(dir) = dir else {
        return;
    };
    let refused = start_for_tailnet(config(&dir, "0.0.0.0:0"), vec![OWNER.to_owned()]);
    assert!(refused.is_err_and(|err| err.contains("loopback")));
}

#[test]
fn funnel_reaches_signed_webhooks_only() -> Result<(), String> {
    let _guard = TEST_GUARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_dir, server, bearer) = served("tailnet-funnel")?;
    let funnel = "Tailscale-Funnel-Request: ?1\r\nX-Forwarded-For: 203.0.113.7\r\n";
    assert_eq!(state(&server, &format!("{funnel}{bearer}"))?.status, 403);
    // The webhook route is judged by its signature, not by the account check.
    let hook = send(
        server.addr(),
        "POST",
        "/api/bots/webhooks/none/none",
        funnel,
        Some("{}"),
    )?;
    assert!(
        !hook.body.contains("Funnel") && !hook.body.contains("account"),
        "{}",
        hook.body
    );
    server.stop();
    Ok(())
}
