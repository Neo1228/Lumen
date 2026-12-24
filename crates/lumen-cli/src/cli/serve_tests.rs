//! `lumen serve`: argument rules, the single-instance lock and the daemon loop over a real socket.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_state::ApprovalMode;

use super::serve::{lock_instance, parse, serve};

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

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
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
        lumen_core::paths::canonicalize(&ws).map_err(|err| err.to_string())?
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
fn tailscale_keeps_the_loopback_listener_behind_tls() -> Result<(), String> {
    let options = parse(&args(&["--tailscale"]))?;
    assert!(options.tailscale && options.tls_proxy);
    let refused = |list: &[&str]| parse(&args(list)).map(|_| ()).unwrap_err();
    assert!(refused(&["--tailscale", "--bind", "0.0.0.0:7341"]).contains("--tailscale"));
    assert!(refused(&["--tailscale", "--insecure-http"]).contains("--tailscale"));
    assert!(refused(&["--supervise"]).starts_with("error: invalid_argument:"));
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
fn the_served_folder_is_the_current_workspace_the_phone_sees() -> Result<(), String> {
    let scratch = Scratch::new("phone-workspace")?;
    let data = scratch.0.join("data");
    let folder = scratch.workspace();
    let options = parse(&args(&[
        "--workspace",
        &folder.display().to_string(),
        "--bind",
        "127.0.0.1:0",
    ]))?;
    let mut state = lumen_state::State::headless_with_data_dir(data.clone());
    let (ready, _bound) = std::sync::mpsc::channel();
    // Already stopped: everything a phone reads is published before the loop starts.
    let stop = std::sync::atomic::AtomicBool::new(true);
    serve(
        &mut state,
        &options,
        &data,
        &mut Vec::new(),
        &stop,
        false,
        &ready,
    )?;
    let bytes = std::fs::read(data.join(lumen_core::paths::COMPANION_STATE_FILE))
        .map_err(|err| err.to_string())?;
    let published: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|err| err.to_string())?;
    let folder = options.workspace.to_string_lossy();
    assert_eq!(published["workspace"], folder.as_ref());
    assert_eq!(published["workspaces"][0]["path"], folder.as_ref());
    Ok(())
}
