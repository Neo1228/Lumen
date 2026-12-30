//! The session store survives what real machines do to it: older builds, damaged or oversized
//! files, a process killed mid-write and several Lumen processes sharing one data dir.

use std::fs;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::support::*;
use crate::*;

const V3_FIXTURE: &str = include_str!("golden/store_v3.json");

fn data_dir(dir: &Path) -> PathBuf {
    let data = dir.join("data");
    fs::create_dir_all(&data).unwrap();
    data
}

fn names(data: &Path) -> Vec<String> {
    fs::read_dir(data)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn has_note(state: &State, needle: &str) -> bool {
    state
        .chats
        .sessions
        .iter()
        .flat_map(|session| &session.messages)
        .any(|msg| msg.role == RoleKind::System && msg.text.contains(needle))
}

#[test]
fn a_v3_store_loads_every_field_and_keeps_an_explicit_approval_choice() {
    let dir = fresh_dir("migrate-v3");
    let data = data_dir(&dir);
    fs::write(data.join("sessions.json"), V3_FIXTURE).unwrap();
    let state = State::new_with_data_dir(data);
    assert_eq!(state.chats.sessions.len(), 2);
    assert_eq!(state.chats.sessions[1].title, "Second");
    assert_eq!(
        state.chat.approval_mode,
        ApprovalMode::Deny,
        "a deliberate non-default choice stays"
    );
    assert!(
        !has_note(&state, "reset"),
        "nothing was changed, so nothing is announced"
    );
    assert!(!state.app.theme_dark && state.code.vim_mode && state.code.format_on_save);
}

#[test]
fn a_stored_auto_approval_is_reset_to_ask_once_and_the_user_is_told() {
    let dir = fresh_dir("migrate-auto");
    let data = data_dir(&dir);
    let old = V3_FIXTURE.replace("\"approval\": \"deny\"", "\"approval\": \"auto\"");
    assert_ne!(old, V3_FIXTURE, "the fixture stores an approval mode");
    fs::write(data.join("sessions.json"), old).unwrap();
    let mut state = State::new_with_data_dir(data.clone());
    assert_eq!(state.chat.approval_mode, ApprovalMode::Ask);
    assert!(has_note(&state, "Tool approvals were reset"));
    // The user's later choice sticks: it is written as a v4 store and never migrated again.
    state.set_approval_mode(ApprovalMode::Auto);
    state.flush_saves();
    let on_disk = fs::read_to_string(data.join("sessions.json")).unwrap();
    assert!(on_disk.contains("\"version\": 4"), "{}", &on_disk[..60]);
    let again = State::new_with_data_dir(data);
    assert_eq!(again.chat.approval_mode, ApprovalMode::Auto);
    let notes = again
        .chats
        .sessions
        .iter()
        .flat_map(|session| &session.messages)
        .filter(|msg| msg.text.contains("Tool approvals were reset"))
        .count();
    assert_eq!(notes, 1, "the note was written once and not repeated");
}

#[test]
fn an_unreadable_store_is_set_aside_not_overwritten_and_the_user_is_told() {
    let dir = fresh_dir("quarantine");
    let data = data_dir(&dir);
    let damaged = "{\"sessions\": [{\"title\": \"precious";
    fs::write(data.join("sessions.json"), damaged).unwrap();
    let state = State::new_with_data_dir(data.clone());
    let kept: Vec<String> = names(&data)
        .into_iter()
        .filter(|name| name.contains(".corrupt-"))
        .collect();
    assert_eq!(kept.len(), 1, "{:?}", names(&data));
    assert_eq!(
        fs::read_to_string(data.join(&kept[0])).unwrap(),
        damaged,
        "the bytes are kept"
    );
    assert!(state.status.contains(&kept[0]) || has_note(&state, &kept[0]));
    assert!(
        has_note(&state, "could not be read"),
        "the notice is in the transcript"
    );
    // A second damaged store does not overwrite the first quarantine.
    drop(state);
    fs::write(data.join("sessions.json"), "{also broken").unwrap();
    let _again = State::new_with_data_dir(data.clone());
    let kept_now = names(&data)
        .into_iter()
        .filter(|n| n.contains(".corrupt-"))
        .count();
    assert_eq!(kept_now, 2);
}

#[test]
fn an_oversized_store_is_never_read_into_memory() {
    let dir = fresh_dir("oversize");
    let data = data_dir(&dir);
    // Sparse: costs nothing on disk, but claims more than the cap.
    let file = fs::File::create(data.join("sessions.json")).unwrap();
    file.set_len(persist::MAX_STORE_BYTES + 1).unwrap();
    drop(file);
    let started = Instant::now();
    let state = State::new_with_data_dir(data.clone());
    assert!(
        // A 2 GiB read takes a while even from cache; the bound only has to separate that from
        // a startup that stalls, and stays loose because the box may be running 64 tests at once.
        started.elapsed() < Duration::from_secs(30),
        "startup read the whole file"
    );
    assert!(
        names(&data).iter().any(|name| name.contains(".corrupt-")),
        "{:?}",
        names(&data)
    );
    assert!(has_note(&state, "past the 2048 MiB"), "{}", state.status);
    assert!(
        !state.chats.sessions.is_empty(),
        "a clean store was started"
    );
}

/// Lowers the sensible store size on this thread until dropped.
struct SmallStore;

impl SmallStore {
    fn new() -> Self {
        persist::TEST_SENSIBLE_BYTES.set(Some(16 * 1024));
        Self
    }
}

impl Drop for SmallStore {
    fn drop(&mut self) {
        persist::TEST_SENSIBLE_BYTES.set(None);
    }
}

#[test]
fn a_store_past_the_sensible_size_still_loads_from_snapshot_and_from_journal() {
    let _small = SmallStore::new();
    let dir = fresh_dir("large-own-store");
    let data = data_dir(&dir);
    let mut state = State::new_with_data_dir(data.clone());
    for round in 0..4 {
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.title = format!("large-{round}");
            session.messages.push(Msg::user("x".repeat(8 * 1024)));
        }
        state.save();
    }
    let saved: Vec<String> = state.chats.sessions.iter().map(|s| s.id.clone()).collect();
    drop(state);
    let size = fs::metadata(data.join("sessions.json")).unwrap().len();
    assert!(size > 2 * 16 * 1024, "{size}");

    let reloaded = State::new_with_data_dir(data.clone());
    let ids: Vec<String> = reloaded
        .chats
        .sessions
        .iter()
        .map(|s| s.id.clone())
        .collect();
    assert_eq!(ids, saved);
    drop(reloaded);
    assert!(!names(&data).iter().any(|name| name.contains(".corrupt-")));

    // The journal's full checkpoint is one line past the sensible size: it is not skipped.
    fs::remove_file(data.join("sessions.json")).unwrap();
    let recovered = State::new_with_data_dir(data);
    let ids: Vec<String> = recovered
        .chats
        .sessions
        .iter()
        .map(|s| s.id.clone())
        .collect();
    assert_eq!(ids, saved);
}

