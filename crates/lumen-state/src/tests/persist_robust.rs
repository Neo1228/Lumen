//! The session store survives what real machines do to it: older builds, damaged or oversized
//! files, a process killed mid-write and several Lumen processes sharing one data dir.

use std::fs;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
    assert_eq!(state.sessions.len(), 2);
    assert_eq!(state.sessions[1].title, "Second");
    assert_eq!(
        state.approval_mode,
        ApprovalMode::Deny,
        "a deliberate non-default choice stays"
    );
    assert!(
        !has_note(&state, "reset"),
        "nothing was changed, so nothing is announced"
    );
    assert!(!state.theme_dark && state.vim_mode && state.format_on_save);
}

#[test]
fn a_stored_auto_approval_is_reset_to_ask_once_and_the_user_is_told() {
    let dir = fresh_dir("migrate-auto");
    let data = data_dir(&dir);
    let old = V3_FIXTURE.replace("\"approval\": \"deny\"", "\"approval\": \"auto\"");
    assert_ne!(old, V3_FIXTURE, "the fixture stores an approval mode");
    fs::write(data.join("sessions.json"), old).unwrap();
    let mut state = State::new_with_data_dir(data.clone());
    assert_eq!(state.approval_mode, ApprovalMode::Ask);
    assert!(has_note(&state, "Tool approvals were reset"));
    // The user's later choice sticks: it is written as a v4 store and never migrated again.
    state.set_approval_mode(ApprovalMode::Auto);
    state.flush_saves();
    let on_disk = fs::read_to_string(data.join("sessions.json")).unwrap();
    assert!(on_disk.contains("\"version\": 4"), "{}", &on_disk[..60]);
    let again = State::new_with_data_dir(data);
    assert_eq!(again.approval_mode, ApprovalMode::Auto);
    let notes = again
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
        // A 256 MiB read takes a moment even from cache; the bound only has to separate that from
        // a startup that stalls, and stays loose because the box may be running 64 tests at once.
        started.elapsed() < Duration::from_secs(30),
        "startup read the whole file"
    );
    assert!(
        names(&data).iter().any(|name| name.contains(".corrupt-")),
        "{:?}",
        names(&data)
    );
    assert!(has_note(&state, "past the 256 MiB"), "{}", state.status);
    assert!(!state.sessions.is_empty(), "a clean store was started");
}

const CHILD_DIR_VAR: &str = "LUMEN_CRASH_TEST_DIR";

/// The child half of the crash test: rewrite the store as fast as possible until killed.
#[test]
#[ignore = "run by a_killed_writer_leaves_the_previous_store_intact"]
fn crash_writer_child() {
    let Some(dir) = std::env::var_os(CHILD_DIR_VAR) else {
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
        let mut child = Command::new(&exe)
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
        assert!(!state.sessions.is_empty());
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

#[test]
fn several_processes_sharing_one_data_dir_lose_no_session() {
    let dir = fresh_dir("shared");
    let data = data_dir(&dir);
    // Seed the store so both start from the same sessions.
    drop(State::new_with_data_dir(data.clone()));
    let workers: Vec<_> = ["A", "B", "C"]
        .into_iter()
        .map(|tag| {
            let data = data.clone();
            std::thread::spawn(move || {
                let mut state = State::new_with_data_dir(data);
                // Many threads contend for the store lock in one process; give a holder that is
                // not scheduled for a moment the documented grace, not the 5 s best-effort wait.
                state.store.lock_timeout = Duration::from_secs(120);
                for index in 0..12 {
                    state.new_session();
                    state.handle_command(&format!("/rename {tag}-{index}"));
                    state.save();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("worker");
    }
    // One more writer after everyone finished: its save merges whatever it has not seen.
    let mut last = State::new_with_data_dir(data.clone());
    last.save();
    let reloaded = State::new_with_data_dir(data);
    let titles: Vec<&str> = reloaded.sessions.iter().map(|s| s.title.as_str()).collect();
    for tag in ["A", "B", "C"] {
        for index in 0..12 {
            let want = format!("{tag}-{index}");
            assert!(
                titles.contains(&want.as_str()),
                "lost {want}; have {titles:?}"
            );
        }
    }
    let mut ids: Vec<&str> = reloaded.sessions.iter().map(|s| s.id.as_str()).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(before, ids.len(), "duplicate session ids after merging");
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
