//! Saving through failures: cold transcripts, read-only folders, refused encodes and what a
//! killed process leaves behind.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lumen_common::testutil::TestDir;
use lumen_core::session::{Msg, Session};

use crate::State;
use crate::persist::{SaveStatus, read_persisted};

fn data_dir(tag: &str) -> (TestDir, PathBuf) {
    let root = TestDir::with_prefix("lumen-persist-edge", tag);
    let data = root.join("data");
    std::fs::create_dir_all(&data).expect("dir");
    (root, data)
}

/// A state holding a long idle session next to the active one, saved.
fn with_long_session(data: &Path) -> State {
    let mut state = State::new_with_data_dir(data.to_path_buf());
    let mut long: Session = state.sessions()[0].clone();
    long.id = "long-1".into();
    long.messages = (0..60).map(|n| Msg::user(format!("message {n}"))).collect();
    long.updated = 1_000;
    state.raw().sessions.push(long);
    state.save();
    state
}

fn stored_messages(data: &Path, id: &str) -> usize {
    read_persisted(&data.join("sessions.json"))
        .and_then(|store| store.sessions.into_iter().find(|session| session.id == id))
        .map_or(0, |session| session.messages.len())
}

#[cfg(unix)]
fn mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
}

#[cfg(unix)]
#[test]
fn a_failed_write_keeps_a_cold_transcript() {
    let (_root, data) = data_dir("cold-failed");
    let mut state = with_long_session(&data);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    mode(&data, 0o500);
    state.raw().sessions[0].title = "while read-only".into();
    state.save();
    mode(&data, 0o700);
    assert!(state.is_cold("long-1"), "still known to be on disk");
    state.raw().sessions[0].title = "writable again".into();
    state.save();
    assert_eq!(stored_messages(&data, "long-1"), 60);
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_is_a_failure_not_another_window() {
    let (_root, data) = data_dir("read-only");
    let mut state = State::new_with_data_dir(data.clone());
    state.defer_saves();
    let _ = std::fs::remove_file(data.join(lumen_core::paths::SESSIONS_LOCK_FILE));
    mode(&data, 0o500);
    state.raw().sessions[0].title = "unsaved".into();
    state.save_now();
    let status = state.save_status().clone();
    mode(&data, 0o700);
    assert!(matches!(status, SaveStatus::Failed(_)), "{status:?}");
}

/// A save that could not be encoded must not count as seen: the next journal line would
/// leave its changes out.
#[test]
fn a_refused_save_is_forgotten() {
    let (_root, data) = data_dir("refused");
    let mut state = with_long_session(&data);
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    // Neither copy of the cold transcript can be read, so a compaction is refused.
    std::fs::remove_dir_all(data.join(crate::persist::cold::SPILL_DIR)).expect("spills");
    std::fs::remove_file(data.join("sessions.json")).expect("store");
    let grown = "x".repeat(2 * 1024 * 1024);
    state.raw().sessions[0].messages.push(Msg::user(grown));
    state.save();
    assert!(matches!(state.save_status(), SaveStatus::Failed(_)));
    assert_eq!(state.store.sessions_cache.borrow().list_fingerprint(), None);
    assert!(state.is_cold("long-1"));
}

/// After a snapshot is written the cache does not keep a second copy of a large history, and
/// what it let go can still be written again and moved out of memory.
#[test]
fn a_written_snapshot_does_not_stay_in_memory_twice() {
    let (_root, data) = data_dir("released");
    let mut state = State::new_with_data_dir(data.clone());
    let proto = state.sessions()[0].clone();
    for n in 0..12 {
        let mut session = proto.clone();
        session.id = format!("big-{n}");
        session.messages = vec![Msg::user("x".repeat(4 * 1024 * 1024))];
        session.updated = 1_000;
        state.raw().sessions.push(session);
    }
    state.save();
    let held = state.store.sessions_cache.borrow().resident_bytes();
    assert!(held <= crate::persist::KEEP_BLOB_BYTES, "{held} bytes held");
    // The next snapshot still carries every transcript whole.
    state.raw().sessions[0].messages = vec![Msg::user("y".repeat(2 * 1024 * 1024))];
    state.save();
    for n in 0..12 {
        assert_eq!(stored_messages(&data, &format!("big-{n}")), 1, "big-{n}");
    }
    let evicted = state.evict_cold_transcripts(1, 60);
    assert_eq!(evicted, 12, "released sessions can still leave memory");
}

/// Files under `dir` whose bytes hold `text`.
fn holding(dir: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(holding(&path, text));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(text))
        {
            found.push(path);
        }
    }
    found
}

