//! Controls that must exist, look locked or act: the view half of the depth-audit regressions.

use lumen_common::admin_policy::{AdminPolicy, scoped};

use super::*;
use crate::state::{Clipboard, SettingsPane, State};

const WIDE: (f32, f32) = (1512.0, 948.0);
/// Tall enough that a whole settings pane is laid out.
const TALL: (f32, f32) = (1512.0, 4000.0);

fn pane(name: &str, pane: SettingsPane) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings_pane(pane);
    state.handle_resize(TALL.0, TALL.1);
    let mut runtime = Runtime::new(state, view, TALL, Env::default());
    runtime.frame(0.0);
    (dir, runtime)
}

/// The tree line of the element whose key ends with `key`.
fn line_of(runtime: &Runtime<State>, key: &str) -> Option<String> {
    runtime
        .tree_text()
        .lines()
        .find(|line| {
            line.split_whitespace()
                .any(|token| token.strip_prefix("key=").is_some_and(|k| k.ends_with(key)))
        })
        .map(str::to_owned)
}

#[test]
fn every_notification_switch_and_both_sounds_are_in_the_pane() {
    let (_dir, runtime) = pane("depth-notify", SettingsPane::Notifications);
    for key in [
        "settings.notify.notify-turn",
        "settings.notify.notify-agent",
        "settings.notify.notify-approval",
        "settings.notify.notify-error",
        "settings.notify.notify-job",
        "settings.notify.notify-bell",
    ] {
        assert!(line_of(&runtime, key).is_some(), "{key} is missing");
    }
    if runtime.state().notification_status().sound_supported {
        for key in ["notify_default_sound", "notify_agent_sound"] {
            assert!(
                runtime.tree_text().contains(key),
                "the {key} picker is missing"
            );
        }
    }
}

#[test]
fn appearance_holds_the_on_by_default_flags_and_experimental_only_the_opt_in_one() {
    let (_dir, runtime) = pane("depth-flags", SettingsPane::Appearance);
    for key in [
        "settings.flag.app-rail",
        "settings.flag.activity-center",
        "settings.flag.multi-window",
    ] {
        assert!(line_of(&runtime, key).is_some(), "{key} is missing");
    }
    let (_dir, runtime) = pane("depth-advanced", SettingsPane::Advanced);
    assert!(line_of(&runtime, "settings.flag.pet").is_some());
    assert!(line_of(&runtime, "settings.flag.app-rail").is_none());
}

#[test]
fn managed_controls_look_locked() {
    let _policy = scoped(AdminPolicy::parse(
        std::path::Path::new("/etc/lumen/policy.json"),
        r#"{"version":1,"permissionModes":["plan","build"],"companion":false,
            "updateChannel":"stable","remoteHosts":["build.internal"],"mcpServers":[]}"#,
    ));
    let disabled = |runtime: &Runtime<State>, key: &str| {
        let line = line_of(runtime, key).unwrap_or_else(|| panic!("{key} is missing"));
        let key = line
            .split_whitespace()
            .find_map(|token| token.strip_prefix("key="))
            .expect("keyed");
        // Locked: either marked disabled for assistive tools, or no pointer target at all.
        runtime
            .scene()
            .hits
            .iter()
            .find(|hit| hit.key.as_deref() == Some(key))
            .is_none_or(|hit| hit.access.as_deref().is_some_and(|access| access.disabled))
    };
    let (_dir, runtime) = pane("depth-lock-agent", SettingsPane::Agent);
    assert!(disabled(&runtime, "settings.mode.full"));
    assert!(disabled(&runtime, "settings.mode.accept_edits"));
    assert!(!disabled(&runtime, "settings.mode.plan"));
    let (_dir, runtime) = pane("depth-lock-about", SettingsPane::About);
    assert!(disabled(&runtime, "update-channel-beta"));
    let (_dir, runtime) = pane("depth-lock-mobile", SettingsPane::Mobile);
    assert!(disabled(&runtime, "settings.mobile.generate_qr"));
    assert!(disabled(&runtime, "settings.mobile.lan"));

    let dir = temp_dir("depth-lock-entries");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data folder");
    std::fs::write(
        data.join("mcp.json"),
        r#"{"mcpServers":{"files":{"command":"npx"}}}"#,
    )
    .expect("mcp.json");
    let mut state = State::new_with_data_dir(data);
    state.show_settings_pane(SettingsPane::Remote);
    state.settings_focus_field(crate::state::SettingsField::RemoteHost);
    state.handle_key(lumen_framework::KeyInput::Text("outside.test".into()));
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1, "{:?}", state.status());
    state.show_settings_pane(SettingsPane::Mcp);
    state.handle_resize(TALL.0, TALL.1);
    let mut runtime = Runtime::new(state, view, TALL, Env::default());
    runtime.frame(0.0);
    assert!(disabled(&runtime, "settings.mcp.toggle.files"));
    assert!(!disabled(&runtime, "settings.mcp.edit.files"));
    runtime.state_mut().show_settings_pane(SettingsPane::Remote);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    runtime.frame(16.0);
    while !disabled(&runtime, "remote.connect.0") {
        assert!(std::time::Instant::now() < end, "the host never locked");
        runtime.state_mut().tick();
        runtime.state_mut().handle_resize(TALL.0, TALL.1);
        runtime.frame(16.0);
        std::thread::yield_now();
    }
    assert!(disabled(&runtime, "remote.test.0"));
    assert!(!disabled(&runtime, "remote.edit.0"));
    #[cfg(windows)]
    {
        let script = format!(
            "$all = Get-CimInstance Win32_Process; $ids = @({}); 1..3 | ForEach-Object {{ $ids += ($all | Where-Object {{ $ids -contains $_.ParentProcessId }}).ProcessId }}; $all | Where-Object {{ $ids -contains $_.ParentProcessId }} | ForEach-Object {{ $_.Name + ' ' + $_.CommandLine }}",
            std::process::id()
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output();
        eprintln!(
            "LEAKDIAG {:?}",
            out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        );
    }
}

#[test]
fn an_ended_task_offers_retry() {
    let dir = temp_dir("depth-retry");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.scene_orchestration_fixture();
    let runtime = runtime_for(state, (1512.0, 1600.0));
    assert!(line_of(&runtime, "orchestration.task.docs.retry").is_some());
    assert!(line_of(&runtime, "orchestration.task.plan.retry").is_none());
}

#[derive(Clone, Default)]
struct Recorder(std::rc::Rc<std::cell::RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

#[test]
fn the_empty_orchestration_page_copies_a_command_for_this_project() {
    let dir = temp_dir("depth-orchestration");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).expect("folder");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&project);
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    state.open_orchestration_page();
    let mut runtime = runtime_for(state, WIDE);
    click(&mut runtime, "orchestration.empty.copy");
    let copied = recorder.0.borrow().join("\n");
    assert!(
        copied.starts_with("lumen orchestrate run --goal"),
        "{copied}"
    );
    assert!(
        copied.contains("--repo") && copied.contains("project"),
        "{copied}"
    );
}

#[test]
fn a_waiting_review_gate_and_a_running_run_have_controls() {
    let dir = temp_dir("depth-gates");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.scene_orchestration_fixture();
    let runtime = runtime_for(state, (1512.0, 1600.0));
    let tree = runtime.tree_text();
    assert!(tree.contains("orchestration.cancel"), "no Cancel run");
    assert!(tree.contains(".approve"), "no Approve on the review gate");
    assert!(tree.contains(".reject"), "no Reject on the review gate");
}
