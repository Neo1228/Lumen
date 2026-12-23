//! Soak checks: bounded shell helpers leave no background child or helper thread behind.

use super::approval::execute_tool;
use super::fs_tools::ToolOutcome;
use crate::types::HarnessMode;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
#[cfg(unix)]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "lumen-native-leak-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::create_dir_all(&base);
    lumen_common::paths::canonicalize(&base).unwrap_or(base)
}

#[cfg(unix)]
#[test]
fn bounded_shell_kills_background_jobs_and_leaves_no_readers() {
    let root = temp_root("shell-bg");
    let pidfile = root.join("bg.pid");
    let script = format!("(sleep 600 & echo $! > '{}'); echo done", pidfile.display());
    let result = crate::run_shell_bounded(&root, &script, Duration::from_secs(5));
    let (code, stdout, _) = result.unwrap_or_default();
    assert_eq!(code, Some(0));
    assert!(stdout.contains("done"), "{stdout}");
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut pid = String::new();
    while pid.is_empty() && Instant::now() < deadline {
        pid = fs::read_to_string(&pidfile)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if pid.is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(!pid.is_empty(), "background pid file was not written");
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", &pid])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    while alive() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !alive(),
        "background child {pid} outlived the bounded command"
    );
    for _ in 0..50 {
        let _ = crate::run_shell_bounded(&root, "printf hi", Duration::from_secs(5));
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while super::shell::active_readers() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(super::shell::active_readers(), 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn hash_anchor_refuses_to_buffer_a_huge_existing_file() {
    let root = temp_root("hash-cap");
    let path = root.join("big.txt");
    let big = "a".repeat(1_100_000);
    let _ = fs::write(&path, &big);
    let (text, status) = match execute_tool(
        &root,
        HarnessMode::Build,
        "write_file",
        &json!({"path": "big.txt", "content": "small", "expected_hash": "0000000000000000"}),
    ) {
        ToolOutcome::Done(t) => (t, "done"),
        ToolOutcome::Denied(t) => (t, "denied"),
        ToolOutcome::Error(t) => (t, "error"),
    };
    assert_eq!(status, "error");
    assert!(text.contains("exceeds"), "{text}");
    let _ = fs::remove_dir_all(&root);
}
