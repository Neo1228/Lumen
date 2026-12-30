//! Emulator control against scripted `adb` and `simctl` output.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_common::testutil::TestDir;

use super::android::{self, SdkEnv};
use super::ios;
use super::model::{Backend, DeviceState, GesturePhase, GesturePoint, Issue, PermissionOp};
use super::service::{Emulators, Target};
use super::settings::{EmulatorSettings, OpeningMode};
use super::{RunOutput, Runner};

/// Answers each call from the first rule whose text is contained in `program arg arg …`.
#[derive(Debug, Default)]
struct Script {
    rules: Vec<(String, RunOutput)>,
    calls: Mutex<Vec<String>>,
    detached: Mutex<Vec<String>>,
}

impl Script {
    fn on(mut self, needle: &str, stdout: &str) -> Self {
        self.rules.push((
            needle.to_owned(),
            RunOutput {
                code: Some(0),
                stdout: stdout.to_owned(),
                ..RunOutput::default()
            },
        ));
        self
    }

    fn fail(mut self, needle: &str, stderr: &str) -> Self {
        self.rules.push((
            needle.to_owned(),
            RunOutput {
                code: Some(1),
                stderr: stderr.to_owned(),
                ..RunOutput::default()
            },
        ));
        self
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

impl Runner for Script {
    fn run(&self, program: &str, args: &[String], _timeout: Duration) -> io::Result<RunOutput> {
        let line = format!("{program} {}", args.join(" "));
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(line.clone());
        }
        for (needle, out) in &self.rules {
            if line.contains(needle.as_str()) {
                return Ok(out.clone());
            }
        }
        Ok(RunOutput {
            code: Some(1),
            stderr: format!("unscripted: {line}"),
            ..RunOutput::default()
        })
    }

    fn spawn_detached(&self, program: &str, args: &[String]) -> io::Result<()> {
        if let Ok(mut detached) = self.detached.lock() {
            detached.push(format!("{program} {}", args.join(" ")));
        }
        Ok(())
    }
}

const SIMCTL: &str = r#"{"devices":{
  "com.apple.CoreSimulator.SimRuntime.iOS-17-2":[
    {"udid":"AAAAAAAA-1111-2222-3333-444444444444","name":"iPhone 15","state":"Shutdown","isAvailable":true},
    {"udid":"BBBBBBBB-1111-2222-3333-444444444444","name":"iPad Air","state":"Booted","isAvailable":true}],
  "com.apple.CoreSimulator.SimRuntime.watchOS-10-0":[
    {"udid":"CCCCCCCC-1111-2222-3333-444444444444","name":"Watch","state":"Shutdown","isAvailable":true}]}}"#;

const ADB: &str = "List of devices attached\nemulator-5554          device product:sdk model:sdk_gphone64 device:emu64a transport_id:1\nR58M123ABC             unauthorized usb:1-1\n";

fn service(script: Script, dir: &Path, settings: EmulatorSettings) -> (Emulators, Arc<Script>) {
    let script = Arc::new(script);
    let runner: Arc<dyn Runner> = script.clone();
    (Emulators::for_tests(runner, dir, settings), script)
}

fn full_script() -> Script {
    Script::default()
        .on("simctl list devices", SIMCTL)
        .on("devices -l", ADB)
        .on("emu avd name", "Pixel_8\nOK\n")
        .on("-list-avds", "Pixel_8\nTablet_API_34\n")
        .on("wm size", "Physical size: 1080x2400\n")
}

fn target(device: Option<&str>) -> Target<'_> {
    Target {
        device,
        worktree: "wt",
    }
}

#[test]
fn adb_listing_keeps_states_and_models() {
    let devices = android::parse_adb_devices(ADB);
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].serial, "emulator-5554");
    assert_eq!(devices[0].state, "device");
    assert_eq!(devices[0].model.as_deref(), Some("sdk_gphone64"));
    assert!(devices[0].is_emulator());
    assert_eq!(devices[1].state, "unauthorized");
    let perms = android::parse_adb_devices("abc no permissions usb:1\n");
    assert_eq!(perms[0].state, "no permissions");
    assert_eq!(
        android::parse_avd_list("INFO    | note\nPixel_8\nNo AVD found\n\nPixelWARNINGTest\n"),
        vec!["Pixel_8", "PixelWARNINGTest"]
    );
    assert_eq!(
        android::parse_wm_size("Physical size: 1080x2400\nOverride size: 720x1600\n"),
        Some((720, 1600))
    );
}

