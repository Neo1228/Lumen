//! Host chats, reconnects and the folder browser over the fake `ssh`.

use super::*;
use crate::remote_hosts::RemoteTab;

fn connected(label: &str) -> (Fake, State) {
    let fake = Fake::new(label);
    let ws = fake.dir.join("ws");
    let data = fake.dir.join("data");
    std::fs::create_dir_all(&ws).expect("workspace");
    std::fs::create_dir_all(fake.dir.join("other")).expect("other");
    let mut state = fake.state(&ws, &data);
    state.settings_remote_connect(0);
    settle(&mut state);
    (fake, state)
}

fn ops(fake: &Fake) -> String {
    std::fs::read_to_string(fake.dir.join("ops.log")).unwrap_or_default()
}

#[test]
fn local_commands_are_refused_in_a_host_chat() {
    let (_fake, mut state) = connected("refuse");
    state.remote_new_chat(0);
    for line in ["/run ls", "/undo", "/rewind", "/newfile a", "!ls"] {
        assert!(state.remote_intercept_line(line), "{line}");
    }
    for line in ["/clear", "/rename x", "hello"] {
        assert!(!state.remote_intercept_line(line), "{line}");
    }
}

#[test]
fn a_reconnect_opens_the_same_folder_again() {
    let (fake, mut state) = connected("folder");
    let other = fake.dir.join("other").to_string_lossy().into_owned();
    state.settings_remote_open_workspace(0, &other);
    settle(&mut state);
    state.settings_remote_reconnect(0);
    settle(&mut state);
    assert!(ops(&fake).contains("open_workspace"));
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.workspace.as_deref(), Some(other.as_str()));
}

#[test]
fn a_dropped_host_is_retried_but_a_refused_key_is_not() {
    let (_fake, mut state) = connected("retry");
    let session = state
        .app
        .settings_ui
        .remote
        .session_mut(0)
        .expect("session");
    session.retry_at = Some(Instant::now());
    assert!(state.remote_poll());
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.status, RemoteStatus::Connected);
    assert!(session.retry_at.is_none());
    let denied = classify_ssh_error("Permission denied (publickey)", "build.internal");
    let config = state.remote_hosts()[0].clone();
    assert!(permanent_ssh_error(&denied, &config));
    assert!(!permanent_ssh_error("connection timed out", &config));
    assert_eq!(backoff(0), Duration::from_secs(2));
    assert_eq!(backoff(40), Duration::from_secs(60));
}

#[test]
fn a_click_during_a_load_is_not_lost() {
    let (_fake, mut state) = connected("queued");
    state.settings_remote_toggle_dir(0, "src");
    state.settings_remote_toggle_dir(0, "src");
    settle(&mut state);
    settle(&mut state);
    let session = state.remote_session(0).expect("session");
    assert!(session.tree.iter().all(|entry| entry.depth == 0));
}

#[test]
fn show_more_reveals_the_rest_of_the_tree() {
    let (_fake, mut state) = connected("more");
    state.remote_toggle_files(0);
    let session = state
        .app
        .settings_ui
        .remote
        .session_mut(0)
        .expect("session");
    let entry = session.tree[0].clone();
    session.tree = vec![entry; 45];
    let files = |state: &State| {
        state
            .remote_sidebar_rows()
            .iter()
            .filter(|row| matches!(row, RemoteSidebarRow::File { .. }))
            .count()
    };
    let before = files(&state);
    state.remote_show_more_files(0);
    assert!(before < 45);
    assert_eq!(files(&state), 45);
}

#[test]
fn folders_are_browsed_and_opened_from_the_dialog() {
    let (fake, mut state) = connected("browse");
    state.remote_panel_open(0, RemoteTab::Folders);
    settle(&mut state);
    let panel = state.remote_panel().expect("dialog");
    let other = fake.dir.join("other").to_string_lossy().into_owned();
    assert!(panel.folders.iter().flatten().any(|path| *path == other));
    state.remote_panel_open_folder(&other);
    settle(&mut state);
    assert!(state.remote_panel().is_none());
    let session = state.remote_session(0).expect("session");
    assert_eq!(session.workspace.as_deref(), Some(other.as_str()));
}

#[test]
fn mentions_in_a_host_chat_come_from_the_host() {
    let (_fake, mut state) = connected("mention");
    state.remote_new_chat(0);
    state.insert_draft("@ma");
    assert!(state.remote_poll());
    settle(&mut state);
    let rows = state.mention_popup_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].path, "src/main.rs");
}
