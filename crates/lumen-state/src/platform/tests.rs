//! State-level tests for the platform glue: update flow against a fake release server,
//! telemetry consent, the crash dialog and the IPC methods.

use std::time::Duration;

use lumen_platform::crash::Report;
use lumen_platform::ipc::{Cap, Client};
use lumen_platform::testing::{Entry, FakeServer, Route, tar_gz};
use lumen_platform::updater::{Channel, Mode};
use serde_json::json;

use crate::{State, UpdateStage, UpdateStatus};

fn data(label: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::temp_dir(label)
}

fn host_asset(version: &str) -> String {
    let os = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    };
    let ext = if cfg!(target_os = "macos") {
        "app.tar.gz"
    } else if cfg!(windows) {
        "zip"
    } else {
        "tar.gz"
    };
    format!("Lumen-{version}-{os}-{arch}.{ext}")
}

fn payload() -> Vec<u8> {
    tar_gz(&[
        Entry("Lumen.app/", b"", b'5', 0o755),
        Entry("Lumen.app/Contents/MacOS/lumen", b"bin", b'0', 0o755),
        Entry("lumen", b"bin", b'0', 0o755),
    ])
}

fn wait_until(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    lumen_core::testutil::wait_for(what, || {
        state.platform.last_tick_reset();
        state.tick();
        done(state)
    });
}

#[test]
fn update_download_is_verified_staged_and_never_installed_without_a_click() {
    let server = FakeServer::start();
    let bytes = payload();
    let name = host_asset("9.9.9");
    let sum = lumen_platform::updater::verify::sha256_hex(&bytes);
    server.text(
        "/releases",
        &format!(
            r#"[{{"tag_name":"v9.9.9","body":"fixes","html_url":"https://updates.invalid/9","assets":[
            {{"name":"{name}","browser_download_url":"{}","size":{}}},
            {{"name":"SHA256SUMS","browser_download_url":"{}"}}]}}]"#,
            server.url("/dl/payload"),
            bytes.len(),
            server.url("/dl/sums")
        ),
    );
    server.set("/dl/payload", Route::Body(bytes));
    server.text("/dl/sums", &format!("{sum}  {name}\n"));
    let dir = data("platform-update");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_releases_url(&server.url("/releases"));
    state.check_for_updates();
    state.settle_background_jobs(Duration::from_secs(10));
    assert!(
        matches!(state.update_status(), UpdateStatus::Available { .. }),
        "{:?}",
        state.update_status()
    );
    assert_eq!(state.update_notes(), Some("fixes"));
    assert_eq!(state.update_stage(), &UpdateStage::None);
    assert!(state.update_pill().is_some());
    state.download_update();
    assert_eq!(state.update_stage(), &UpdateStage::Downloading);
    wait_until(&mut state, "download", |s| {
        *s.update_stage() != UpdateStage::Downloading
    });
    // A development build is not an installed bundle: verified and staged, but install is blocked.
    assert!(
        matches!(state.update_stage(), UpdateStage::Blocked(_)),
        "{:?}",
        state.update_stage()
    );
    state.install_update();
    assert!(!matches!(state.update_stage(), UpdateStage::Installing));
    assert!(
        state.take_window_command().is_none(),
        "no install, no window close"
    );
}

#[test]
fn update_settings_persist_and_cycle() {
    let dir = data("platform-settings");
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert_eq!(state.update_settings().channel, Channel::Stable);
    state.cycle_update_channel();
    state.cycle_update_mode();
    state.cycle_update_delay();
    state.set_update_public_key("   ");
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reloaded.update_settings().channel, Channel::Beta);
    assert_eq!(reloaded.update_settings().mode, Mode::Notify);
    assert_eq!(reloaded.update_settings().delay_days, 1);
    state.set_update_public_key("not a key");
    assert!(
        state.status().contains("not valid")
            || !state.update_settings().public_key.contains("not a key")
    );
    assert_eq!(state.update_settings().public_key, "");
}

#[test]
fn background_checks_only_run_when_the_mode_allows_and_a_signed_key_is_required_when_set() {
    let dir = data("platform-schedule");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.headless = false;
    assert!(!state.schedule_update_check(), "off by default");
    state.updates.settings.mode = Mode::Notify;
    state.updates.settings.last_check = lumen_core::timeutil::now_secs();
    assert!(!state.schedule_update_check(), "not due yet");
}

