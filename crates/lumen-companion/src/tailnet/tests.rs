use super::*;
use crate::tailscale::parse_status_json;

fn running() -> Value {
    serde_json::json!({
        "BackendState": "Running",
        "CurrentTailnet": {"MagicDNSSuffix": "tailnet.test", "MagicDNSEnabled": true},
        "CertDomains": ["box.tailnet.test"],
        "Self": {"DNSName": "box.tailnet.test.", "UserID": 7},
        "User": {"7": {"LoginName": "owner@mail.test"}},
    })
}

fn status_of(value: &Value) -> Result<TailscaleStatus, String> {
    parse_status_json(&value.to_string())
}

fn served(proxy: &str, funnel: bool) -> String {
    serde_json::json!({
        "TCP": {"443": {"HTTPS": true}},
        "Web": {"box.tailnet.test:443": {"Handlers": {"/": {"Proxy": proxy}}}},
        "AllowFunnel": {"box.tailnet.test:443": funnel},
    })
    .to_string()
}

/// Every state the user can be in, from the CLI output that produces it.
#[test]
fn every_diagnostic_state_is_named() -> Result<(), String> {
    let check = |status: &TailscaleStatus, expected: Diagnosis| {
        assert_eq!(diagnose(status, 7341), expected, "{status:?}");
        assert!(!expected.advice().is_empty());
    };
    check(&TailscaleStatus::missing(), Diagnosis::NotInstalled);
    let unreachable = TailscaleStatus {
        installed: true,
        error: Some("failed to connect to local Tailscale service".to_owned()),
        ..TailscaleStatus::default()
    };
    check(&unreachable, Diagnosis::Unreachable);
    for (state, expected) in [
        ("NeedsLogin", Diagnosis::SignedOut),
        ("NeedsMachineAuth", Diagnosis::NeedsApproval),
        ("Stopped", Diagnosis::Stopped),
        ("Starting", Diagnosis::Starting),
        ("NoState", Diagnosis::Starting),
    ] {
        let mut value = running();
        value["BackendState"] = state.into();
        check(&status_of(&value)?, expected);
    }
    let mut value = running();
    value["Self"]["Expired"] = true.into();
    check(&status_of(&value)?, Diagnosis::KeyExpired);
    let mut value = running();
    value["CurrentTailnet"]["MagicDNSEnabled"] = false.into();
    check(&status_of(&value)?, Diagnosis::NoMagicDns);
    let mut value = running();
    value["CertDomains"] = Value::Null;
    check(&status_of(&value)?, Diagnosis::HttpsDisabled);

    let mut status = status_of(&running())?;
    check(&status, Diagnosis::Ready);
    status.serve_config = Some("{}".to_owned());
    check(&status, Diagnosis::Ready);
    status.serve_config = Some(served("http://127.0.0.1:7341", false));
    check(&status, Diagnosis::Serving);
    status.serve_config = Some(served("http://127.0.0.1:7341", true));
    check(&status, Diagnosis::Funneled);
    status.serve_config = Some(served("http://127.0.0.1:3000", false));
    let taken = Diagnosis::PortTaken {
        target: "http://127.0.0.1:3000".to_owned(),
    };
    check(&status, taken.clone());
    assert!(!taken.blocks_tailnet() && Diagnosis::SignedOut.blocks_tailnet());
    Ok(())
}

