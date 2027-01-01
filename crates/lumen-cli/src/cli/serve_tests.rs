//! `lumen serve`: argument rules, the single-instance lock and the daemon loop over a real socket.

use lumen_common::testutil::TestDir;

use super::run_permission::RunPermission;
use lumen_state::{ApprovalMode, Permission};

use super::serve::{lock_instance, parse, serve};

fn scratch(tag: &str) -> Result<TestDir, String> {
    let dir = TestDir::with_prefix("lumen-serve", tag);
    std::fs::create_dir_all(dir.join("workspace")).map_err(|err| err.to_string())?;
    Ok(dir)
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn defaults_are_loopback_with_approvals_asked() -> Result<(), String> {
    let options = parse(&[])?;
    assert_eq!(options.bind, "127.0.0.1:7341");
    assert_eq!(options.permission, RunPermission::Stored);
    assert!(!options.insecure_http && !options.tls_proxy);
    let dir = scratch("parse")?;
    let ws = dir.join("workspace");
    let given = parse(&args(&[
        "--workspace",
        &ws.display().to_string(),
        "--approvals=deny",
        "--bind",
        "localhost:0",
    ]))?;
    assert_eq!(given.permission, RunPermission::Old(ApprovalMode::Deny));
    let named = parse(&args(&["--permission", "plan"]))?;
    assert_eq!(named.permission, RunPermission::Named(Permission::Plan));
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
    assert!(usage(&["--permission", "sometimes"]).contains("expects ask, plan, edit"));
    assert!(usage(&["--permission", "ask", "--approvals", "auto"]).contains("without"));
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
    let dir = scratch("lock")?;
    let first = lock_instance(&dir)?;
    let err = lock_instance(&dir).unwrap_err();
    assert!(err.contains("another `lumen serve` already runs"), "{err}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dir)
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or(0);
        assert_eq!(mode, 0o700, "the daemon's data directory is owner-only");
    }
    drop(first);
    assert!(lock_instance(&dir).is_ok(), "released with the file");
    Ok(())
}

#[test]
fn the_served_folder_is_the_current_workspace_the_phone_sees() -> Result<(), String> {
    let dir = scratch("phone-workspace")?;
    let data = dir.join("data");
    let folder = dir.join("workspace");
    let options = parse(&args(&[
        "--workspace",
        &folder.display().to_string(),
        "--bind",
        "127.0.0.1:0",
    ]))?;
    let mut state =
        lumen_state::State::headless_with_data_dir(data.clone(), lumen_state::HeadlessRun::STORED);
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

/// A run of the daemon changes what the next desktop start finds only when the person named a
/// permission.
#[test]
fn serving_keeps_the_stored_permission_unless_one_is_named() -> Result<(), String> {
    for stored in Permission::ALL {
        for named in [None, Some(Permission::Plan), Some(Permission::Auto)] {
            let dir = scratch("stored-permission")?;
            let data = dir.join("data");
            let folder = dir.join("workspace").display().to_string();
            let mut list = vec!["--workspace", folder.as_str(), "--bind", "127.0.0.1:0"];
            if let Some(named) = named {
                list.extend(["--permission", named.as_str()]);
            }
            let options = parse(&args(&list))?;
            let mut before = lumen_state::State::new_with_data_dir(data.clone());
            before.select_permission(stored);
            drop(before);

            let mut state = lumen_state::State::headless_with_data_dir(
                data.clone(),
                lumen_state::HeadlessRun::STORED,
            );
            let (ready, _bound) = std::sync::mpsc::channel();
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
            let ran = named.unwrap_or(stored.min(Permission::Ask));
            assert_eq!(state.permission(), ran, "{stored:?} {named:?}: the run");
            state.new_session();
            drop(state);

            let desktop = lumen_state::State::new_with_data_dir(data);
            let kept = named.unwrap_or(stored);
            assert_eq!(desktop.permission(), kept, "{stored:?} {named:?}: after it");
        }
    }
    Ok(())
}
