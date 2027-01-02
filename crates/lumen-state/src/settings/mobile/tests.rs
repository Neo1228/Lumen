use super::devices::signed_out;
use super::*;
use lumen_common::testutil::TestDir;

/// A free port these tests can bind, release and bind again. It lies below the ranges
/// systems hand out for port 0 and for outgoing connections, so nothing else running
/// beside the test takes it while the companion restarts (a restart that loses the port
/// leaves nothing listening).
#[cfg(unix)]
fn free_port() -> u16 {
    const FIRST: u32 = 20_000;
    const SPAN: u32 = 12_000;
    // Spread the processes apart, and never hand two tests of one process the same port.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let start = std::process::id().wrapping_mul(17) % SPAN;
    (0..SPAN)
        .map(|_| NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
        .filter_map(|step| u16::try_from(FIRST + (start + step) % SPAN).ok())
        .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .unwrap_or(0)
}

#[cfg(unix)]
fn script(path: &std::path::Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("script dir");
    }
    lumen_common::testutil::write_script(path, &format!("#!/bin/sh\n{body}\n"));
}

#[cfg(unix)]
fn fake_tailscale(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("tailscale");
    let body = format!(
        r#"echo "$*" >> "{dir}/tailscale.calls"
case "$1" in
  status)
printf '%s' '{{"BackendState":"Running","CertDomains":["box.tailnet.test"],"Self":{{"DNSName":"box.tailnet.test.","HostName":"box"}},"CurrentTailnet":{{"MagicDNSSuffix":"tailnet.test","MagicDNSEnabled":true}}}}' ;;
  serve) exit 0 ;;
  cert)
shift
while [ $# -gt 0 ]; do
  case "$1" in
    --cert-file) cp "{dir}/fixture/cert.pem" "$2"; shift 2 ;;
    --key-file) cp "{dir}/fixture/key.pem" "$2"; shift 2 ;;
    *) shift ;;
  esac
done ;;
esac"#,
        dir = dir.display()
    );
    script(&path, &body);
    path
}

#[cfg(unix)]
fn fake_mdns(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("dns-sd");
    let body = format!(
        "printf '%s\\n' \"$@\" > \"{}/mdns.args.tmp\"\nmv \"{}/mdns.args.tmp\" \"{}/mdns.args\"\nexec sleep 30",
        dir.display(),
        dir.display(),
        dir.display()
    );
    script(&path, &body);
    path
}

#[cfg(unix)]
fn state_in(dir: &std::path::Path) -> State {
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data dir");
    let mut state = State::headless_with_data_dir(data);
    state.mobile_set_tailscale_bin(Some(fake_tailscale(dir)));
    state.mobile_set_mdns_tool(Some((MdnsTool::DnsSd, fake_mdns(dir))));
    state
}