#[test]
fn input_helpers_match_adb_rules() {
    assert_eq!(android::to_pixel(0.5, 1080), 540);
    assert_eq!(android::to_pixel(1.0, 1080), 1079);
    assert_eq!(android::to_pixel(0.0, 1080), 0);
    assert_eq!(android::button_keycode("home").ok(), Some(3));
    assert_eq!(android::button_keycode("overview").ok(), Some(187));
    assert!(android::button_keycode("nope").is_err());
    assert_eq!(android::rotation_of("landscape_left"), 1);
    assert_eq!(android::rotation_of("anything"), 0);
    assert_eq!(
        android::text_chunks("hello world").ok(),
        Some(vec!["hello%sworld".to_owned()])
    );
    // A typed "%s" must not become a space: split it across two calls.
    assert_eq!(
        android::text_chunks("a%sb").ok(),
        Some(vec!["a%".to_owned(), "sb".to_owned()])
    );
    assert_eq!(
        android::text_chunks("héllo").err().map(|e| e.code),
        Some("emulator_unsupported")
    );
    assert!(android::text_chunks("a\nb").is_err());
    assert_eq!(lumen_common::proc::shell_quote("it's"), "'it'\\''s'");
    assert!(android::valid_identifier("com.example.app"));
    assert!(!android::valid_identifier("a b;rm"));
}

