//! State-level tests for the platform glue: update flow against a fake release server,
//! telemetry consent, the crash dialog and the IPC methods.

use std::time::Duration;

use lumen_platform::ipc::{Cap, Client};
use lumen_platform::testing::{Entry, FakeServer, Route, tar_gz, zip};
use lumen_platform::updater::{ArtifactKind, install::Plan};
use serde_json::json;

use crate::{State, UpdateAction, UpdateStage, UpdateStatus};

fn data(label: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::temp_dir(label)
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
    // Windows ships a `.zip` holding `lumen.exe`; the others a tarball.
    if cfg!(windows) {
        return zip(&[("lumen.exe", b"bin", false)]);
    }
    tar_gz(&[
        Entry("Lumen.app/", b"", b'5', 0o755),
        Entry("Lumen.app/Contents/MacOS/lumen", b"bin", b'0', 0o755),
        Entry("lumen", b"bin", b'0', 0o755),
    ])
}

fn wait_until(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    lumen_common::testutil::wait_for(what, || {
        state.app.platform.last_tick_reset();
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
    // Nothing to offer: the release is unsigned, and once that is accepted this development
    // build still cannot be replaced.
    assert_eq!(state.update_main_action(), None);
    // Checksums without a signature are refused until the user opts in.
    state.download_update();
    assert!(
        matches!(state.update_stage(), UpdateStage::Blocked(_)),
        "{:?}",
        state.update_stage()
    );
    state.set_update_allow_unsigned(true);
    let blocker = state.update_blocker().expect("a development build");
    assert!(blocker.contains("install"), "{blocker}");
    assert_eq!(state.update_main_action(), None);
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
fn installing_asks_about_unsaved_work_before_the_helper_starts() {
    let dir = data("platform-install-guard");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let helper = dir.join("updates").join("helper.sh");
    let plan = Plan {
        kind: ArtifactKind::TarGz,
        current: dir.join("current"),
        staged: dir.join("staged"),
        backup: dir.join("backup"),
        result: dir.join("result.txt"),
        helper: helper.clone(),
        relaunch: Vec::new(),
        from_version: "1.0.0".to_owned(),
        to_version: "1.0.1".to_owned(),
    };
    let file = dir.join("note.txt");
    std::fs::write(&file, "old").expect("write");
    state.code.editor = lumen_editor::editor::load(&dir, "note.txt", 1 << 20).ok();
    state.code.editor.as_mut().expect("editor").dirty = true;

    state.queue_test_install(plan.clone());
    assert!(!helper.exists(), "helper started before the question");
    assert!(state.take_window_command().is_none());
    state.confirm_cancel();
    assert!(!state.allow_close(), "cancel keeps the quit guard armed");
    state.confirm_accept();
    assert!(!helper.exists(), "a cancelled install must stay cancelled");

    let mut state = State::new_with_data_dir(dir.join("data2"));
    state.code.editor = lumen_editor::editor::load(&dir, "note.txt", 1 << 20).ok();
    state.code.editor.as_mut().expect("editor").dirty = true;
    state.queue_test_install(plan);
    state.confirm_accept();
    assert!(helper.exists(), "confirming starts the helper");
    assert_eq!(state.update_stage(), &UpdateStage::Installing);
    assert!(state.take_window_command().is_some());
}

#[test]
fn telemetry_is_off_until_opted_in_and_deletable() {
    let dir = data("platform-telemetry");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.app.platform.telemetry = lumen_platform::telemetry::Telemetry::open_with_env(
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

fn with_ipc(label: &str) -> (lumen_common::testutil::TestDir, State) {
    let dir = lumen_common::testutil::short_temp_dir();
    let _ = label;
    let mut state = State::new_with_data_dir(dir.join("d"));
    state.ws.cwd = dir.to_path_buf();
    state.app.platform.ipc = lumen_platform::ipc::Server::start(&state.host.data_dir, "9.9.9").ok();
    assert!(state.app.platform.ipc.is_some());
    (dir, state)
}

/// Run `client` on a thread while the "UI thread" (this one) answers IPC calls.
fn drive<T: Send + 'static>(
    state: &mut State,
    client: impl FnOnce(&std::path::Path) -> T + Send + 'static,
) -> T {
    let data_dir = state.host.data_dir.clone();
    let handle = std::thread::spawn(move || client(&data_dir));
    while !handle.is_finished() {
        state.serve_ipc_calls();
        std::thread::sleep(Duration::from_millis(2));
    }
    handle.join().expect("client thread")
}

#[test]
fn headless_daemon_can_start_the_control_endpoint() {
    let dir = lumen_common::testutil::short_temp_dir();
    let mut state = State::headless_with_data_dir(dir.join("d"), crate::HeadlessRun::STORED);
    state.start_headless_control_endpoint();
    let reply = drive(&mut state, |data| {
        let mut client = Client::connect(data).expect("connect");
        client
            .call("terminal.viewport", json!({}))
            .expect("viewport call")
    });
    assert!(reply.get("cols").is_some(), "{reply:?}");
    let status = drive(&mut state, |data| {
        let mut client = Client::connect(data).expect("connect");
        client.call("status", json!({})).expect("status")
    });
    assert_eq!(status["window"], false, "nobody can answer in a window");
}

#[test]
fn terminal_send_without_a_terminal_is_an_error() {
    let dir = lumen_common::testutil::short_temp_dir();
    let mut state = State::headless_with_data_dir(dir.join("d"), crate::HeadlessRun::STORED);
    state.start_headless_control_endpoint();
    let err = drive(&mut state, |data| {
        let mut client = Client::connect(data).expect("connect");
        client
            .call("terminal.send", json!({"text": "ls"}))
            .expect_err("no terminal open")
            .to_string()
    });
    assert!(err.contains("not_found"), "{err}");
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
    assert_eq!(results.0["window"], true);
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
        .app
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
fn read_only_ipc_tokens_cannot_drive_orchestration() {
    let (_dir, mut state) = with_ipc("ipc-orchestration-scope");
    let secret = state
        .app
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
fn the_main_action_is_the_furthest_step_that_works() {
    let dir = data("platform-update-action");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.scene_update_pill();
    assert_eq!(state.update_main_action(), Some(UpdateAction::Download));
    state.app.platform.flow.blocker = Some("cannot".to_owned());
    assert_eq!(state.update_main_action(), None);
    state.app.platform.flow.blocker = None;
    for (stage, action) in [
        (UpdateStage::Downloading, Some(UpdateAction::Cancel)),
        (UpdateStage::Ready, Some(UpdateAction::Install)),
        (UpdateStage::Installing, None),
        (
            UpdateStage::Failed("no".to_owned()),
            Some(UpdateAction::Retry),
        ),
        (UpdateStage::Blocked("no".to_owned()), None),
    ] {
        state.app.platform.flow.stage = stage.clone();
        assert_eq!(state.update_main_action(), action, "{stage:?}");
    }
}