const CHILD_DIR_VAR: &str = "LUMEN_CRASH_TEST_DIR";

/// The child half of the crash test: rewrite the store as fast as possible until killed.
#[test]
#[ignore = "run by a_killed_writer_leaves_the_previous_store_intact"]
fn crash_writer_child() {
    let Some(dir) = lumen_common::proc::login_env::var_os(CHILD_DIR_VAR) else {
        return;
    };
    let mut state = State::new_with_data_dir(PathBuf::from(dir));
    let filler = "x".repeat(40_000);
    for round in 0..u64::MAX {
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.title = format!("round-{round}");
            session.messages.push(Msg::user(filler.clone()));
        }
        state.save();
    }
}

#[test]
fn a_killed_writer_leaves_the_previous_store_intact() {
    let dir = fresh_dir("crash");
    let data = data_dir(&dir);
    let store = data.join("sessions.json");
    let exe = std::env::current_exe().unwrap();
    let mut seen_rounds = 0;
    for attempt in 0..6u64 {
        let mut child = lumen_common::proc::command(&exe)
            .args([
                "--ignored",
                "--exact",
                "tests::persist_robust::crash_writer_child",
                "--nocapture",
            ])
            .env(CHILD_DIR_VAR, &data)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the writer");
        // Let it get going (a loaded machine starts a process slowly), then let it write on for a
        // varying moment so the kill lands at different points of a write.
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
            let written = fs::read_to_string(&store)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|json| json["sessions"].as_array().map(Vec::len))
                .unwrap_or(0);
            if written > 2 + attempt as usize {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(7 * attempt + 3));
        child.kill().expect("kill the writer");
        let _ = child.wait();
        let text = fs::read_to_string(&store).expect("the store exists");
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|err| panic!("attempt {attempt}: the store is torn: {err}"));
        let sessions = parsed["sessions"].as_array().map_or(0, Vec::len);
        assert!(sessions >= 1);
        seen_rounds = seen_rounds.max(sessions);
        // And the next start reads it like any other store.
        let state = State::new_with_data_dir(data.clone());
        assert!(!state.chats.sessions.is_empty());
        assert!(
            !names(&data).iter().any(|name| name.contains(".corrupt-")),
            "attempt {attempt}: a killed write must not look like corruption"
        );
    }
    assert!(
        seen_rounds > 3,
        "the writer made progress ({seen_rounds} sessions)"
    );
    // Leftover temp files from the killed writes are harmless but must not pile up unboundedly.
    let tmp = names(&data)
        .iter()
        .filter(|name| name.contains(".tmp-"))
        .count();
    assert!(tmp <= 12, "{tmp} temp files");
}

#[cfg(unix)]
#[test]
fn the_store_and_its_directory_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fresh_dir("perm");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.save();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&data), 0o700);
    assert_eq!(mode(&data.join("sessions.json")), 0o600);
    let _ = std::io::stdout().flush();
}
