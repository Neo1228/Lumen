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
fn mac_screenshot_region_passes_bounds_flag() {
    let fx = fixture("mac-region");
    add_capture(&fx.dir);
    add_osascript(&fx.dir);
    let region = Region {
        x: 10.0,
        y: 20.0,
        width: 300.0,
        height: 200.0,
    };
    computer(TargetOs::MacOs, &fx.dir)
        .execute(&ComputerAction::Screenshot {
            region: Some(region),
        })
        .expect("region screenshot");
    let invocations = log(&fx.dir);
    assert!(
        invocations.contains("screencapture -x -R 10,20,300,200 "),
        "{invocations}"
    );
}

#[test]
fn mac_input_prefers_cliclick() {
    let fx = fixture("mac-cliclick");
    add_cliclick(&fx.dir);
    let pc = computer(TargetOs::MacOs, &fx.dir);
    pc.execute(&ComputerAction::MouseMove { x: 10.4, y: 20.6 })
        .expect("move");
    pc.execute(&ComputerAction::Click {
        x: 50.0,
        y: 60.0,
        button: Button::Left,
        count: 1,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::NONE
        },
    })
    .expect("click");
    pc.execute(&ComputerAction::Click {
        x: 70.0,
        y: 80.0,
        button: Button::Left,
        count: 2,
        modifiers: Modifiers::NONE,
    })
    .expect("double click");
    pc.execute(&ComputerAction::Drag {
        from_x: 1.0,
        from_y: 2.0,
        to_x: 30.0,
        to_y: 40.0,
        button: Button::Left,
        modifiers: Modifiers::NONE,
    })
    .expect("drag");
    pc.execute(&ComputerAction::Type {
        text: "hello world".to_owned(),
    })
    .expect("type");
    let invocations = log(&fx.dir);
    assert!(invocations.contains("cliclick m:10,21"), "{invocations}");
    assert!(
        invocations.contains("cliclick kd:shift c:50,60 ku:shift"),
        "{invocations}"
    );
    assert!(invocations.contains("cliclick dc:70,80"), "{invocations}");
    assert!(
        invocations.contains("cliclick dd:1,2 dm:30,40 du:30,40"),
        "{invocations}"
    );
    assert!(
        invocations.contains("cliclick t:hello world"),
        "{invocations}"
    );
}

#[test]
fn mac_input_falls_back_to_osascript_and_refuses_unsupported() {
    let fx = fixture("mac-osa");
    add_osascript(&fx.dir);
    let pc = computer(TargetOs::MacOs, &fx.dir);
    // Plain left click works through System Events.
    pc.execute(&ComputerAction::Click {
        x: 12.0,
        y: 34.0,
        button: Button::Left,
        count: 1,
        modifiers: Modifiers::NONE,
    })
    .expect("click");
    pc.execute(&ComputerAction::Type {
        text: "abc".to_owned(),
    })
    .expect("type");
    pc.execute(&ComputerAction::Key {
        chord: KeyChord::parse("return").unwrap(),
    })
    .expect("key");
    let invocations = log(&fx.dir);
    assert!(
        invocations
            .contains("osascript -e tell application \"System Events\" to click at {12, 34}"),
        "{invocations}"
    );
    assert!(
        invocations.contains("osascript -e on run argv"),
        "{invocations}"
    );
    assert!(invocations.contains("key code 36"), "{invocations}");
    // Right click and pointer move need cliclick.
    assert!(
        pc.execute(&ComputerAction::Click {
            x: 1.0,
            y: 1.0,
            button: Button::Right,
            count: 1,
            modifiers: Modifiers::NONE,
        })
        .is_err()
    );
    assert!(
        pc.execute(&ComputerAction::MouseMove { x: 1.0, y: 1.0 })
            .is_err()
    );
    assert!(
        pc.execute(&ComputerAction::Key {
            chord: KeyChord::parse("cmd+shift+q").unwrap()
        })
        .is_err()
    );
}