/// Once a delete cannot be undone, its text is in neither the store, the journal nor the
/// journal before it.
#[test]
fn a_purged_chat_leaves_the_store_and_both_journals() {
    let (_root, data) = data_dir("purge");
    let mut state = State::new_with_data_dir(data.clone());
    let proto = state.sessions()[0].clone();
    for (id, text) in [
        ("kept", "k".repeat(700 * 1024)),
        ("doomed", "the-secret-words".into()),
    ] {
        let mut session = proto.clone();
        session.id = id.into();
        session.messages = vec![Msg::user(text)];
        state.raw().sessions.push(session);
    }
    state.save();
    // A second snapshot leaves the first journal behind as the previous one.
    state.raw().sessions[1]
        .messages
        .push(Msg::user("g".repeat(1_100_000)));
    state.save();
    let index = state
        .sessions()
        .iter()
        .position(|session| session.id == "doomed")
        .expect("doomed");
    state.delete_session_now(index, false);
    state.save();
    assert!(
        !holding(&data, "the-secret-words").is_empty(),
        "undo still possible"
    );

    state.purge_deleted_chats(false);
    state.flush_saves();
    assert_eq!(holding(&data, "the-secret-words"), Vec::<PathBuf>::new());
    assert_eq!(stored_messages(&data, "kept"), 2, "the rest is whole");
}

/// The copies kept for recovery lose the purged chat's record and nothing else.
#[test]
fn a_purged_chat_leaves_the_recovery_copies_and_the_others_stay() {
    let (_root, data) = data_dir("purge-copies");
    let mut state = State::new_with_data_dir(data.clone());
    let proto = state.sessions()[0].clone();
    let mut doomed = proto.clone();
    doomed.id = "doomed".into();
    doomed.messages = vec![Msg::user("the-secret-words")];
    state.raw().sessions.push(doomed);
    state.save();

    let record = |id: &str, text: &str| serde_json::json!({"id": id, "messages": [{"text": text}], "title": "t"});
    // A newer build's backup, pretty, with a chat no other file holds.
    let backup = data.join("sessions.json.v9.bak");
    let whole = serde_json::json!({"version": 9, "extra": "kept-field", "sessions": [
        record("doomed", "the-secret-words"),
        record("orphan", "orphan-words"),
        record("doomed", "the-secret-words again"),
    ]});
    std::fs::write(&backup, serde_json::to_string_pretty(&whole).expect("json")).expect("bak");
    // A damaged store cut off inside the deleted chat, and one cut off inside it with a
    // broken quote before the next chat.
    let torn = data.join("sessions.json.corrupt-1");
    std::fs::write(
        &torn,
        format!(
            "{{\"version\":4,\"sessions\":[{},{{\"id\":\"doomed\",\"messages\":[{{\"text\":\"the-secret-wor",
            record("orphan", "orphan-words")
        ),
    )
    .expect("torn");
    let broken = data.join("sessions.json.corrupt-2");
    std::fs::write(
        &broken,
        format!(
            "{{\"sessions\":[{{\"id\":\"doomed\",\"messages\":[{{\"text\":\"the-secret-words}}]}},{}]}}",
            record("orphan", "orphan-words")
        ),
    )
    .expect("broken");
    let journal = data.join("sessions.log.jsonl.corrupt-1");
    std::fs::write(
        &journal,
        format!(
            "{{\"delta\":{{\"upsert\":[{}]}}}}\n{{\"delta\":{{\"upsert\":[{}]}}}}\n",
            record("doomed", "the-secret-words"),
            record("orphan", "orphan-words")
        ),
    )
    .expect("journal");
    let temp = data.join("sessions.json.tmp-999999-0");
    std::fs::copy(data.join("sessions.json"), &temp).expect("temp");

    let index = state
        .sessions()
        .iter()
        .position(|session| session.id == "doomed")
        .expect("doomed");
    state.delete_session_now(index, false);
    state.purge_deleted_chats(false);
    state.flush_saves();

    assert_eq!(holding(&data, "the-secret-wor"), Vec::<PathBuf>::new());
    let mut others = holding(&data, "orphan-words");
    others.sort();
    let mut wanted = vec![backup.clone(), torn, broken, journal];
    wanted.sort();
    assert_eq!(others, wanted);
    assert!(
        !temp.exists(),
        "a killed save's copy of a store that was since rewritten"
    );
    let backup: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&backup).expect("bak")).expect("still valid");
    assert_eq!(backup["extra"], "kept-field");
    assert_eq!(
        backup["sessions"],
        serde_json::json!([record("orphan", "orphan-words")])
    );
}

#[test]
fn temp_files_of_a_killed_save_are_swept_after_a_day() {
    let (_root, data) = data_dir("temps");
    let old = data.join("sessions.json.tmp-999999-0");
    let fresh = data.join("sessions.json.tmp-999999-1");
    let journal = data.join(format!(
        "{}.tmp-999999-2",
        lumen_core::paths::SESSIONS_LOG_FILE
    ));
    let other = data.join("notes.tmp-999999-0");
    let yesterday = SystemTime::now() - Duration::from_secs(25 * 60 * 60);
    for path in [&old, &fresh, &journal, &other] {
        std::fs::write(path, "half").expect("write");
        if path != &fresh {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(yesterday))
                .expect("age");
        }
    }
    drop(State::new_with_data_dir(data.clone()));
    assert!(!old.exists() && !journal.exists());
    assert!(fresh.exists(), "may be a write in flight");
    assert!(other.exists(), "not a store file");
}