fn settle(state: &mut State) {
    while state.mobile_probe_pending() {
        state.poll_settings_mobile();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn two_tests_of_one_process_never_get_the_same_port() {
    assert_ne!(free_port(), free_port());
}

#[test]
fn loopback_addresses_are_recognised() {
    for local in [
        "http://127.0.0.1:7341/pair",
        "https://localhost/pair",
        "http://[::1]:7341/x",
        "http://0.0.0.0:7341",
        "127.0.0.1:7341",
    ] {
        assert!(is_loopback_url(local), "{local}");
    }
    for reachable in [
        "https://192.168.0.12:7341/pair",
        "https://box.tailnet.test/pair",
        "https://[fd00::1]:7341/pair",
    ] {
        assert!(!is_loopback_url(reachable), "{reachable}");
    }
}

/// A state that never runs this machine's Tailscale or mDNS tools, on a free port.
fn hermetic(dir: &std::path::Path) -> State {
    let mut state = State::headless_with_data_dir(dir.join("data"));
    state.mobile_set_tailscale_bin(Some(dir.join("no-tailscale")));
    state.mobile_set_mdns_tool(Some((MdnsTool::DnsSd, dir.join("no-dns-sd"))));
    state.app.settings_ui.mobile.port = 0;
    state
}

#[test]
fn a_loopback_server_is_not_offered_to_a_phone() {
    let dir = TestDir::with_prefix("lumen-mobile", "loopback");
    let mut state = hermetic(&dir);
    state.mobile_start(false);
    let mobile = state.settings_ui().mobile();
    assert!(mobile.running(), "{:?}", mobile.error());
    assert_eq!(mobile.phone_url(), None);
    assert_eq!(mobile.share_base_url(), None);
    state.mobile_stop();
}

#[test]
fn the_companion_is_on_again_after_a_restart_until_it_is_stopped() {
    let dir = TestDir::with_prefix("lumen-mobile", "restore");
    let mut state = hermetic(&dir);
    state.mobile_start(false);
    assert!(state.settings_ui().mobile().running());
    // Quitting drops the server without `mobile_stop`.
    drop(state);

    let mut next = hermetic(&dir);
    next.mobile_restore();
    assert!(next.settings_ui().mobile().running());
    assert!(!next.settings_ui().mobile().network());
    next.mobile_stop();
    drop(next);

    let mut stopped = hermetic(&dir);
    stopped.mobile_restore();
    assert!(!stopped.settings_ui().mobile().running());
}

#[cfg(unix)]
#[test]
fn tailscale_serve_fronts_the_companion_and_mdns_advertises() {
    let dir = TestDir::with_prefix("lumen-mobile-ts", "serve");
    let mut state = state_in(&dir);
    state.app.settings_ui.mobile.port = free_port();
    let port = state.app.settings_ui.mobile.port;
    // On a loaded machine the stand-in can miss the probe's own limit: ask again.
    lumen_common::testutil::wait_for("a probe that answers", || {
        state.mobile_tailscale_probe();
        settle(&mut state);
        let status = state.settings_ui().mobile().tailscale();
        status.is_some_and(|status| status.https_ready())
    });
    let status = state.settings_ui().mobile().tailscale().expect("probed");
    assert_eq!(status.magic_dns_name(), Some("box.tailnet.test"));

    state.mobile_tailscale_serve();
    settle(&mut state);
    let mobile = state.settings_ui().mobile();
    assert!(mobile.running(), "{:?}", mobile.error());
    assert!(mobile.tailscale_serving());
    assert!(mobile.tls_proxy());
    assert_eq!(mobile.tls_mode(), Some(TlsMode::Proxy));
    assert_eq!(
        mobile.tailscale_url().as_deref(),
        Some("https://box.tailnet.test/pair")
    );
    assert!(mobile.mdns_running());
    assert!(
        mobile
            .mdns_banner()
            .is_some_and(|banner| banner.contains("_lumen._tcp")),
        "{:?}",
        mobile.mdns_banner()
    );
    let mut args = String::new();
    lumen_common::testutil::wait_for("the advertiser's arguments", || {
        args = std::fs::read_to_string(dir.join("mdns.args")).unwrap_or_default();
        !args.is_empty()
    });
    let lines: Vec<&str> = args.lines().collect();
    assert!(
        lines.starts_with(&["-R", "Lumen", "_lumen._tcp", "local"]),
        "{args}"
    );
    assert!(lines.contains(&"path=/pair"), "{args}");
    assert!(lines.contains(&"proto=https"), "{args}");
    assert!(lines.contains(&port.to_string().as_str()), "{args}");

    state.mobile_stop();
    assert!(!state.settings_ui().mobile().running());
    assert!(!state.settings_ui().mobile().mdns_running());
    assert!(!state.settings_ui().mobile().tailscale_serving());
    let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
    assert!(calls.contains(&format!("serve --bg {port}")), "{calls}");
    assert!(calls.contains("serve --https=443 off"), "{calls}");
}

/// The fake CLI of [`fake_tailscale`] with a signed-in owner and port 443 doing `serve`.
#[cfg(unix)]
fn owned_tailscale(dir: &std::path::Path, serve: &str) -> PathBuf {
    let path = dir.join("tailscale");
    let body = format!(
        r#"echo "$*" >> "{dir}/tailscale.calls"
case "$1 $2" in
"status --json") printf '%s' '{{"BackendState":"Running","CertDomains":["box.tailnet.test"],"Self":{{"DNSName":"box.tailnet.test.","UserID":7}},"User":{{"7":{{"LoginName":"owner@mail.test"}}}},"CurrentTailnet":{{"MagicDNSSuffix":"tailnet.test","MagicDNSEnabled":true}}}}' ;;
"serve status") printf '%s' '{serve}' ;;
*) exit 0 ;;
esac"#,
        dir = dir.display()
    );
    script(&path, &body);
    path
}

