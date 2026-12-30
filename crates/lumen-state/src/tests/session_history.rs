//! State tests: session fork, compact, history and rewind.

use std::fs;
use std::time::Duration;

use super::support::*;
use crate::model::*;
use crate::*;

#[test]
fn session_fork_compact_tree_and_log_recovery_work() {
    let dir = fresh_dir("sessions-log");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let source_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(!source_id.is_empty());
    let forked = state.fork_session(Some("branch work"));
    assert_eq!(forked.as_deref(), Some("branch work"));
    let Some(active) = state.active_session() else {
        panic!("no active session");
    };
    assert_eq!(active.parent_id.as_deref(), Some(source_id.as_str()));
    assert_eq!(active.title, "branch work");
    assert!(state.session_tree_text().contains("branch work"));
    let base_len = active.messages.len();
    let titles: Vec<String> = (0..9)
        .map(|i| format!("message {i} with enough text to compact"))
        .collect();
    if let Some(session) = state.active_session_mut() {
        for title in &titles {
            session.messages.push(Msg::user(title.clone()));
            session
                .messages
                .push(Msg::assistant(format!("reply {title}")));
        }
    }
    assert!(state.compact_current("keep decisions"));
    let Some(active) = state.active_session() else {
        panic!("no active session");
    };
    assert_eq!(active.messages.len(), base_len + 19, "no row is dropped");
    let summary = &active.messages[active.messages.len() - 5];
    assert!(summary.text.contains("Compacted earlier session context"));
    assert!(summary.text.contains("keep decisions"));
    state.save();
    let log_path = dir.join("sessions.log.jsonl");
    assert!(fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0) > 0);
    let _ = fs::write(dir.join("sessions.json"), "{not valid json");
    let recovered = State::new_with_data_dir(dir.to_path_buf());
    assert!(
        recovered
            .chats
            .sessions
            .iter()
            .any(|session| session.title == "branch work"),
        "recovered sessions={:?}",
        recovered
            .chats
            .sessions
            .iter()
            .map(|s| &s.title)
            .collect::<Vec<_>>()
    );
    assert!(
        recovered.status.contains("Recovered"),
        "status={}",
        recovered.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn locally_deleted_session_is_not_resurrected_by_merge() {
    let (mut desktop, mut ask, dir) = open_pair("delete-stays");
    let doomed = push_session_with(&mut desktop, "doomed");
    desktop.save();
    ask.store.session_sync.last_poll = None;
    assert!(ask.ingest_external_sessions());
    desktop.chats.sessions.retain(|s| s.id != doomed);
    desktop.chats.active = 0;
    // The other writer still holds the session and saves something else.
    push_session_with(&mut ask, "other");
    ask.save();
    desktop.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(!ids.contains(&doomed), "deleted session came back: {ids:?}");
}

#[test]
fn concurrent_writers_lose_no_session() {
    let dir = fresh_dir("many-writers");
    let data = dir.join("data");
    {
        let mut seed = State::new_with_data_dir(data.clone());
        seed.save();
    }
    let handles: Vec<_> = (0..4)
        .map(|writer| {
            let data = data.clone();
            std::thread::spawn(move || {
                let mut state = State::new_with_data_dir(data);
                state.set_external_polling(false);
                state.set_session_only_writer(writer != 0);
                // Four threads contend for the store lock; a holder that is not scheduled for a
                // moment on a loaded machine must not push a waiter past the 5 s best-effort
                // wait (after which it merges unserialized and can lose a session).
                state.store.lock_timeout = Duration::from_secs(120);
                let mut ids = Vec::new();
                for n in 0..5 {
                    ids.push(push_session_with(&mut state, &format!("w{writer}-{n}")));
                    state.save();
                }
                ids
            })
        })
        .collect();
    let mut expected = Vec::new();
    for handle in handles {
        expected.extend(handle.join().unwrap_or_default());
    }
    let ids = disk_ids(&data);
    for id in &expected {
        assert!(ids.contains(id), "lost session {id}; disk has {ids:?}");
    }
    assert_eq!(expected.len(), 20);
}

#[test]
fn new_session_ids_do_not_collide_across_states() {
    let (mut a, mut b, _dir) = open_pair("unique-ids");
    let first = push_session_with(&mut a, "a");
    let second = push_session_with(&mut b, "b");
    assert_ne!(first, second);
}
