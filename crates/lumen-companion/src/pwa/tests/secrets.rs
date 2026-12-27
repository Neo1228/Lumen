//! A secret typed on the phone: handed over in memory, only where it cannot be read on the way.

use super::harness::*;
use crate::pwa::{CompanionConfig, offer_secrets, start, take_approvals, take_secrets};

const CANARY: &str = "canary-Zx9Qw7Lm2Pd4Rt6";

fn files_holding(dir: &std::path::Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_holding(&path, needle));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        {
            found.push(path);
        }
    }
    found
}

/// Pair a phone and post to `/api/approval` as its page does.
fn post(dir: &TempDir, bind: &str, body: &str) -> Result<u16, String> {
    let server = start(CompanionConfig {
        bind: bind.to_owned(),
        data_dir: dir.to_path_buf(),
        workspace: dir.to_path_buf(),
        insecure_http: true,
        tls_proxy: false,
    })?;
    let mut addr = server.addr();
    if addr.ip().is_unspecified() {
        addr.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
    }
    let paired = send(
        addr,
        "POST",
        "/api/pair",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        Some(&format!("code={}&name=Phone", server.pairing_code())),
    )?;
    let cookie = paired
        .header("set-cookie")
        .and_then(|cookie| cookie.split(';').next())
        .ok_or("cookie")?
        .to_owned();
    let response = send(
        addr,
        "POST",
        "/api/approval",
        &format!("Content-Type: application/json\r\nCookie: {cookie}\r\n"),
        Some(body),
    )?;
    server.stop();
    Ok(response.status)
}

#[test]
fn a_typed_secret_goes_to_the_waiting_card_and_into_no_file() -> Result<(), String> {
    let _serial = crate::pwa::store::lock(&TEST_GUARD);
    let dir = TempDir::new("secret-route")?;
    let body = format!("{{\"id\": 7, \"secret\": \"{CANARY}\"}}");
    // Nothing waits for it here: refused, not queued.
    assert_eq!(post(&dir, "127.0.0.1:0", &body)?, 409);
    offer_secrets(&dir, &[7]);
    assert_eq!(post(&dir, "127.0.0.1:0", &body)?, 200);
    let taken = take_secrets(&dir);
    assert!(taken.len() == 1 && taken[0].0 == 7 && taken[0].1 == CANARY);
    assert!(take_approvals(&dir).is_empty());
    assert_eq!(
        files_holding(&dir, CANARY),
        Vec::<std::path::PathBuf>::new()
    );
    offer_secrets(&dir, &[]);
    Ok(())
}

#[test]
fn a_secret_is_not_accepted_over_plain_http_on_the_network() -> Result<(), String> {
    let _serial = crate::pwa::store::lock(&TEST_GUARD);
    let dir = TempDir::new("secret-lan")?;
    offer_secrets(&dir, &[7]);
    let body = format!("{{\"id\": 7, \"secret\": \"{CANARY}\"}}");
    assert_eq!(post(&dir, "0.0.0.0:0", &body)?, 403);
    assert!(take_secrets(&dir).is_empty());
    offer_secrets(&dir, &[]);
    Ok(())
}
