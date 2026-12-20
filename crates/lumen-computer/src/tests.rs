#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test module uses direct assertions"
)]

use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes
}

fn script(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).expect("write script");
    let mut perms = fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod");
}

const LOG_LINE: &str =
    "dir=$(dirname \"$0\")\nprintf '%s\\n' \"$(basename \"$0\") $*\" >> \"$dir/invocations.log\"\n";

fn fixture(label: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!(
        "lumen-computer-test-{label}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("fixture.png"), png_bytes(2880, 1800)).expect("fixture png");
    Fixture { dir }
}

fn log(dir: &Path) -> String {
    fs::read_to_string(dir.join("invocations.log")).unwrap_or_default()
}

fn computer(os: TargetOs, dir: &Path) -> Computer {
    Computer::new(os).with_path(dir.as_os_str().to_os_string())
}

fn add_capture(dir: &Path) {
    // Copies the fixture PNG to the last *.png argument.
    script(
        dir,
        "screencapture",
        &format!(
            "{LOG_LINE}dir=$(dirname \"$0\")\nfor arg in \"$@\"; do\n  case \"$arg\" in *.png) cp \"$dir/fixture.png\" \"$arg\";; esac\ndone\n"
        ),
    );
}

fn add_osascript(dir: &Path) {
    script(
        dir,
        "osascript",
        &format!(
            "{LOG_LINE}case \"$*\" in\n  *'bounds of window of desktop'*) printf '0, 0, 1440, 900\\n';;\n  *'UI elements enabled'*) printf 'true\\n';;\nesac\n"
        ),
    );
}

fn add_cliclick(dir: &Path) {
    script(dir, "cliclick", LOG_LINE);
}

#[test]
fn mac_screenshot_uses_screencapture_and_retina_scale() {
    let fx = fixture("mac-shot");
    add_capture(&fx.dir);
    add_osascript(&fx.dir);
    let out = computer(TargetOs::MacOs, &fx.dir)
        .execute(&ComputerAction::Screenshot { region: None })
        .expect("screenshot");
    assert_eq!((out.width, out.height), (Some(2880), Some(1800)));
    assert_eq!(out.scale.scale_x, 2.0);
    assert_eq!(out.scale.scale_y, 2.0);
    assert!(out.png.is_some());
    let invocations = log(&fx.dir);
    assert!(invocations.contains("screencapture -x "), "{invocations}");
    assert!(
        invocations.contains("osascript -e tell application \"Finder\""),
        "{invocations}"
    );
    assert_eq!(out.used, vec!["screencapture", "osascript"]);
}

#[test]
fn kill_switch_blocks_actions_before_helpers_run() {
    let fx = fixture("kill");
    add_cliclick(&fx.dir);
    let kill = fx.dir.join("kill-sentinel");
    fs::write(&kill, b"1").expect("kill file");
    let pc = computer(TargetOs::MacOs, &fx.dir).with_kill_file(kill);
    let err = pc
        .execute(&ComputerAction::MouseMove { x: 1.0, y: 2.0 })
        .expect_err("blocked");
    assert!(err.contains("kill switch"), "{err}");
    assert!(log(&fx.dir).is_empty());
}

#[test]
fn permissions_report_and_deep_link() {
    let fx = fixture("perm");
    add_osascript(&fx.dir);
    script(
        &fx.dir,
        "open",
        &format!("{LOG_LINE}printf '%s\\n' \"$*\" > \"$(dirname \"$0\")/open-args.log\"\n"),
    );
    let pc = computer(TargetOs::MacOs, &fx.dir);
    let report = pc.check_permissions();
    assert_eq!(report.os, TargetOs::MacOs);
    assert_eq!(report.accessibility, Some(true));
    assert_eq!(
        report
            .helpers
            .iter()
            .map(|h| (h.name, h.found))
            .collect::<Vec<_>>(),
        vec![
            ("screencapture", false),
            ("osascript", true),
            ("cliclick", false)
        ]
    );
    assert_eq!(report.steps.len(), 2);
    pc.open_permission_settings("accessibility")
        .expect("open link");
    let args = fs::read_to_string(fx.dir.join("open-args.log")).expect("open args");
    assert!(args.contains("Privacy_Accessibility"), "{args}");
    assert!(pc.open_permission_settings("unknown").is_err());
}
