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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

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

fn assert_near(got: (f64, f64), want: (f64, f64)) {
    assert!(
        (got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6,
        "{got:?} != {want:?}"
    );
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

/// `lsappinfo` reports `front` as frontmost; `open` only logs.
fn add_front_app(dir: &Path, front: &str) {
    script(
        dir,
        "lsappinfo",
        &format!(
            "case \"$1\" in\n  front) echo ASN:0x0-0x1: ;;\n  *) printf '\"{front}\" ASN:0x0-0x1:\\n    bundleID=\"test.app\"\\n' ;;\nesac\n"
        ),
    );
    script(dir, "open", LOG_LINE);
}

#[test]
fn mac_screenshot_uses_screencapture_and_retina_scale() {
    let fx = fixture("mac-shot");
    add_capture(&fx.dir);
    add_osascript(&fx.dir);
    let out = computer(TargetOs::MacOs, &fx.dir)
        .execute(&ComputerAction::Screenshot {
            region: None,
            display: None,
        })
        .expect("screenshot");
    assert_eq!((out.width, out.height), (Some(2880), Some(1800)));
    // Without `sips` the image stays at pixel size and pixels map back to points.
    assert_eq!(out.mapping.point(2880.0, 1800.0), (1440.0, 900.0));
    assert!(out.image.is_some());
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
    add_front_app(&fx.dir, "Notes");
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
            ("sips", false),
            ("lsappinfo", false),
            ("open", true)
        ]
    );
    assert_eq!(report.steps.len(), 2);
    pc.open_permission_settings("accessibility")
        .expect("open link");
    let args = fs::read_to_string(fx.dir.join("open-args.log")).expect("open args");
    assert!(args.contains("Privacy_Accessibility"), "{args}");
    assert!(pc.open_permission_settings("unknown").is_err());
}

#[test]
fn mac_screenshot_is_downscaled_and_region_coordinates_map_back() {
    let fx = fixture("sips");
    add_capture(&fx.dir);
    add_osascript(&fx.dir);
    script(
        &fx.dir,
        "sips",
        "for arg in \"$@\"; do out=\"$arg\"; done\nprintf jpeg > \"$out\"\n",
    );
    let pc = computer(TargetOs::MacOs, &fx.dir);
    let full = pc
        .execute(&ComputerAction::Screenshot {
            region: None,
            display: None,
        })
        .expect("screenshot");
    assert_eq!((full.width, full.height), (Some(1389), Some(868)));
    assert_eq!(full.mime, "image/jpeg");
    assert_near(full.mapping.point(1389.0, 868.0), (1440.0, 900.0));

    let region = Region {
        x: 100.0,
        y: 50.0,
        width: 480.0,
        height: 300.0,
    };
    let zoom = pc
        .execute(&ComputerAction::Screenshot {
            region: Some(region),
            display: None,
        })
        .expect("region");
    assert_eq!((zoom.width, zoom.height), (Some(1389), Some(868)));
    let middle = zoom.mapping.point(694.5, 434.0);
    assert_near(middle, (340.0, 200.0));
}

#[test]
fn mac_input_needs_the_target_app_in_front() {
    let fx = fixture("target");
    add_front_app(&fx.dir, "Notes");
    let pc = computer(TargetOs::MacOs, &fx.dir).with_timeout(Duration::from_millis(400));
    let action = ComputerAction::Type {
        text: "hi".to_owned(),
    };
    let err = pc.execute(&action).expect_err("no target");
    assert!(err.contains("computer_activate"), "{err}");
    let err = pc
        .clone()
        .with_target(Some("Mail".to_owned()))
        .execute(&action)
        .expect_err("other app in front");
    assert!(err.contains("Notes is frontmost"), "{err}");
    assert!(log(&fx.dir).contains("open -a Mail"));
    // With the target in front the guard passes; a test PATH still never posts real events.
    let err = pc
        .with_target(Some("notes".to_owned()))
        .execute(&action)
        .expect_err("native input off");
    assert!(err.contains("native input is disabled"), "{err}");
}

#[test]
fn hung_helpers_time_out_and_cancel_stops_them() {
    let fx = fixture("hang");
    script(&fx.dir, "screencapture", "exec /bin/sleep 30\n");
    let shot = ComputerAction::Screenshot {
        region: None,
        display: None,
    };
    let pc = computer(TargetOs::MacOs, &fx.dir);
    let started = Instant::now();
    let err = pc
        .clone()
        .with_timeout(Duration::from_millis(100))
        .execute(&shot)
        .expect_err("timeout");
    assert!(err.contains("timed out"), "{err}");
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        flag.store(true, Ordering::Relaxed);
    });
    let err = pc.with_cancel(cancel).execute(&shot).expect_err("cancel");
    assert!(err.contains("cancelled"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(5));
    setter.join().expect("join");
}

#[test]
fn only_us_positioned_layouts_use_key_codes() {
    assert!(backend::is_qwerty("com.apple.keylayout.2SetHangul"));
    assert!(backend::is_qwerty("com.apple.keylayout.ABC"));
    assert!(!backend::is_qwerty("com.apple.keylayout.Dvorak"));
    assert!(!backend::is_qwerty("com.apple.keylayout.French"));
}

#[test]
fn front_app_matches_its_file_name_in_any_system_language() {
    let fx = fixture("localized");
    script(
        &fx.dir,
        "lsappinfo",
        "case \"$1\" in\n  front) echo ASN:0x0-0x1: ;;\n  *) printf '\"메모\" ASN:0x0-0x1:\\n    bundle path=\"/System/Applications/Notes.app\"\\n' ;;\nesac\n",
    );
    script(&fx.dir, "open", LOG_LINE);
    let err = computer(TargetOs::MacOs, &fx.dir)
        .with_target(Some("Notes".to_owned()))
        .execute(&ComputerAction::Type {
            text: "hi".to_owned(),
        })
        .expect_err("test PATH never posts");
    assert!(err.contains("native input is disabled"), "{err}");
}
