//! A debug session ends with a `disconnect` request, not only a kill.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use super::support::*;
use crate::*;

/// Fake adapter: touches `ready` once the shell runs, copies everything the editor sends into
/// `received.log` and exits at EOF.
fn fake_adapter(dir: &Path) -> (PathBuf, PathBuf) {
    let log = dir.join("received.log");
    let script = dir.join("adapter.sh");
    let body = format!(
        "#!/bin/sh\n: > {}\ncat > {}\n",
        dir.join("ready").display(),
        log.display()
    );
    fs::write(&script, body).expect("write adapter script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod adapter");
    (script, log)
}

fn received(log: &Path) -> String {
    fs::read_to_string(log).unwrap_or_default()
}

/// Wait until the adapter's log holds `needle` (the shell copies bytes as they arrive).
fn wait_for_log(log: &Path, needle: &str) -> bool {
    wait_until(|| received(log).contains(needle))
}

/// Wait until the adapter script ran its first command: from then on a `disconnect` reaches `cat`.
fn wait_for_ready(dir: &Path) {
    assert!(
        wait_until(|| dir.join("ready").exists()),
        "the adapter never started"
    );
}

/// The disconnect wait is the adapter's whole exit budget; a passing adapter exits at EOF at once, so
/// a generous value costs nothing and removes the race with a slow `sh` start.
fn patient(state: &mut State) {
    state.dap.disconnect_wait = CEILING;
}

#[test]
fn dap_stop_sends_disconnect_before_ending_the_adapter() {
    let dir = fresh_dir("dap-disconnect");
    let (script, log) = fake_adapter(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    patient(&mut state);
    state.handle_command(&format!("/dap {} /bin/true", script.display()));
    assert!(state.dap.session.is_some());
    wait_for_ready(&dir);
    state.handle_command("/dap stop");
    assert!(state.dap.session.is_none() && state.dap.child.is_none());
    assert!(
        wait_for_log(&log, "\"command\":\"disconnect\""),
        "adapter received: {}",
        received(&log)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn quitting_with_a_debug_session_disconnects_it() {
    let dir = fresh_dir("dap-quit");
    let (script, log) = fake_adapter(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    patient(&mut state);
    state.handle_command(&format!("/dap {} /bin/true", script.display()));
    wait_for_ready(&dir);
    drop(state);
    assert!(
        wait_for_log(&log, "\"command\":\"disconnect\""),
        "adapter received: {}",
        received(&log)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stopping_an_adapter_that_ignores_disconnect_kills_it_off_the_ui_thread() {
    let dir = fresh_dir("dap-stubborn");
    let script = dir.join("adapter.sh");
    fs::write(&script, "#!/bin/sh\nexec sleep 600\n").expect("write adapter script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod adapter");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.dap.disconnect_wait = Duration::from_millis(100);
    state.handle_command(&format!("/dap {} /bin/true", script.display()));
    let pid = state
        .dap
        .child
        .as_ref()
        .and_then(|child| child.lock().ok().map(|child| child.id()))
        .expect("adapter spawned");
    // `stop` returns at once with the session gone; the kill follows the wait on a worker thread
    // (the adapter would run for ten minutes), so the UI thread never waits for the adapter.
    state.handle_command("/dap stop");
    assert!(state.dap.session.is_none() && state.dap.child.is_none());
    state.join_dap_shutdowns();
    let alive = std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    assert!(!alive, "adapter {pid} survived the shutdown");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terminated_event_is_answered_with_disconnect() {
    let dir = fresh_dir("dap-terminated");
    let log = dir.join("received.log");
    let script = dir.join("adapter.sh");
    let event = r#"{"type":"event","event":"terminated"}"#;
    let body = format!(
        "#!/bin/sh\nprintf 'Content-Length: {}\\r\\n\\r\\n%s' '{event}'\ncat > {}\n",
        event.len(),
        log.display()
    );
    fs::write(&script, body).expect("write adapter script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod adapter");
    let mut state = State::new_with_data_dir(dir.join("data"));
    patient(&mut state);
    state.handle_command(&format!("/dap {} /bin/true", script.display()));
    wait_for(&mut state, |s| s.status == "DAP terminated");
    assert_eq!(state.status, "DAP terminated");
    assert!(
        wait_for_log(&log, "\"command\":\"disconnect\""),
        "adapter received: {}",
        received(&log)
    );
    state.handle_command("/dap stop");
    let _ = fs::remove_dir_all(&dir);
}
