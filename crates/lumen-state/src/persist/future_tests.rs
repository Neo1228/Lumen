//! A store this build cannot fully read: unreadable, or written by a newer one.

use std::path::PathBuf;

use lumen_common::testutil::TestDir;
use serde_json::{Value, json};

use crate::State;

fn data_dir(tag: &str) -> (TestDir, PathBuf) {
    let root = TestDir::with_prefix("lumen-persist-future", tag);
    let data = root.join("data");
    std::fs::create_dir_all(&data).expect("dir");
    (root, data)
}

fn saved(data: &std::path::Path) -> Value {
    let text = std::fs::read_to_string(data.join("sessions.json")).expect("store");
    serde_json::from_str(&text).expect("json")
}

#[cfg(unix)]
#[test]
fn an_unreadable_store_is_said_and_left_as_it_is() {
    use std::os::unix::fs::PermissionsExt as _;
    let (_root, data) = data_dir("unreadable");
    let store = data.join("sessions.json");
    let bytes = br#"{"version":4,"sessions":[]}"#;
    std::fs::write(&store, bytes).expect("write");
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o000)).expect("mode");
    if std::fs::read(&store).is_ok() {
        return;
    }
    let mut state = State::new_with_data_dir(data);
    assert!(state.status.contains("sessions.json"), "{}", state.status);
    state.raw().sessions[0].title = "typed".into();
    state.save();
    drop(state);
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o600)).expect("mode");
    assert_eq!(std::fs::read(&store).expect("read"), bytes);
}

#[test]
fn what_a_newer_build_wrote_loads_keeps_a_copy_and_survives_a_save() {
    let (_root, data) = data_dir("newer");
    let newer = r#"{"version":99,"zz_top":{"a":1},"tabs":{"tabs":[{"Hologram":1}],"active":0},"sessions":[{"id":"s1","title":"t","created":1,"updated":2,"zz_session":true,"messages":[{"role":"Oracle","text":"hi","zz_msg":[1]}]}],"inbox":[{"title":"n","body":"b","kind":"k","cwd":"","at":1,"zz_inbox":2}],"workspace_meta":{"/w":{"zz_meta":3}}}"#;
    std::fs::write(data.join("sessions.json"), newer).expect("write");
    let mut state = State::new_with_data_dir(data.clone());
    assert_eq!(
        state.sessions()[0].messages[0].text,
        "hi",
        "{}",
        state.status
    );
    let copy = std::fs::read_to_string(data.join("sessions.json.v99.bak")).expect("copy");
    assert_eq!(copy, newer);
    state.raw().sessions[0].title = "renamed".into();
    state.save();
    drop(state);
    let store = saved(&data);
    assert_eq!(store["zz_top"], json!({"a": 1}));
    assert_eq!(store["sessions"][0]["zz_session"], true);
    assert_eq!(store["sessions"][0]["messages"][0]["zz_msg"], json!([1]));
}

#[test]
fn every_persisted_top_level_type_keeps_fields_it_does_not_know() {
    fn keeps<T: serde::Serialize + serde::de::DeserializeOwned>(mut fixture: Value) {
        fixture["zz_future"] = json!("kept");
        let read: T = serde_json::from_value(fixture).expect("loads");
        let written = serde_json::to_value(&read).expect("saves");
        assert_eq!(
            written["zz_future"],
            "kept",
            "{}",
            std::any::type_name::<T>()
        );
    }
    keeps::<super::store::Persisted>(json!({}));
    keeps::<lumen_core::session::Session>(
        json!({"id": "s", "title": "t", "created": 1, "updated": 1, "messages": []}),
    );
    keeps::<lumen_core::session::Msg>(json!({"role": "User", "text": "x"}));
    keeps::<crate::types::InboxEntry>(
        json!({"title": "n", "body": "b", "kind": "k", "cwd": "", "at": 1}),
    );
    keeps::<crate::types::WorkspaceMeta>(json!({}));
    keeps::<crate::pane_prefs::PanePrefs>(json!({}));
}

#[test]
fn two_windows_each_add_a_quick_command_and_both_stay() {
    let (_root, data) = data_dir("quick");
    let mut first = State::new_with_data_dir(data.clone());
    let mut second = State::new_with_data_dir(data.clone());
    for (state, label) in [(&mut first, "one"), (&mut second, "two")] {
        state.ws.nav.quick.commands.push(crate::QuickCommand {
            label: label.into(),
            command: label.into(),
            ..Default::default()
        });
        state.ws.nav.quick.save().expect("save");
    }
    let third = State::new_with_data_dir(data);
    let labels: Vec<&str> = third
        .quick_commands()
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(labels, ["one", "two"]);
}