#[test]
fn port_443_is_read_from_every_kind_of_serve_configuration() {
    assert_eq!(port_443("", 7341), Some(Port443::Free));
    assert_eq!(port_443("{}", 7341), Some(Port443::Free));
    assert_eq!(port_443("No serve config", 7341), None);
    let elsewhere =
        r#"{"Web":{"box.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:1"}}}}}"#;
    assert_eq!(port_443(elsewhere, 7341), Some(Port443::Free));
    let forward = r#"{"TCP":{"443":{"TCPForward":"127.0.0.1:22"}}}"#;
    assert_eq!(
        port_443(forward, 7341),
        Some(Port443::Taken("a TCP forward to 127.0.0.1:22".to_owned()))
    );
    let files = r#"{"Web":{"box.ts.net:443":{"Handlers":{"/":{"Path":"/srv"}}}}}"#;
    assert_eq!(
        port_443(files, 7341),
        Some(Port443::Taken("files or text".to_owned()))
    );
    // A `tailscale serve 3000` left open in a terminal holds the port as well.
    let foreground = serde_json::json!({
        "Foreground": {"abc": {
            "TCP": {"443": {"HTTPS": true}},
            "Web": {"box.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}},
        }},
    });
    assert_eq!(
        port_443(&foreground.to_string(), 7341),
        Some(Port443::Taken("http://127.0.0.1:3000".to_owned()))
    );
}

#[test]
fn the_owner_is_named_only_for_a_computer_signed_in_as_a_person() -> Result<(), String> {
    let status = status_of(&running())?;
    assert_eq!(status.self_login.as_deref(), Some("owner@mail.test"));
    let mut value = running();
    value["Self"]["Tags"] = serde_json::json!(["tag:server"]);
    let tagged = status_of(&value)?;
    assert_eq!((tagged.self_login, tagged.self_tagged), (None, true));
    Ok(())
}

#[test]
fn devices_are_computers_the_user_can_reach() -> Result<(), String> {
    let mut value = running();
    value["Peer"] = serde_json::json!({
        "nodekey:a": {"DNSName": "Zeta.tailnet.test.", "OS": "linux", "Online": true,
                      "HostName": "$(id)", "TailscaleIPs": ["fd7a::1", "100.64.0.2"],
                      "sshHostKeys": ["ssh-ed25519 AAAA"]},
        "nodekey:b": {"DNSName": "air.tailnet.test.", "OS": "macOS", "Online": false},
        "nodekey:c": {"DNSName": "phone.tailnet.test.", "OS": "iOS", "Online": true},
        "nodekey:d": {"DNSName": "guest.other.test.", "OS": "linux", "ShareeNode": true},
        "nodekey:e": {"DNSName": "old.tailnet.test.", "OS": "linux", "Expired": true},
        "nodekey:f": {"DNSName": "exit.mullvad.test.", "OS": "linux",
                      "Tags": ["tag:mullvad-exit-node"]},
        "nodekey:g": {"DNSName": "-oProxyCommand=x.", "OS": "linux"},
    });
    let peers = status_of(&value)?.peers;
    let names: Vec<&str> = peers.iter().map(|peer| peer.name.as_str()).collect();
    assert_eq!(names, ["zeta", "air"], "{peers:?}");
    assert!(peers[0].tailscale_ssh && !peers[1].tailscale_ssh);
    assert_eq!(peers[0].address(true), Some("zeta.tailnet.test"));
    assert_eq!(peers[0].address(false), Some("100.64.0.2"));
    Ok(())
}

#[test]
fn only_tailscale_login_links_are_passed_on() {
    let banner = "# Tailscale SSH requires an additional check.\n\
                  # To authenticate, visit: https://login.tailscale.com/a/l1b2c3.\n";
    assert_eq!(
        login_url(banner).as_deref(),
        Some("https://login.tailscale.com/a/l1b2c3")
    );
    assert_eq!(
        login_url("visit: https://login.tailscale.com.evil.test/a/x"),
        None
    );
    assert_eq!(login_url("visit: http://login.tailscale.com/a/x"), None);
    assert_eq!(login_url("https://login.tailscale.com/"), None);
}

#[test]
fn a_login_header_matches_the_whole_login_only() {
    let owner = vec!["Owner@Mail.test".to_owned()];
    assert!(login_allowed("owner@mail.test", &owner));
    assert!(login_allowed("=?utf-8?q?owner=40mail.test?=", &owner));
    for other in [
        "",
        "owner@mail.test.evil",
        "xowner@mail.test",
        "owner@mail.test, x@y",
        "=?utf-8?b?b3duZXI=?=",
        "=?utf-8?q?owner=4",
    ] {
        assert!(!login_allowed(other, &owner), "{other}");
    }
}