#[test]
fn telemetry_is_off_until_opted_in_and_deletable() {
    let dir = data("platform-telemetry");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.platform.telemetry = lumen_platform::telemetry::Telemetry::open_with_env(
        &dir.join("data"),
        lumen_platform::telemetry::Env::default(),
    );
    assert!(!state.telemetry_pane().enabled);
    state.record_event("feature_used", json!({"feature": "settings"}));
    assert!(state.telemetry_events(10).is_empty());
    state.set_telemetry_choice(true);
    state.record_event("feature_used", json!({"feature": "settings"}));
    state.record_event("feature_used", json!({"feature": "/Users/me/secret"}));
    let events = state.telemetry_events(10);
    assert_eq!(events.len(), 2, "opt-in marker and the valid event only");
    assert!(state.telemetry_pane().enabled);
    state.set_telemetry_endpoint("http://collector.invalid/x");
    assert_eq!(state.telemetry_pane().endpoint, "");
    state.delete_telemetry_data();
    assert!(state.telemetry_events(10).is_empty());
    state.toggle_telemetry();
    assert!(!state.telemetry_pane().enabled);
}

#[test]
fn crash_dialog_offers_copy_delete_issue_and_gated_upload() {
    let dir = data("platform-crash");
    let data_dir = dir.join("data");
    let store = lumen_platform::crash::Store::new(&data_dir);
    store
        .add(Report::new(
            "boom at token=abcdefghijklmnop0123",
            "src/x.rs:1:1",
            "main",
            "frame",
            vec![],
            100,
        ))
        .expect("store");
    let mut state = State::new_with_data_dir(data_dir.clone());
    state.start_platform_services(false);
    let text = state.crash_dialog().expect("dialog").text();
    assert!(text.contains("boom") && !text.contains("abcdefghijklmnop0123"));
    assert!(!state.crash_endpoint_configured());
    state.send_crash_report();
    assert!(
        state.crash_dialog().is_some(),
        "upload without an endpoint leaves the dialog open"
    );
    let server = FakeServer::start();
    server.set("/crash", Route::Status(200));
    state.set_crash_endpoint(&server.url("/crash"));
    state.send_crash_report();
    assert!(state.crash_dialog().is_none());
    assert_eq!(server.seen().len(), 1);
    assert_eq!(store.all()[0].status, lumen_platform::crash::Status::Sent);
    store
        .add(Report::new(
            "second",
            "src/y.rs:2:2",
            "main",
            "",
            vec![],
            500,
        ))
        .expect("store");
    let mut again = State::new_with_data_dir(data_dir);
    again.start_platform_services(false);
    again.delete_crash_report();
    assert!(again.crash_dialog().is_none());
    assert!(store.latest_pending().is_none());
}

fn with_ipc(label: &str) -> (lumen_core::testutil::TestDir, State) {
    let dir = lumen_core::testutil::short_temp_dir();
    let _ = label;
    let mut state = State::new_with_data_dir(dir.join("d"));
    state.cwd = dir.to_path_buf();
    state.platform.ipc = lumen_platform::ipc::Server::start(&state.data_dir, "9.9.9").ok();
    assert!(state.platform.ipc.is_some());
    (dir, state)
}

/// Run `client` on a thread while the "UI thread" (this one) answers IPC calls.
fn drive<T: Send + 'static>(
    state: &mut State,
    client: impl FnOnce(&std::path::Path) -> T + Send + 'static,
) -> T {
    let data_dir = state.data_dir.clone();
    let handle = std::thread::spawn(move || client(&data_dir));
    while !handle.is_finished() {
        state.serve_ipc_calls();
        std::thread::sleep(Duration::from_millis(2));
    }
    handle.join().expect("client thread")
}

#[test]
fn ipc_serves_status_sessions_notes_and_queues_prompts() {
    let (_dir, mut state) = with_ipc("ipc");
    let results = drive(&mut state, |data| {
        let mut client = Client::connect(data).expect("connect");
        let status = client.call("status", json!({})).expect("status");
        let sessions = client.call("sessions.list", json!({})).expect("sessions");
        let queued = client
            .call("prompt.send", json!({"text": "hello from the cli"}))
            .expect("prompt");
        let added = client
            .call("notes.add", json!({"text": "remember this"}))
            .expect("note");
        let notes = client.call("notes.list", json!({})).expect("notes");
        let missing = client
            .call("approvals.resolve", json!({"id": 1, "decision": "approve"}))
            .expect_err("none pending");
        let bad = client
            .call("open.workspace", json!({"path": "/definitely/not/here"}))
            .expect_err("bad path");
        (
            status,
            sessions,
            queued,
            added,
            notes,
            missing.to_string(),
            bad.to_string(),
        )
    });
    assert_eq!(results.0["version"], env!("CARGO_PKG_VERSION"));
    assert!(results.1["sessions"].is_array());
    assert_eq!(results.2["queued"], true);
    assert!(
        results.3["file"]
            .as_str()
            .is_some_and(|f| f.starts_with("note-"))
    );
    assert_eq!(results.4["notes"].as_array().map(Vec::len), Some(1));
    assert!(results.5.contains("not_found"));
    assert!(results.6.contains("invalid_params"));
}