/// The status line answering a `/pair` request that came through the Serve proxy.
#[cfg(unix)]
fn pair_as(port: u16, login: &str) -> String {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connects");
    write!(
        stream,
        "GET /pair HTTP/1.1\r\nHost: box.tailnet.test\r\nX-Forwarded-For: 100.64.0.9\r\n\
         Tailscale-User-Login: {login}\r\nConnection: close\r\n\r\n"
    )
    .expect("sends");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.lines().next().unwrap_or_default().to_owned()
}

#[cfg(unix)]
#[test]
fn serve_answers_only_the_owner_until_the_tailnet_is_let_in() {
    let dir = TestDir::with_prefix("lumen-mobile-ts", "owner");
    let mut state = hermetic(&dir);
    state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
    state.app.settings_ui.mobile.port = free_port();
    let port = state.app.settings_ui.mobile.port;
    state.mobile_tailscale_serve();
    settle(&mut state);
    let mobile = state.settings_ui().mobile();
    assert!(mobile.tailscale_serving(), "{:?}", mobile.error());
    assert_eq!(mobile.tailnet_login(), Some("owner@mail.test"));
    assert!(pair_as(port, "owner@mail.test").contains("200"));
    assert!(pair_as(port, "guest@mail.test").contains("403"));

    // The check comes back with the companion after a restart.
    drop(state);
    let mut state = hermetic(&dir);
    state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
    state.app.settings_ui.mobile.port = port;
    state.mobile_restore();
    settle(&mut state);
    let mobile = state.settings_ui().mobile();
    assert!(mobile.running(), "{:?}", mobile.error());
    assert!(pair_as(port, "guest@mail.test").contains("403"));

    state.mobile_set_tailnet_any_user(true);
    settle(&mut state);
    assert!(pair_as(port, "guest@mail.test").contains("200"));

    // A companion remembered without an owner (or with another one) catches up.
    state.mobile_set_tailnet_any_user(false);
    state.app.settings_ui.mobile.tailnet_login = Some("former@mail.test".to_owned());
    state.mobile_tailscale_probe();
    settle(&mut state);
    assert!(pair_as(port, "owner@mail.test").contains("200"));
    assert!(pair_as(port, "guest@mail.test").contains("403"));
    state.mobile_stop();
}

#[cfg(unix)]
#[test]
fn a_serve_that_is_not_lumens_is_never_replaced() {
    let dir = TestDir::with_prefix("lumen-mobile-ts", "taken");
    let mut state = hermetic(&dir);
    let taken =
        r#"{"Web":{"box.tailnet.test:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}}}"#;
    state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, taken)));
    state.mobile_tailscale_serve();
    settle(&mut state);
    assert!(!state.settings_ui().mobile().tailscale_serving());
    assert!(!state.settings_ui().mobile().running());
    assert!(state.status().to_string().contains("127.0.0.1:3000"));
    let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
    assert!(!calls.contains("serve --bg"), "{calls}");
}

#[cfg(unix)]
#[test]
fn a_second_mobile_window_leaves_serve_alone() {
    let dir = TestDir::with_prefix("lumen-mobile-ts", "second");
    let mut first = hermetic(&dir);
    first.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
    first.app.settings_ui.mobile.port = free_port();
    let port = first.app.settings_ui.mobile.port;
    first.mobile_tailscale_serve();
    settle(&mut first);
    assert!(first.settings_ui().mobile().tailscale_serving());

    // A second window restores, and then tries to serve the same port itself.
    let mut second = hermetic(&dir);
    second.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
    second.app.settings_ui.mobile.port = port;
    second.mobile_restore();
    settle(&mut second);
    assert!(!second.settings_ui().mobile().running());
    second.mobile_tailscale_serve();
    settle(&mut second);
    assert!(!second.settings_ui().mobile().running());
    assert!(!second.settings_ui().mobile().tailscale_serving());
    second.mobile_stop();
    drop(second);

    let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
    assert!(!calls.contains("off"), "{calls}");
    assert!(pair_as(port, "owner@mail.test").contains("200"));
    first.mobile_stop();
    let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
    assert!(calls.contains("serve --https=443 off"), "{calls}");
}

