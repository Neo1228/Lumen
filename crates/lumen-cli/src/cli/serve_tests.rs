//! `lumen serve`: argument rules, the single-instance lock and the daemon loop over a real socket.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lumen_state::{ApprovalMode, State};

use super::serve::{ServeOptions, lock_instance, parse, serve};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Result<Self, String> {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lumen-serve-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("workspace")).map_err(|err| err.to_string())?;
        Ok(Self(path))
    }

    fn workspace(&self) -> PathBuf {
        self.0.join("workspace")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Stops the daemon when dropped, so a failed assertion cannot leave the scope waiting for it.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::yield_now();
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

fn request(addr: SocketAddr, raw: &str) -> Result<(u16, String), String> {
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|err| err.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| err.to_string())?;
    stream
        .write_all(raw.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| format!("no status in {text:?}"))?;
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    Ok((status, body))
}

#[test]
fn defaults_are_loopback_with_approvals_asked() -> Result<(), String> {
    let options = parse(&[])?;
    assert_eq!(options.bind, "127.0.0.1:7341");
    assert_eq!(options.approvals, ApprovalMode::Ask);
    assert!(!options.insecure_http && !options.tls_proxy);
    let scratch = Scratch::new("parse")?;
    let ws = scratch.workspace();
    let given = parse(&args(&[
        "--workspace",
        &ws.display().to_string(),
        "--approvals=deny",
        "--bind",
        "localhost:0",
    ]))?;
    assert_eq!(given.approvals, ApprovalMode::Deny);
    assert_eq!(
        given.workspace,
        std::fs::canonicalize(&ws).map_err(|err| err.to_string())?
    );
    Ok(())
}

#[test]
fn network_addresses_use_tls_by_default_and_plain_http_is_explicit() -> Result<(), String> {
    let usage = |list: &[&str]| parse(&args(list)).map(|_| ()).unwrap_err();
    for bind in ["0.0.0.0:7341", "192.168.1.5:7341"] {
        let options = parse(&args(&["--bind", bind]))?;
        assert!(!options.insecure_http && !options.tls_proxy, "{bind}");
    }
    // --tls-proxy means plain HTTP on this listener, so a network bind still needs the opt-in.
    let err = usage(&["--bind", "0.0.0.0:7341", "--tls-proxy"]);
    assert!(
        err.starts_with("error: invalid_argument: refusing to serve plain HTTP"),
        "{err}"
    );
    assert!(
        parse(&args(&[
            "--bind",
            "0.0.0.0:0",
            "--insecure-http",
            "--tls-proxy"
        ]))
        .is_ok()
    );
    assert!(usage(&["--bind", "nonsense"]).starts_with("error: invalid_argument:"));
    assert!(usage(&["--approvals", "sometimes"]).contains("expects ask, auto or deny"));
    assert!(usage(&["extra"]).contains("takes no arguments"));
    assert!(usage(&["--bogus"]).starts_with("error: invalid_argument:"));
    assert!(usage(&["--workspace", "/definitely/not/here"]).contains("not a directory"));
    Ok(())
}

#[test]
fn one_daemon_per_data_dir() -> Result<(), String> {
    let scratch = Scratch::new("lock")?;
    let first = lock_instance(&scratch.0)?;
    let err = lock_instance(&scratch.0).unwrap_err();
    assert!(err.contains("another `lumen serve` already runs"), "{err}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&scratch.0)
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or(0);
        assert_eq!(mode, 0o700, "the daemon's data directory is owner-only");
    }
    drop(first);
    assert!(lock_instance(&scratch.0).is_ok(), "released with the file");
    Ok(())
}

#[test]
fn the_daemon_serves_pairing_and_consumes_queued_work() -> Result<(), String> {
    let scratch = Scratch::new("daemon")?;
    let data = scratch.0.join("data");
    let options = ServeOptions {
        bind: "127.0.0.1:0".into(),
        workspace: scratch.workspace(),
        insecure_http: false,
        tls_proxy: false,
        approvals: ApprovalMode::Ask,
    };
    let stop = AtomicBool::new(false);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (id_tx, id_rx) = mpsc::channel();
    let mut banner = Vec::new();
    let outcome = std::thread::scope(|scope| -> Result<(), String> {
        let daemon = scope.spawn(|| {
            // `State` is not `Send`: the daemon thread builds and owns it.
            let mut state = State::new_with_data_dir(data.clone());
            state.new_session();
            // New sessions go to the front: index 0 is the active one, index 1 the one the
            // phone opens.
            let older = state.sessions().get(1).map(|session| session.id.clone());
            let _ = id_tx.send(older);
            serve(
                &mut state,
                &options,
                &data,
                &mut banner,
                &stop,
                false,
                &ready_tx,
            )
        });
        let result = (|| {
            let _stop = StopOnDrop(&stop);
            let older_id = id_rx
                .recv_timeout(Duration::from_secs(20))
                .map_err(|err| err.to_string())?
                .ok_or("the daemon state has one session only")?;
            let (addr, code) = ready_rx
                .recv_timeout(Duration::from_secs(20))
                .map_err(|err| format!("daemon never became ready: {err}"))?;
            // Unpaired callers get nothing.
            assert_eq!(
                request(addr, "GET /api/state HTTP/1.1\r\nHost: x\r\n\r\n")?.0,
                401
            );
            let form = format!("code={code}&name=Test");
            let (status, body) = request(
                addr,
                &format!(
                    "POST /api/pair HTTP/1.1\r\nHost: x\r\nAccept: application/json\r\n\
                     Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form}",
                    form.len()
                ),
            )?;
            assert_eq!(status, 200, "{body}");
            let token = serde_json::from_str::<serde_json::Value>(&body)
                .map_err(|err| err.to_string())?
                .get("token")
                .and_then(|token| token.as_str())
                .map(str::to_owned)
                .ok_or("no token")?;
            let session_active = |index: usize| -> bool {
                request(
                    addr,
                    &format!("GET /api/state HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\n\r\n"),
                )
                .ok()
                .and_then(|(_, body)| serde_json::from_str::<serde_json::Value>(&body).ok())
                .and_then(|json| json["sessions"][index]["active"].as_bool())
                .unwrap_or(false)
            };
            // The daemon publishes its snapshot: the newest session is the active one, first in the list.
            assert!(wait_for(|| session_active(0)), "snapshot never published");
            assert!(!session_active(1));
            // A paired device switches session: the daemon consumes the queue file.
            let payload = format!(r#"{{"id":"{older_id}"}}"#);
            let (status, body) = request(
                addr,
                &format!(
                    "POST /api/open HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\n\
                     Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
                    payload.len()
                ),
            )?;
            assert_eq!(status, 200, "{body}");
            assert!(
                wait_for(|| session_active(1)),
                "queued OpenSession was never applied"
            );
            Ok(())
        })();
        stop.store(true, Ordering::Release);
        let served = daemon
            .join()
            .map_err(|_panic| "daemon panicked".to_owned())?;
        result.and(served.map_err(String::from))
    });
    outcome?;
    let text = String::from_utf8_lossy(&banner);
    assert!(text.contains("Pairing code: "), "{text}");
    assert!(text.contains("Approvals: ask."), "{text}");
    assert!(text.contains("Stop with Ctrl-C"), "{text}");
    assert!(
        !text.contains("WARNING"),
        "loopback ask has nothing to warn about: {text}"
    );
    Ok(())
}