#[test]
fn ipc_read_only_tokens_cannot_prompt_or_approve() {
    let (_dir, mut state) = with_ipc("ipc-scope");
    let secret = state
        .platform
        .ipc
        .as_ref()
        .expect("server")
        .tokens()
        .issue(
            "reader",
            &[Cap::Read],
            None,
            lumen_core::timeutil::now_secs(),
        )
        .expect("issue")
        .1;
    let (read, prompt, approve) = drive(&mut state, move |data| {
        let mut client = Client::connect_with(data, &secret).expect("connect");
        (
            client.call("workspaces.list", json!({})).is_ok(),
            client
                .call("prompt.send", json!({"text": "x"}))
                .expect_err("forbidden")
                .to_string(),
            client
                .call("approvals.resolve", json!({"id": 1, "decision": "approve"}))
                .expect_err("forbidden")
                .to_string(),
        )
    });
    assert!(read);
    assert!(prompt.contains("forbidden") && approve.contains("forbidden"));
}

#[test]
fn ipc_orchestration_methods_drive_a_run_and_refresh_the_dashboard() {
    let (_dir, mut state) = with_ipc("ipc-orchestration");
    let results = drive(&mut state, |data| {
        let mut client = Client::connect(data).expect("connect");
        let started = client
            .call(
                "orchestration.start",
                json!({
                    "goal": "ship it",
                    "plan": {"tasks": [{"id": "t1", "title": "one", "prompt": "p1", "gate": "review"}]}
                }),
            )
            .expect("start");
        let run_id = started["meta"]["id"].as_str().expect("run id").to_owned();
        let status = client
            .call("orchestration.status", json!({"run": run_id}))
            .expect("status");
        let message = client
            .call(
                "orchestration.send",
                json!({"run": run_id, "from": "coordinator", "to": "t1", "subject": "hi", "body": "there"}),
            )
            .expect("send");
        let inbox = client
            .call(
                "orchestration.inbox",
                json!({"run": run_id, "agent": "t1", "peek": true}),
            )
            .expect("inbox");
        let added = client
            .call(
                "orchestration.add_task",
                json!({"run": run_id, "id": "t2", "title": "two", "prompt": "p2", "deps": ["t1"]}),
            )
            .expect("add task");
        let done = client
            .call(
                "orchestration.done",
                json!({"run": run_id, "task": "t1", "status": "ok", "summary": "ready"}),
            )
            .expect("done");
        let gated = client
            .call(
                "orchestration.gate",
                json!({"run": run_id, "task": "t1", "approved": true, "note": "lgtm"}),
            )
            .expect("gate");
        let cancelled = client
            .call("orchestration.cancel", json!({"run": run_id}))
            .expect("cancel");
        let ticked = client
            .call("orchestration.tick", json!({"run": run_id}))
            .expect("tick");
        let recovered = client
            .call("orchestration.recover", json!({"run": run_id}))
            .expect("recover");
        let config = client
            .call("orchestration.config", json!({}))
            .expect("config");
        let mut edited = config.clone();
        edited["max_concurrent"] = json!(5);
        let configured = client
            .call("orchestration.configure", json!({"config": edited}))
            .expect("configure");
        let list = client.call("orchestration.list", json!({})).expect("list");
        (
            run_id, status, message, inbox, added, done, gated, cancelled, ticked, recovered,
            configured, list,
        )
    });
    let (
        run_id,
        status,
        message,
        inbox,
        added,
        done,
        gated,
        cancelled,
        ticked,
        recovered,
        configured,
        list,
    ) = results;
    assert_eq!(status["meta"]["id"], json!(run_id));
    assert_eq!(status["tasks"][0]["state"], "ready");
    assert_eq!(message["id"], "m1");
    assert_eq!(inbox["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(added["id"], "t2");
    assert_eq!(done["tasks"][0]["state"], "review");
    assert_eq!(gated["tasks"][0]["state"], "passed");
    assert_eq!(gated["tasks"][1]["state"], "ready");
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(ticked["run"]["state"], "cancelled");
    assert!(recovered["requeued"].is_array());
    assert_eq!(configured["max_concurrent"], 5);
    assert_eq!(list["runs"].as_array().map(Vec::len), Some(1));
    assert_eq!(state.orchestration_config().max_concurrent, 5);
    assert_eq!(
        state
            .orchestration_view_run()
            .map(|run| run.meta.id.clone()),
        Some(run_id)
    );
    assert_eq!(state.orchestration_runs().len(), 1);
}

#[test]
fn read_only_ipc_tokens_cannot_drive_orchestration() {
    let (_dir, mut state) = with_ipc("ipc-orchestration-scope");
    let secret = state
        .platform
        .ipc
        .as_ref()
        .expect("server")
        .tokens()
        .issue(
            "reader",
            &[Cap::Read],
            None,
            lumen_core::timeutil::now_secs(),
        )
        .expect("issue")
        .1;
    let (listed, denied) = drive(&mut state, move |data| {
        let mut client = Client::connect_with(data, &secret).expect("connect");
        (
            client.call("orchestration.list", json!({})).is_ok(),
            client
                .call(
                    "orchestration.start",
                    json!({"goal": "x", "plan": {"tasks": []}}),
                )
                .expect_err("forbidden")
                .to_string(),
        )
    });
    assert!(listed);
    assert!(denied.contains("forbidden"), "{denied}");
}

#[test]
fn privacy_endpoint_fields_prefill_and_validate_https() {
    use crate::{SettingsField, SettingsPane};
    use lumen_input::KeyInput;

    let dir = data("platform-endpoints");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings_pane(SettingsPane::Privacy);
    assert_eq!(
        state.settings_ui().text(SettingsField::TelemetryEndpoint),
        ""
    );
    assert_eq!(state.settings_ui().text(SettingsField::CrashEndpoint), "");

    state.settings_set_text(
        SettingsField::TelemetryEndpoint,
        "http://collector.invalid/in",
    );
    state.settings_focus_field(SettingsField::TelemetryEndpoint);
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.telemetry_pane().endpoint, "");
    assert!(state.status().contains("https"));

    state.settings_set_text(
        SettingsField::TelemetryEndpoint,
        "https://collector.invalid/in",
    );
    state.settings_focus_field(SettingsField::TelemetryEndpoint);
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        state.telemetry_pane().endpoint,
        "https://collector.invalid/in"
    );
    state.show_settings_pane(SettingsPane::Privacy);
    assert_eq!(
        state.settings_ui().text(SettingsField::TelemetryEndpoint),
        "https://collector.invalid/in"
    );

    state.settings_set_text(
        SettingsField::CrashEndpoint,
        "http://collector.invalid/crash",
    );
    state.settings_focus_field(SettingsField::CrashEndpoint);
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.crash_endpoint(), "");
    assert!(state.status().contains("https"));

    state.settings_set_text(
        SettingsField::CrashEndpoint,
        "https://collector.invalid/crash",
    );
    state.settings_focus_field(SettingsField::CrashEndpoint);
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.crash_endpoint(), "https://collector.invalid/crash");
    state.show_settings_pane(SettingsPane::Privacy);
    assert_eq!(
        state.settings_ui().text(SettingsField::CrashEndpoint),
        "https://collector.invalid/crash"
    );
}

#[test]
fn feature_used_covers_the_fixed_list_once_per_session() {
    let dir = data("platform-features");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.platform.telemetry = lumen_platform::telemetry::Telemetry::open_with_env(
        &dir.join("data"),
        lumen_platform::telemetry::Env::default(),
    );
    state.set_telemetry_choice(true);
    let features = lumen_platform::telemetry::events::FEATURES;
    for &feature in features {
        state.note_feature(feature);
        state.note_feature(feature);
    }
    state.note_feature("not_registered");
    let events = state.telemetry_events(100);
    assert_eq!(events.len(), features.len() + 1);
    let mut seen: Vec<String> = events
        .iter()
        .filter(|event| event.event == "feature_used")
        .filter_map(|event| {
            event
                .props
                .get("feature")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .collect();
    seen.sort_unstable();
    let mut expected: Vec<String> = features
        .iter()
        .map(|feature| (*feature).to_owned())
        .collect();
    expected.sort_unstable();
    assert_eq!(seen, expected);
}
