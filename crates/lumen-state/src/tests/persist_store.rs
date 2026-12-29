//! State tests: on-disk store, log recovery, delta saves and external-write merging.

use std::fs;
use std::time::Instant;

use super::support::*;
use crate::model::*;
use crate::persist::*;
use crate::*;

#[test]
fn duplicate_session_ids_are_repaired_on_restart() {
    let dir = fresh_dir("dup-ids");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let duplicate = state.chats.sessions[0].clone();
    state.chats.sessions.push(duplicate);
    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    let mut ids: Vec<&str> = reloaded
        .chats
        .sessions
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    ids.sort();
    let unique = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), unique, "ids={ids:?}");
    assert!(reloaded.chats.sessions.iter().all(|s| !s.id.is_empty()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_store_recovers_from_rotated_log() {
    let dir = fresh_dir("rotated-log");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let title = state
        .active_session()
        .map(|session| session.title.clone())
        .unwrap_or_default();
    state.save();
    let log = dir.join("sessions.log.jsonl");
    let rotated = dir.join("sessions.log.jsonl.1");
    if log.exists() {
        let _ = fs::rename(&log, &rotated);
    }
    let _ = fs::write(dir.join("sessions.json"), "{broken");
    let recovered = State::new_with_data_dir(dir.to_path_buf());
    assert!(recovered.chats.sessions.iter().any(|s| s.title == title));
    assert!(
        recovered.status.contains("Recovered"),
        "status={}",
        recovered.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn store_with_missing_fields_still_loads() {
    let dir = fresh_dir("missing-fields");
    let data = dir.join("data");
    let _ = fs::create_dir_all(&data);
    let minimal = r#"{"sessions":[{"title":"Kept","messages":[{"role":"User","text":"hello"}]}]}"#;
    let _ = fs::write(data.join("sessions.json"), minimal);
    let state = State::new_with_data_dir(data.clone());
    assert_eq!(state.chats.sessions.len(), 1, "status={}", state.status);
    assert_eq!(state.chats.sessions[0].title, "Kept");
    assert_eq!(state.chats.sessions[0].messages.len(), 1);
    assert_eq!(state.chats.sessions[0].messages[0].text, "hello");
    assert!(!state.chats.sessions[0].id.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn future_version_store_is_backed_up_before_overwrite() {
    let dir = fresh_dir("future-version");
    let data = dir.join("data");
    let _ = fs::create_dir_all(&data);
    let future =
        r#"{"version":99,"sessions":[{"title":"Future","messages":[]}],"shiny_new_field":{"x":1}}"#;
    let _ = fs::write(data.join("sessions.json"), future);
    let mut state = State::new_with_data_dir(data.clone());
    state.new_session();
    let backups: Vec<String> = fs::read_dir(&data)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let backup = backups.iter().find(|name| name.contains("v99"));
    let kept = backup
        .and_then(|name| fs::read_to_string(data.join(name)).ok())
        .unwrap_or_default();
    assert!(kept.contains("shiny_new_field"), "backups={backups:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// Typing and idle saves must not re-serialize or rewrite the transcript.
#[test]
fn save_reuses_transcript_and_draft_edits_skip_main_file() {
    let (mut state, dir) = big_state("save-probe", 30, 200, 1500);
    let total: usize = state
        .chats
        .sessions
        .iter()
        .map(|s| s.messages.iter().map(|m| m.text.len()).sum::<usize>())
        .sum();
    let started = Instant::now();
    state.save();
    let first = started.elapsed();
    let stats = &state.store.save_stats;
    let (ser0, main0) = (stats.session_serializations.get(), stats.main_writes.get());
    let started = Instant::now();
    for _ in 0..5 {
        state.save();
    }
    let unchanged = started.elapsed() / 5;
    let started = Instant::now();
    for index in 0..5 {
        state.composer.draft = format!("typing {index}");
        state.save();
    }
    let draft_edit = started.elapsed() / 5;
    println!(
        "transcript={}KB first_save={first:?} unchanged_save={unchanged:?} draft_save={draft_edit:?}",
        total / 1024
    );
    let stats = &state.store.save_stats;
    assert_eq!(
        stats.session_serializations.get(),
        ser0,
        "transcript re-serialized"
    );
    assert_eq!(
        stats.main_writes.get(),
        main0,
        "main store rewritten for idle/draft saves"
    );
    assert!(stats.draft_writes.get() >= 5);
    assert!(
        unchanged < first / 4,
        "unchanged save should be cheap: {unchanged:?} vs {first:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn draft_survives_restart_via_sidecar_and_ignores_corruption() {
    let dir = fresh_dir("draft-sidecar");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.composer.draft = "unsent thought".into();
        state.composer.cursor = 6;
        state.save();
    }
    let state = State::new_with_data_dir(data.clone());
    assert_eq!(state.composer.draft, "unsent thought");
    assert_eq!(state.composer.cursor, 6);
    let _ = fs::write(data.join(DRAFT_FILE), "{broken");
    let state = State::new_with_data_dir(data.clone());
    assert!(state.composer.draft.is_empty() || state.composer.draft == "unsent thought");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn desktop_save_keeps_sessions_appended_by_ask() {
    let (mut desktop, mut ask, dir) = open_pair("ask-vs-desktop");
    let ask_id = push_session_with(&mut ask, "from ask");
    ask.save();
    let desktop_id = push_session_with(&mut desktop, "from desktop");
    desktop.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(ids.contains(&ask_id), "ask session was clobbered: {ids:?}");
    assert!(ids.contains(&desktop_id));
    assert!(desktop.chats.sessions.iter().any(|s| s.id == ask_id));
    assert_eq!(
        desktop.chats.sessions[desktop.active_index()].id,
        desktop_id,
        "active session must survive the merge"
    );
}

#[test]
fn ask_save_keeps_sessions_created_by_desktop() {
    let (mut desktop, mut ask, dir) = open_pair("desktop-vs-ask");
    let desktop_id = push_session_with(&mut desktop, "from desktop");
    desktop.save();
    let ask_id = push_session_with(&mut ask, "from ask");
    ask.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(
        ids.contains(&desktop_id) && ids.contains(&ask_id),
        "{ids:?}"
    );
}

#[test]
fn ask_save_does_not_overwrite_desktop_settings() {
    let (mut desktop, mut ask, dir) = open_pair("ask-settings");
    desktop.layout.sidebar_width = 333.0;
    desktop.app.theme_dark = !desktop.app.theme_dark;
    desktop.save();
    push_session_with(&mut ask, "from ask");
    ask.save();
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert!((reloaded.layout.sidebar_width - 333.0).abs() < f32::EPSILON);
    assert_eq!(reloaded.app.theme_dark, desktop.app.theme_dark);
    assert!(
        reloaded
            .chats
            .sessions
            .iter()
            .any(|s| s.title == "from ask")
    );
}

#[test]
fn external_edit_of_untouched_session_replaces_ours() {
    let (mut desktop, mut ask, _dir) = open_pair("external-edit");
    let id = push_session_with(&mut desktop, "shared");
    desktop.save();
    assert!(ask.ingest_external_sessions());
    if let Some(session) = ask.chats.sessions.iter_mut().find(|s| s.id == id) {
        session.messages.push(Msg::user("appended by ask"));
    }
    ask.save();
    assert!(desktop.ingest_external_sessions());
    let merged = desktop.chats.sessions.iter().find(|s| s.id == id);
    assert_eq!(merged.map(|s| s.messages.len()), Some(2));
}

#[test]
fn session_id_repair_never_steals_a_later_existing_id() {
    let dir = fresh_dir("session-id-collision");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut blank = state.chats.sessions[0].clone();
    blank.id.clear();
    blank.updated = 100;
    let mut existing = blank.clone();
    existing.id = "s1-100".into();
    existing.title = "Existing".into();
    state.chats.sessions = vec![blank, existing];
    state.chats.set_serial(0);
    state.ensure_session_ids();
    assert_eq!(state.chats.sessions[1].id, "s1-100");
    assert_ne!(state.chats.sessions[0].id, "s1-100");
    assert_ne!(state.chats.sessions[0].id, state.chats.sessions[1].id);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn polling_for_another_process_never_reads_the_store_on_the_ui_thread() {
    let (mut desktop, mut ask, _dir) = open_pair("poll-async");
    let id = push_session_with(&mut ask, "from the other process");
    ask.save();
    desktop.store.session_sync.reader = gated_store_read;
    assert!(
        !desktop.poll_external_sessions(),
        "the read is gated: nothing can have merged yet"
    );
    assert!(desktop.store.session_sync.read.is_some());
    assert!(desktop.has_pending_io());
    assert!(!desktop.chats.sessions.iter().any(|s| s.id == id));
    release(desktop.store.path.parent().expect("store dir"));
    wait_for(&mut desktop, |s| {
        s.chats.sessions.iter().any(|s| s.id == id)
    });
    assert!(desktop.store.session_sync.read.is_none());
    // The tree's git status read may still be in flight: it is real pending work, so wait for it.
    wait_for(&mut desktop, |s| !s.has_pending_io());
}

#[test]
fn a_save_before_the_poll_lands_merges_first_and_drops_the_stale_read() {
    let (mut desktop, mut ask, _dir) = open_pair("poll-vs-save");
    let id = push_session_with(&mut ask, "from the other process");
    ask.save();
    desktop.store.session_sync.reader = gated_store_read;
    desktop.poll_external_sessions();
    // The desktop writes before the poll's read returned: the save merges the other process's
    // session itself (it must not overwrite it), and the late read changes nothing.
    desktop.new_session();
    desktop.save();
    assert!(desktop.chats.sessions.iter().any(|s| s.id == id));
    release(desktop.store.path.parent().expect("store dir"));
    let count = desktop.chats.sessions.len();
    wait_for(&mut desktop, |s| s.store.session_sync.read.is_none());
    assert_eq!(desktop.chats.sessions.len(), count);
    let reloaded =
        State::new_with_data_dir(desktop.store.path.parent().expect("dir").to_path_buf());
    assert!(reloaded.chats.sessions.iter().any(|s| s.id == id));
}
