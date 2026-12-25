//! Read-only transcript, device list/revocation and live update endpoints.

use super::harness::*;

#[test]
fn basic_auth_is_limited_to_loopback_or_explicit_insecure_http() -> Result<(), String> {
    use crate::pwa::CompanionConfig;
    use crate::pwa::auth::token::issue_device;
    use crate::pwa::http::{Header, Headers, Method, Request};
    use crate::pwa::inner::Inner;

    let dir = TempDir::new("basic-auth")?;
    let make = |bind: &str, insecure_http, tag: &str| {
        let data_dir = dir.join(tag);
        std::fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
        let config = CompanionConfig {
            bind: bind.to_owned(),
            data_dir,
            workspace: dir.to_path_buf(),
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
            data_dir: dir.join("wrong-id"),
            workspace: dir.to_path_buf(),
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