#[test]
fn a_mobile_sign_out_to_make_room_is_told_apart_from_a_revoke() {
    let device = |id: &str, created_unix| PairedDevice {
        id: id.to_owned(),
        name: format!("Phone {id}"),
        token_hash: String::new(),
        created_unix,
        last_seen_unix: created_unix,
    };
    let now = 100 * 86_400;
    let before = [device("a", now - 60), device("old", 1)];
    let paired = [device("b", now)];
    assert_eq!(signed_out(&before, &paired, now), ["Phone a"]);
    // A revoke removes without adding.
    assert!(signed_out(&before, &before[1..], now).is_empty());
}

#[test]
fn a_serving_mobile_companion_reports_a_failed_renewal_once() {
    let dir = TestDir::with_prefix("lumen-mobile", "renewal");
    let mut state = hermetic(&dir);
    state.mobile_start(false);
    assert!(state.settings_ui().mobile().running());
    // A certificate pair fetched with `tailscale cert`, and the companion's failure mark.
    let certs = tailscale::cert_dir(&state.host.data_dir);
    std::fs::create_dir_all(&certs).expect("certs");
    for name in ["cert.pem", "key.pem", CERT_FAILED_FILE] {
        std::fs::write(certs.join(name), "7").expect("file");
    }
    state.app.settings_ui.mobile.tailscale_cert = true;
    state.app.settings_ui.mobile.watched = None;
    let now = Instant::now();
    assert!(state.mobile_watch(now));
    assert_eq!(
        state.status().to_string(),
        lumen_i18n::tr("state_fix.cert.renewal_failed")
    );
    state.status = StatusMessage::ready();
    assert!(!state.mobile_watch(now + WATCH_EVERY), "said once");
    state.mobile_stop();
}

fn serving_port(state: &State) -> u16 {
    let server = state.app.settings_ui.mobile.server.as_ref();
    server.map_or(0, |server| server.addr().port())
}

#[test]
fn restarting_and_stopping_the_server_do_not_wait_on_this_thread() {
    let dir = TestDir::with_prefix("lumen-mobile", "no-wait");
    let mut state = hermetic(&dir);
    let actions: [fn(&mut State); 3] = [
        |state| state.mobile_start(false),
        |state| state.mobile_set_network(true),
        State::mobile_stop,
    ];
    for act in actions {
        state.mobile_set_network(false);
        state.mobile_start(false);
        settle(&mut state);
        let port = serving_port(&state);
        assert_ne!(port, 0, "{:?}", state.settings_ui().mobile().error());
        lumen_core::jobs::hold_workers(true);
        act(&mut state);
        // The old server waits for a worker to stop it: this thread did not.
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err());
        lumen_core::jobs::hold_workers(false);
        settle(&mut state);
    }
}

#[test]
fn a_restart_onto_a_port_that_stays_taken_says_so() {
    let dir = TestDir::with_prefix("lumen-mobile", "held-port");
    let mut state = hermetic(&dir);
    state.mobile_start(false);
    let holder = std::net::TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = holder.local_addr().expect("address").port();
    state.app.settings_ui.mobile.port = port;
    state.mobile_start(false);
    // Nothing has failed yet: the wait for the port is a worker's.
    assert!(
        state.status().to_string().contains("Restarting"),
        "{}",
        state.status()
    );
    settle(&mut state);
    assert!(!state.settings_ui().mobile().running());
    let said = state.status().to_string();
    assert!(
        said.contains(&port.to_string()) && said.contains("in use"),
        "{said}"
    );
}