#[test]
fn linux_x11_uses_import_and_xdotool() {
    let fx = fixture("linux-x11");
    script(
        &fx.dir,
        "import",
        &format!(
            "{LOG_LINE}dir=$(dirname \"$0\")\nfor arg in \"$@\"; do\n  case \"$arg\" in *.png) cp \"$dir/fixture.png\" \"$arg\";; esac\ndone\n"
        ),
    );
    script(
        &fx.dir,
        "xdotool",
        &format!("{LOG_LINE}if [ \"$1\" = getdisplaygeometry ]; then printf '1440 900\\n'; fi\n"),
    );
    let pc = computer(TargetOs::Linux, &fx.dir);
    let shot = pc
        .execute(&ComputerAction::Screenshot { region: None })
        .expect("screenshot");
    assert_eq!(shot.width, Some(2880));
    assert_eq!(shot.scale.scale_x, 2.0);
    pc.execute(&ComputerAction::MouseMove { x: 5.0, y: 6.0 })
        .expect("move");
    pc.execute(&ComputerAction::Click {
        x: 5.0,
        y: 6.0,
        button: Button::Right,
        count: 2,
        modifiers: Modifiers {
            control: true,
            ..Modifiers::NONE
        },
    })
    .expect("click");
    pc.execute(&ComputerAction::Drag {
        from_x: 1.0,
        from_y: 2.0,
        to_x: 3.0,
        to_y: 4.0,
        button: Button::Left,
        modifiers: Modifiers::NONE,
    })
    .expect("drag");
    pc.execute(&ComputerAction::Type {
        text: "ls -la".to_owned(),
    })
    .expect("type");
    pc.execute(&ComputerAction::Key {
        chord: KeyChord::parse("ctrl+shift+t").unwrap(),
    })
    .expect("key");
    pc.execute(&ComputerAction::Scroll {
        x: 10.0,
        y: 20.0,
        delta_x: 0,
        delta_y: 3,
    })
    .expect("scroll");
    let invocations = log(&fx.dir);
    assert!(
        invocations.contains("import -window root "),
        "{invocations}"
    );
    assert!(
        invocations.contains("xdotool mousemove --sync 5 6"),
        "{invocations}"
    );
    assert!(
        invocations
            .contains("xdotool keydown ctrl mousemove --sync 5 6 click --repeat 2 3 keyup ctrl"),
        "{invocations}"
    );
    assert!(
        invocations
            .contains("xdotool mousemove --sync 1 2 mousedown 1 mousemove --sync 3 4 mouseup 1"),
        "{invocations}"
    );
    assert!(
        invocations.contains("xdotool type --delay 1 -- ls -la"),
        "{invocations}"
    );
    assert!(
        invocations.contains("xdotool key --clearmodifiers ctrl+shift+t"),
        "{invocations}"
    );
    assert!(
        invocations.contains("xdotool mousemove --sync 10 20 click --repeat 3 5"),
        "{invocations}"
    );
}

#[test]
fn linux_wayland_uses_grim_and_ydotool() {
    let fx = fixture("linux-wayland");
    script(
        &fx.dir,
        "grim",
        &format!(
            "{LOG_LINE}dir=$(dirname \"$0\")\nfor arg in \"$@\"; do\n  case \"$arg\" in *.png) cp \"$dir/fixture.png\" \"$arg\";; esac\ndone\n"
        ),
    );
    script(&fx.dir, "ydotool", LOG_LINE);
    let pc = computer(TargetOs::Linux, &fx.dir);
    pc.execute(&ComputerAction::Screenshot { region: None })
        .expect("screenshot");
    pc.execute(&ComputerAction::MouseMove { x: 8.0, y: 9.0 })
        .expect("move");
    pc.execute(&ComputerAction::Click {
        x: 8.0,
        y: 9.0,
        button: Button::Left,
        count: 1,
        modifiers: Modifiers::NONE,
    })
    .expect("click");
    pc.execute(&ComputerAction::Type {
        text: "hi".to_owned(),
    })
    .expect("type");
    assert!(
        pc.execute(&ComputerAction::Key {
            chord: KeyChord::parse("ctrl+c").unwrap()
        })
        .is_err()
    );
    let invocations = log(&fx.dir);
    assert!(invocations.contains("grim "), "{invocations}");
    assert!(
        invocations.contains("ydotool mousemove --absolute 8 9"),
        "{invocations}"
    );
    assert!(invocations.contains("ydotool click 0x40"), "{invocations}");
    assert!(invocations.contains("ydotool type hi"), "{invocations}");
}

#[test]
fn windows_uses_powershell_sendkeys_and_input() {
    let fx = fixture("windows");
    script(
        &fx.dir,
        "powershell",
        &format!(
            "{LOG_LINE}script=\"$LUMEN_PS_SCRIPT\"\nprintf 'env-text:%s\\n' \"$LUMEN_COMPUTER_TEXT\" >> \"$(dirname \"$0\")/invocations.log\"\nfor arg in \"$@\"; do\n  case \"$arg\" in *'PrimaryScreen'*) cp \"$(dirname \"$0\")/fixture.png\" \"$LUMEN_COMPUTER_TARGET\";; esac\ndone\n"
        ),
    );
    let pc = computer(TargetOs::Windows, &fx.dir);
    let shot = pc
        .execute(&ComputerAction::Screenshot { region: None })
        .expect("screenshot");
    assert_eq!(shot.width, Some(2880));
    pc.execute(&ComputerAction::Type {
        text: "secret".to_owned(),
    })
    .expect("type");
    pc.execute(&ComputerAction::Key {
        chord: KeyChord::parse("ctrl+shift+t").unwrap(),
    })
    .expect("key");
    pc.execute(&ComputerAction::Click {
        x: 100.0,
        y: 200.0,
        button: Button::Left,
        count: 2,
        modifiers: Modifiers::NONE,
    })
    .expect("click");
    pc.execute(&ComputerAction::Scroll {
        x: 100.0,
        y: 200.0,
        delta_x: 0,
        delta_y: -2,
    })
    .expect("scroll");
    let invocations = log(&fx.dir);
    assert!(
        invocations.contains("powershell -NoProfile -NonInteractive -Command"),
        "{invocations}"
    );
    assert!(invocations.contains("env-text:secret"), "{invocations}");
    assert!(invocations.contains("env-text:^+t"), "{invocations}");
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
