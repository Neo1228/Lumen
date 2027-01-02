//! The host list of the command sandbox, with a real sandbox, Lumen's own launcher and servers
//! on this machine: which hosts a command without network reaches, by name and by address, over
//! HTTP and HTTPS.
#![cfg(unix)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

use lumen_common::sandbox::{self, Policy, Proxy, Support};
use lumen_common::testutil::TestDir;

/// Whether this system has a sandbox. Where one is required, its absence is a failure.
fn available() -> bool {
    let Support::Unavailable(missing) = sandbox::support() else {
        return true;
    };
    let required = cfg!(target_os = "macos")
        || lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX")
            .is_some_and(|value| value == "1");
    assert!(!required, "a sandbox is required here: {missing}");
    eprintln!("skipped: {missing}");
    false
}

/// Answers every HTTP request with `served`.
fn http_server() -> u16 {
    let server = TcpListener::bind("127.0.0.1:0").expect("listen");
    let port = server.local_addr().expect("address").port();
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nserved");
        }
    });
    port
}

struct HttpsServer {
    child: Child,
    port: u16,
}

impl HttpsServer {
    /// `openssl s_server` with a certificate of its own; `-www` answers with a status page.
    fn start(dir: &Path) -> Self {
        let (key, cert) = (dir.join("key.pem"), dir.join("cert.pem"));
        let made = lumen_common::proc::command("openssl")
            .args([
                "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
            ])
            .args(["-subj", "/CN=localhost", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .stderr(Stdio::null())
            .status()
            .expect("openssl");
        assert!(made.success(), "certificate");
        let port = {
            let free = TcpListener::bind("127.0.0.1:0").expect("listen");
            free.local_addr().expect("address").port()
        };
        let child = lumen_common::proc::command("openssl")
            .args(["s_server", "-www", "-quiet", "-accept", &port.to_string()])
            .arg("-key")
            .arg(&key)
            .arg("-cert")
            .arg(&cert)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("s_server");
        lumen_common::testutil::wait_for("the HTTPS server", || {
            TcpStream::connect(("127.0.0.1", port)).is_ok()
        });
        Self { child, port }
    }
}

impl Drop for HttpsServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Sandbox {
    policy: Policy,
    _dir: TestDir,
}

impl Sandbox {
    fn new() -> Self {
        // The launcher is the program itself, as for a person; it is what opens the port inside.
        let launcher = PathBuf::from(env!("CARGO_BIN_EXE_lumen-orchestrate"));
        lumen_common::proc::use_launcher_for_tests(Some(&launcher));
        let dir = TestDir::with_prefix("lumen-sandbox", "hosts");
        let root = lumen_common::paths::canonicalize(&dir).expect("canonical");
        let (work, home, data) = (root.join("ws"), root.join("home"), root.join("data"));
        for path in [&work, &home, &data] {
            std::fs::create_dir_all(path).expect("mkdir");
        }
        let policy = Policy::new(&work, &home, &data, &[], false).expect("policy");
        Self { policy, _dir: dir }
    }

    /// Run `script` with the hosts of `listed` let through; whether it succeeded, and its words.
    fn run(&self, listed: &[&str], script: &str) -> (bool, String) {
        let hosts = listed.iter().map(|host| (*host).to_owned()).collect();
        let proxy = Proxy::start(hosts).expect("proxy");
        let mut policy = self.policy.clone();
        let args = ["-c".into(), script.into()];
        let (confined, input) =
            sandbox::confine_through(&proxy, "/bin/sh".as_ref(), &args, &mut policy)
                .expect("confine");
        let out = lumen_common::proc::command(&confined.program)
            .args(&confined.args)
            .current_dir(&policy.workspace)
            .stdin(input.unwrap_or_else(Stdio::null))
            .env("HOME", &policy.tmpdir)
            .env("TMPDIR", &policy.tmpdir)
            .output()
            .expect("run");
        let said = [out.stdout, out.stderr].map(|text| String::from_utf8_lossy(&text).into_owned());
        (out.status.success(), said.concat())
    }
}

const CURL: &str = "curl -sS -k -m 10 -f";
/// As [`CURL`], and with the words the proxy answered with.
const CURL_BODY: &str = "curl -sS -k -m 10 --fail-with-body";

#[test]
fn a_listed_host_is_reached_over_http_and_https_and_no_other_is() {
    if !available() {
        return;
    }
    let sandbox = Sandbox::new();
    let (http, https) = (http_server(), HttpsServer::start(&sandbox.policy.tmpdir));
    let plain = |host: &str| (format!("http://{host}:{http}/"), "served");
    let tls = |host: &str| (format!("https://{host}:{}/", https.port), "s_server");
    // curl itself turns the other spellings of an address into the usual one.
    let elsewhere = ["[::1]", "0.0.0.0", "lumen.invalid"];
    let spellings = ["127.0.0.1", "127.1", "2130706433"];
    let ports = |host: &str| [format!("{host}:{http}"), format!("{host}:{}", https.port)];
    for (listed, others) in [
        ("localhost", [&elsewhere[..], &spellings].concat()),
        ("127.0.0.1", [&elsewhere[..], &["localhost"]].concat()),
    ] {
        let named = ports(listed);
        let named = [named[0].as_str(), named[1].as_str()];
        for (url, expected) in [plain(listed), tls(listed)] {
            let (ok, text) = sandbox.run(&named, &format!("{CURL} {url}"));
            assert!(ok && text.contains(expected), "{listed}, {url}: {text}");
            // Without a port in its entry a host is open on the web ports only.
            let (ok, text) = sandbox.run(&[listed], &format!("{CURL} {url}"));
            assert!(!ok && text.contains("403"), "{listed}, {url}: {text}");
        }
        // Plain HTTP through a tunnel is asked for by host as well.
        let (ok, text) = sandbox.run(&named, &format!("{CURL} -p {}", plain(listed).0));
        assert!(ok && text.contains("served"), "{listed}, tunnel: {text}");
        // The same servers under what is not listed, and other places.
        for refused in others {
            for (url, _) in [plain(refused), tls(refused)] {
                let (ok, text) = sandbox.run(&named, &format!("{CURL} {url}"));
                assert!(!ok && text.contains("403"), "{listed}, {url}: {text}");
            }
        }
    }
}

/// Past the proxy there is no network, whatever a program does with the variables.
#[test]
fn nothing_is_reached_past_the_proxy() {
    if !available() {
        return;
    }
    let sandbox = Sandbox::new();
    let http = http_server();
    for target in ["127.0.0.1", "localhost", "[::1]"] {
        let direct = format!("{CURL} --noproxy '*' http://{target}:{http}/");
        let (ok, text) = sandbox.run(&["localhost", "127.0.0.1"], &direct);
        assert!(!ok && !text.contains("served"), "{target}: {text}");
    }
    let unset = format!("env -u http_proxy -u HTTP_PROXY -u ALL_PROXY -u all_proxy {CURL}");
    let (ok, text) = sandbox.run(&["localhost"], &format!("{unset} http://localhost:{http}/"));
    assert!(!ok && !text.contains("served"), "{text}");
}

/// The proxy has no door of its own: it forwards to listed hosts and says no to the rest.
#[test]
fn the_proxy_itself_answers_nothing_but_requests_for_hosts() {
    if !available() {
        return;
    }
    let sandbox = Sandbox::new();
    let machine = lumen_common::proc::command("uname")
        .arg("-n")
        .output()
        .expect("uname");
    let machine = String::from_utf8_lossy(&machine.stdout)
        .trim()
        .to_ascii_lowercase();
    let port = http_server();
    let machine_entry = format!("{machine}:{port}");
    // A name that leads here is refused as one; where it leads nowhere, nothing is connected.
    let leads_here = (machine.as_str(), port)
        .to_socket_addrs()
        .is_ok_and(|mut found| found.next().is_some());
    let refused = if leads_here {
        "address of this computer"
    } else {
        "502"
    };
    for (listed, request, answer) in [
        (
            "a.test",
            format!("{CURL} --noproxy '*' \"$http_proxy/\""),
            "400",
        ),
        ("a.test", format!("{CURL} \"$http_proxy/\""), "403"),
        ("a.test", format!("{CURL} -p \"$http_proxy/\""), "403"),
        // A listed name that leads to this machine or its network is not followed.
        (
            machine_entry.as_str(),
            format!("{CURL_BODY} http://{machine}:{port}/"),
            refused,
        ),
    ] {
        let (ok, text) = sandbox.run(&[listed], &request);
        assert!(!ok && text.contains(answer), "{request}: {text}");
    }
}

/// On Linux the port is in the network of the command alone.
#[cfg(target_os = "linux")]
#[test]
fn no_other_program_reaches_the_proxy_of_a_command() {
    if !available() {
        return;
    }
    let sandbox = Sandbox::new();
    let listening = || std::fs::read_to_string("/proc/net/tcp").expect("sockets");
    let script =
        "echo \"port ${http_proxy##*:}\"; readlink /proc/self/fd/0; grep -c . /proc/net/tcp";
    let (ok, text) = sandbox.run(&["localhost"], script);
    assert!(ok, "{text}");
    // One heading and one listening socket: the command's only way out.
    assert!(
        text.contains("/dev/null") && text.ends_with("2\n"),
        "{text}"
    );
    let port: u16 = text
        .lines()
        .find_map(|line| line.strip_prefix("port ")?.parse().ok())
        .expect("port");
    assert!(!listening().contains(&format!("0100007F:{port:04X} 00000000:0000 0A")));
}

/// A command that never starts must not leave Lumen waiting for its socket.
#[test]
fn a_proxy_nobody_came_to_ends() {
    let proxy = Proxy::start(vec!["localhost".to_owned()]).expect("proxy");
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(proxy);
        let _ = done.send(());
    });
    ended
        .recv_timeout(Duration::from_secs(20))
        .expect("the proxy ends");
}
