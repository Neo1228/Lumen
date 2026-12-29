//! Run against a real X server and Wayland compositor with `scripts/linux_computer_live.sh`.
#![allow(clippy::expect_used, reason = "test module uses direct assertions")]

use crate::{Button, Computer, ComputerAction, KeyChord, Modifiers, TargetOs, watch_kill_chord};

fn kill_file() -> std::path::PathBuf {
    let kill = std::env::temp_dir().join("lumen-live-kill");
    // Absent on a first run.
    let _ = std::fs::remove_file(&kill);
    kill
}

/// The test desktop has a plain red background.
fn assert_red_corner(image: &[u8]) {
    let decoder = png::Decoder::new(std::io::Cursor::new(image));
    let mut reader = decoder.read_info().expect("png");
    let mut pixels = vec![0; reader.output_buffer_size().expect("size")];
    reader.next_frame(&mut pixels).expect("frame");
    let corner = &pixels[pixels.len() - 3..];
    assert_eq!(corner, [255, 0, 0], "capture does not show the desktop");
}

#[test]
#[ignore = "drives a real Wayland compositor"]
fn live_wayland_desktop() {
    let computer = Computer::new(TargetOs::Linux);
    let shot = computer
        .execute(&ComputerAction::Screenshot {
            region: None,
            display: None,
        })
        .expect("screenshot");
    println!("{}", shot.text);
    assert_red_corner(&shot.image.expect("image"));
    computer
        .execute(&ComputerAction::Activate {
            app: "foot".to_owned(),
        })
        .expect("activate");
    computer
        .with_target(Some("foot".to_owned()))
        .execute(&ComputerAction::Type {
            text: "Lumen 한글 a+b(c)\n".to_owned(),
        })
        .expect("type");
}

#[test]
#[ignore = "drives a real X display"]
fn live_x11_desktop() {
    let computer = Computer::new(TargetOs::Linux);
    let shot = computer
        .execute(&ComputerAction::Screenshot {
            region: None,
            display: None,
        })
        .expect("screenshot");
    println!("{}", shot.text);
    assert_red_corner(&shot.image.expect("image"));
    computer
        .execute(&ComputerAction::Activate {
            app: "xterm".to_owned(),
        })
        .expect("activate");
    let computer = computer.with_target(Some("xterm".to_owned()));
    let run = |action| {
        computer.execute(&action).expect("action");
    };
    run(ComputerAction::Type {
        text: "Lumen 한글 a+b(c)\n".to_owned(),
    });
    run(ComputerAction::Key {
        chord: KeyChord::parse("ctrl+d").expect("chord"),
    });
    run(ComputerAction::Click {
        x: 321.0,
        y: 234.0,
        button: Button::Left,
        count: 1,
        modifiers: Modifiers::NONE,
    });
}

#[test]
#[ignore = "drives a real X display"]
fn live_x11_hotkey() {
    let kill = kill_file();
    watch_kill_chord("cmd+shift+.", &kill).expect("hotkey");
    let pressed = lumen_common::proc::command("xdotool")
        .args(["key", "ctrl+shift+period"])
        .status()
        .expect("xdotool");
    assert!(pressed.success());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(kill.exists(), "the chord did not engage the kill switch");
}