#[test]
fn simctl_listing_keeps_ios_and_sorts() {
    let devices = ios::parse_devices(SIMCTL).expect("parse");
    assert_eq!(devices.len(), 2, "watchOS is skipped");
    assert_eq!(devices[0].name, "iPad Air");
    assert_eq!(devices[0].state, DeviceState::Booted);
    assert_eq!(devices[1].detail, "iOS 17.2");
    assert_eq!(
        ios::split_words(r#"openurl "https://a b" 'x y'"#).expect("words"),
        vec!["openurl", "https://a b", "x y"]
    );
    let args = ios::exec_args("U", &["openurl".to_owned(), "https://x".to_owned()]).expect("args");
    assert_eq!(args, vec!["simctl", "openurl", "U", "https://x"]);
    assert_eq!(
        ios::exec_args("U", &["erase".to_owned()])
            .err()
            .map(|e| e.code),
        Some("emulator_unsupported")
    );
}

#[test]
fn sdk_discovery_prefers_a_full_sdk() {
    let exists = |path: &Path| {
        // By components: joined paths carry `\` on Windows.
        path.ends_with("a/platform-tools/adb")
            || path.ends_with("b/platform-tools/adb")
            || path.ends_with("b/emulator/emulator")
    };
    let var = |name: &str| match name {
        "ANDROID_HOME" => Some("/a".to_owned()),
        "ANDROID_SDK_ROOT" => Some("/b".to_owned()),
        _ => None,
    };
    let none = |_: &str| None;
    let env = SdkEnv {
        var: &var,
        home: Path::new("/home/u"),
        os: "linux",
        exists: &exists,
        on_path: &none,
    };
    let sdk = android::discover_sdk(&env).expect("sdk");
    assert_eq!(sdk.root, Some(PathBuf::from("/b")));
    assert!(sdk.emulator.is_some());
    let only_path = |name: &str| (name == "adb").then(|| PathBuf::from("/usr/bin/adb"));
    let nothing = |_: &Path| false;
    let no_var = |_: &str| None;
    let env = SdkEnv {
        var: &no_var,
        home: Path::new("/home/u"),
        os: "linux",
        exists: &nothing,
        on_path: &only_path,
    };
    let sdk = android::discover_sdk(&env).expect("path adb");
    assert_eq!(sdk.adb, "/usr/bin/adb");
    assert!(sdk.root.is_none() && sdk.emulator.is_none());
    let env = SdkEnv {
        var: &no_var,
        home: Path::new("/home/u"),
        os: "macos",
        exists: &nothing,
        on_path: &|_: &str| None,
    };
    assert!(android::discover_sdk(&env).is_none());
}

#[test]
fn disabled_emulator_starts_no_tool() {
    let dir = TestDir::new("emu-disabled");
    let settings = EmulatorSettings {
        enabled: false,
        ..EmulatorSettings::default()
    };
    let (emu, script) = service(full_script(), &dir, settings);
    assert_eq!(
        emu.devices().err().map(|e| e.code),
        Some("emulator_disabled")
    );
    assert_eq!(
        emu.attach(None, "wt", false).err().map(|e| e.code),
        Some("emulator_disabled")
    );
    assert_eq!(
        emu.tap(&target(None), 0.5, 0.5).err().map(|e| e.code),
        Some("emulator_disabled")
    );
    let availability = emu.availability();
    assert_eq!(availability.issue, Some(Issue::Disabled));
    assert!(script.calls().is_empty(), "{:?}", script.calls());
}

#[test]
fn devices_merge_both_toolchains() {
    let dir = TestDir::new("emu-devices");
    let (emu, _) = service(full_script(), &dir, EmulatorSettings::default());
    let devices = emu.devices().expect("devices");
    let names: Vec<(&str, Backend, DeviceState)> = devices
        .iter()
        .map(|d| (d.name.as_str(), d.backend, d.state))
        .collect();
    assert!(names.contains(&("iPad Air", Backend::Ios, DeviceState::Booted)));
    assert!(names.contains(&("iPhone 15", Backend::Ios, DeviceState::Shutdown)));
    assert!(names.contains(&("Pixel_8", Backend::Android, DeviceState::Booted)));
    // The running AVD is not listed a second time as a stopped one.
    assert!(names.contains(&("Tablet_API_34", Backend::Android, DeviceState::Shutdown)));
    assert_eq!(names.iter().filter(|(n, ..)| *n == "Pixel_8").count(), 1);
    let availability = emu.availability();
    assert!(availability.available);
    assert_eq!(availability.issue, None);
}

#[test]
fn availability_names_the_first_problem() {
    let dir = TestDir::new("emu-issue");
    let broken = Script::default()
        .fail(
            "simctl list",
            "xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH",
        )
        .on("devices -l", "List of devices attached\n");
    let (emu, _) = service(broken, &dir, EmulatorSettings::default());
    let availability = emu.availability();
    assert!(!availability.available);
    assert_eq!(availability.issue, Some(Issue::SimctlUnavailable));
    assert!(availability.detail.contains("simctl"));
}

#[test]
fn attach_android_records_the_session_and_tap_uses_the_screen_size() {
    let dir = TestDir::new("emu-attach");
    let (emu, script) = service(
        full_script().on("input tap", ""),
        &dir,
        EmulatorSettings::default(),
    );
    let session = emu.attach(Some("Pixel_8"), "wt", false).expect("attach");
    assert_eq!(session.device, "emulator-5554");
    assert_eq!(session.backend, Backend::Android);
    emu.tap(&target(None), 0.5, 0.25).expect("tap");
    assert!(
        script
            .calls()
            .iter()
            .any(|c| c.ends_with("-s emulator-5554 shell input tap 540 600")),
        "{:?}",
        script.calls()
    );
    assert_eq!(emu.sessions(Some("wt")).len(), 1);
    assert_eq!(emu.sessions(Some("other")).len(), 0);
    assert_eq!(
        emu.tap(&target(None), 1.5, 0.0).err().map(|e| e.code),
        Some("emulator_error")
    );
    let removed = emu.kill(&target(None)).expect("kill");
    assert_eq!(removed.device, "emulator-5554");
    assert!(emu.sessions(None).is_empty());
}

#[test]
fn no_session_means_no_active_emulator() {
    let dir = TestDir::new("emu-noactive");
    let (emu, _) = service(full_script(), &dir, EmulatorSettings::default());
    assert_eq!(
        emu.tap(&target(None), 0.5, 0.5).err().map(|e| e.code),
        Some("emulator_no_active")
    );
    assert_eq!(
        emu.tap(&target(Some("Tablet_API_34")), 0.5, 0.5)
            .err()
            .map(|e| e.code),
        Some("emulator_device_not_found"),
        "a stopped AVD is not a target"
    );
}

#[test]
fn attach_ios_boots_with_bootstatus_and_refuses_input() {
    let dir = TestDir::new("emu-ios");
    let script = full_script().on("bootstatus AAAAAAAA", "Device already booted.\n");
    let (emu, script) = service(script, &dir, EmulatorSettings::default());
    let session = emu.attach(Some("iPhone 15"), "wt", false).expect("attach");
    assert_eq!(session.backend, Backend::Ios);
    assert!(
        script
            .calls()
            .iter()
            .any(|c| c.contains("simctl bootstatus AAAAAAAA-1111-2222-3333-444444444444 -b"))
    );
    // The scripted listing still reports it Shutdown, so resolve finds no running device; use the booted iPad.
    let ipad = emu
        .attach(Some("iPad Air"), "wt2", false)
        .expect("attach ipad");
    assert_eq!(ipad.device, "BBBBBBBB-1111-2222-3333-444444444444");
    for result in [
        emu.tap(
            &Target {
                device: None,
                worktree: "wt2",
            },
            0.5,
            0.5,
        ),
        emu.type_text(
            &Target {
                device: None,
                worktree: "wt2",
            },
            "hi",
        ),
        emu.button(
            &Target {
                device: None,
                worktree: "wt2",
            },
            "home",
        ),
        emu.rotate(
            &Target {
                device: None,
                worktree: "wt2",
            },
            "portrait",
        ),
    ] {
        let err = result.expect_err("ios input is unsupported");
        assert_eq!(err.code, "emulator_unsupported");
        assert!(err.message.contains("simctl"), "{}", err.message);
    }
}

#[test]
fn ios_install_launch_permissions_and_shutdown_use_simctl() {
    let dir = TestDir::new("emu-ios-apps");
    let app = dir.join("My.app");
    std::fs::create_dir_all(&app).expect("app dir");
    let script = full_script()
        .on("simctl install", "")
        .on("simctl launch", "com.x: 1\n")
        .on("simctl privacy", "")
        .on("simctl openurl", "")
        .on("simctl shutdown", "");
    let (emu, script) = service(script, &dir, EmulatorSettings::default());
    emu.attach(Some("iPad Air"), "wt", false).expect("attach");
    let t = target(None);
    emu.install(&t, &app.to_string_lossy(), false)
        .expect("install");
    emu.launch(&t, "com.x", None).expect("launch");
    emu.permissions(&t, PermissionOp::Grant, Some("com.x"), Some("photos"))
        .expect("grant");
    emu.permissions(&t, PermissionOp::Reset, None, None)
        .expect("reset");
    assert_eq!(
        emu.permissions(&t, PermissionOp::Grant, Some("com.x"), Some("bogus"))
            .err()
            .map(|e| e.code),
        Some("emulator_error")
    );
    assert_eq!(
        emu.exec(&t, "openurl https://example.org").expect("exec"),
        ""
    );
    assert!(emu.exec(&t, "erase").is_err());
    emu.shutdown(&t).expect("shutdown");
    let calls = script.calls();
    for want in [
        "simctl install BBBBBBBB-1111-2222-3333-444444444444",
        "simctl launch BBBBBBBB-1111-2222-3333-444444444444 com.x",
        "simctl privacy BBBBBBBB-1111-2222-3333-444444444444 grant photos com.x",
        "simctl privacy BBBBBBBB-1111-2222-3333-444444444444 reset all",
        "simctl shutdown BBBBBBBB-1111-2222-3333-444444444444",
    ] {
        assert!(
            calls.iter().any(|c| c.contains(want)),
            "{want} in {calls:?}"
        );
    }
    assert!(
        emu.sessions(None).is_empty(),
        "shutdown forgets the session"
    );
}

#[test]
fn android_apps_input_and_inspection() {
    let dir = TestDir::new("emu-android-ops");
    let apk = dir.join("app.apk");
    std::fs::write(&apk, b"apk").expect("apk");
    let script = full_script()
        .on("input text", "")
        .on("input keyevent", "")
        .on("input swipe", "")
        .on("settings put", "")
        .on("install", "Performing Streamed Install\nSuccess\n")
        .on("query-activities", "1 activities found:\ncom.x/.Main\n")
        .on("am start", "Starting: Intent\n")
        .on("pm grant", "")
        .on("pm revoke", "")
        .on("pm reset-permissions", "")
        .on("uiautomator dump", "UI hierarchy dumped to: /sdcard/window_dump.xml\n")
        .on(
            "cat /sdcard/window_dump.xml",
            r#"<?xml version='1.0'?><hierarchy rotation="0"><node class="android.widget.FrameLayout" text="" bounds="[0,0][1080,2400]"><node class="android.widget.Button" text="Say &quot;hi&quot;" clickable="true" bounds="[108,240][540,480]" /></node></hierarchy>"#,
        )
        .on("logcat", "01-02 03:04:05.678  123  456 I ActivityManager: Start proc: a:b\nplain line\n")
        .on("shell echo ok", "ok\n");
    let (emu, script) = service(script, &dir, EmulatorSettings::default());
    emu.attach(Some("Pixel_8"), "wt", false).expect("attach");
    let t = target(None);
    emu.type_text(&t, "a b").expect("type");
    emu.button(&t, "back").expect("button");
    emu.rotate(&t, "landscape_left").expect("rotate");
    let points = [
        GesturePoint {
            phase: GesturePhase::Begin,
            x: 0.5,
            y: 0.8,
        },
        GesturePoint {
            phase: GesturePhase::Move,
            x: 0.5,
            y: 0.4,
        },
        GesturePoint {
            phase: GesturePhase::End,
            x: 0.5,
            y: 0.2,
        },
    ];
    emu.gesture(&t, &points).expect("gesture");
    assert!(emu.gesture(&t, &points[..1]).is_err());
    emu.install(&t, &apk.to_string_lossy(), true)
        .expect("install");
    emu.launch(&t, "com.x", None).expect("launch");
    emu.permissions(
        &t,
        PermissionOp::Grant,
        Some("com.x"),
        Some("android.permission.CAMERA"),
    )
    .expect("grant");
    emu.permissions(&t, PermissionOp::Reset, None, None)
        .expect("reset");
    assert!(
        emu.permissions(&t, PermissionOp::Revoke, Some("com.x"), None)
            .is_err()
    );
    assert_eq!(emu.exec(&t, "echo ok").expect("exec"), "ok\n");
    let tree = emu.ax(&t).expect("ax");
    let button = &tree["children"][0]["children"][0];
    assert_eq!(button["text"], "Say \"hi\"");
    assert_eq!(button["clickable"], true);
    assert_eq!(button["frame"]["x"], 0.1);
    assert_eq!(button["frame"]["width"], 0.4);
    let log = emu.logcat(&t, Some(50)).expect("logcat");
    assert_eq!(log[0]["tag"], "ActivityManager");
    assert_eq!(log[0]["level"], "I");
    assert_eq!(log[1]["message"], "plain line");
    let calls = script.calls();
    for want in [
        "-s emulator-5554 shell input text 'a%sb'",
        "shell input keyevent 4",
        "shell settings put system user_rotation 1",
        "shell input swipe 540 1920 540 480 300",
        "-s emulator-5554 install -r ",
        "shell pm grant com.x android.permission.CAMERA",
        "logcat -d -v threadtime -t 50",
    ] {
        assert!(
            calls.iter().any(|c| c.contains(want)),
            "{want} in {calls:?}"
        );
    }
    assert!(
        calls
            .iter()
            .any(|c| c.contains("am start -a android.intent.action.MAIN"))
    );
}

#[test]
fn stopped_avd_is_started_and_awaited() {
    let dir = TestDir::new("emu-avd-boot");
    // The first listing has no emulator; later ones show the new one.
    #[derive(Debug)]
    struct Boot {
        listings: Mutex<u32>,
        spawned: Mutex<Vec<String>>,
    }
    impl Runner for Boot {
        fn run(&self, program: &str, args: &[String], _t: Duration) -> io::Result<RunOutput> {
            let line = format!("{program} {}", args.join(" "));
            let ok = |stdout: &str| {
                Ok(RunOutput {
                    code: Some(0),
                    stdout: stdout.to_owned(),
                    ..RunOutput::default()
                })
            };
            if line.contains("simctl") {
                return ok("{}");
            }
            if line.ends_with("devices -l") {
                let mut n = self.listings.lock().map_err(|_| io::Error::other("lock"))?;
                *n += 1;
                // 1: devices(), 2: before launch, 3: first poll (not yet), 4+: up.
                return if *n >= 4 {
                    ok("List of devices attached\nemulator-5556 device model:x\n")
                } else {
                    ok("List of devices attached\n")
                };
            }
            if line.contains("emu avd name") {
                return ok("Tablet_API_34\nOK\n");
            }
            if line.contains("-list-avds") {
                return ok("Tablet_API_34\n");
            }
            if line.contains("sys.boot_completed") {
                return ok("1\n");
            }
            Ok(RunOutput {
                code: Some(1),
                ..RunOutput::default()
            })
        }

        fn spawn_detached(&self, program: &str, args: &[String]) -> io::Result<()> {
            self.spawned
                .lock()
                .map_err(|_| io::Error::other("lock"))?
                .push(format!("{program} {}", args.join(" ")));
            Ok(())
        }
    }
    let boot = Arc::new(Boot {
        listings: Mutex::new(0),
        spawned: Mutex::new(Vec::new()),
    });
    let runner: Arc<dyn Runner> = boot.clone();
    let emu = Emulators::for_tests(runner, &dir, EmulatorSettings::default());
    let session = emu
        .attach(Some("Tablet_API_34"), "wt", false)
        .expect("attach");
    assert_eq!(session.device, "emulator-5556");
    assert_eq!(
        boot.spawned.lock().map(|s| s.clone()).unwrap_or_default(),
        vec!["emulator -avd Tablet_API_34".to_owned()]
    );
}

#[test]
fn opening_modes_pick_the_default_device() {
    let dir = TestDir::new("emu-open");
    // Last used: the device attached before wins over the running-iOS heuristic.
    let (emu, _) = service(full_script(), &dir, EmulatorSettings::default());
    emu.attach(Some("Pixel_8"), "first", false).expect("first");
    let picked = emu.attach(None, "second", false).expect("last used");
    assert_eq!(picked.name, "Pixel_8");
    // Nothing used yet: a running iPhone, else the first running device (iOS lists first).
    let dir2 = TestDir::new("emu-open2");
    let (emu, _) = service(full_script(), &dir2, EmulatorSettings::default());
    let session = emu.attach(None, "wt", false).expect("heuristic");
    assert_eq!(session.name, "iPad Air");
    // Ask: nothing is chosen for the caller.
    let dir3 = TestDir::new("emu-open3");
    let ask = EmulatorSettings {
        opening: OpeningMode::Ask,
        ..EmulatorSettings::default()
    };
    let (emu, _) = service(full_script(), &dir3, ask);
    assert_eq!(
        emu.attach(None, "wt", false).err().map(|e| e.code),
        Some("emulator_selection_required")
    );
    // Specific: the configured device.
    let dir4 = TestDir::new("emu-open4");
    let specific = EmulatorSettings {
        opening: OpeningMode::Specific,
        default_device: "Pixel_8".to_owned(),
        ..EmulatorSettings::default()
    };
    let (emu, _) = service(full_script(), &dir4, specific);
    assert_eq!(
        emu.attach(None, "wt", false).expect("specific").name,
        "Pixel_8"
    );
    let none_chosen = EmulatorSettings {
        opening: OpeningMode::Specific,
        ..EmulatorSettings::default()
    };
    let dir5 = TestDir::new("emu-open5");
    let (emu, _) = service(full_script(), &dir5, none_chosen);
    assert_eq!(
        emu.attach(None, "wt", false).err().map(|e| e.code),
        Some("emulator_selection_required")
    );
}

#[test]
fn settings_round_trip_and_unknown_files_fall_back() {
    let dir = TestDir::new("emu-settings");
    assert_eq!(EmulatorSettings::load(&dir), EmulatorSettings::default());
    let saved = EmulatorSettings {
        enabled: false,
        opening: OpeningMode::Specific,
        default_device: "Pixel_8".to_owned(),
    };
    saved.save(&dir).expect("save");
    assert_eq!(EmulatorSettings::load(&dir), saved);
    std::fs::write(EmulatorSettings::path(&dir), "not json").expect("corrupt");
    assert_eq!(EmulatorSettings::load(&dir), EmulatorSettings::default());
    assert_eq!(OpeningMode::from_index(0), OpeningMode::LastUsed);
    assert_eq!(OpeningMode::from_index(1), OpeningMode::Ask);
    assert_eq!(OpeningMode::from_index(2), OpeningMode::Specific);
}
