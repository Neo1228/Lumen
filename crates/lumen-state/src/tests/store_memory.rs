//! Peak memory of loading and saving a large store (50,000 messages of 400 bytes).
//!
//! The ignored probes are run one per process under `/usr/bin/time -l` (macOS) or
//! `/usr/bin/time -v` (Linux), which report the peak resident set of that process:
//!
//! ```text
//! LUMEN_PROBE_DIR=/tmp/p /usr/bin/time -l <test binary> --ignored --exact \
//!     tests::store_memory::probe_write_store --nocapture
//! ```
//!
//! `probe_idle` is the floor (harness plus an empty state); `probe_load_store` reads the store the
//! write probe made; the two `probe_save_*` probes save a fresh in-memory session and the two
//! `probe_load_then_save*` probes load the store and save it again (the first save after startup).
//!
//! Peak RSS in MiB, debug test binary, 24.4 MiB store (one session, 50,000 x 400 B messages):
//!
//! | probe | before | after |
//! | --- | --- | --- |
//! | `probe_idle` (floor) | 12.7 | 12.7 |
//! | `probe_load_store` | 65.1 | 41.2 |
//! | `probe_save_sync` | 123.3 | 73.5 |
//! | `probe_save_desktop` | 123.7 | 73.8 |
//! | `probe_load_then_save` | 112.6 | 66.0 |
//! | `probe_load_then_save_desktop` | 139.4 | 66.3 |
//!
//! Where it went: the load no longer holds the text next to the parsed sessions (`read.rs`), the
//! save no longer assembles the transcripts as one array and one pretty-printed string and, on the
//! first log record, a third copy (`stream.rs`), and a session is encoded into a buffer sized up
//! front (`encode_session`) instead of one that doubles. The load reads in chunks and parses each
//! session from a slice (`read.rs`), on worker threads when the store has several; `from_reader`
//! cost 140-150 ms for this store against 17 ms for `from_str`. `probe_parse_timing` (release
//! build) has the current numbers; a session over 64 MiB is still parsed as a stream.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::support::*;
use crate::model::{Msg, Session};
use crate::*;

const MESSAGES: usize = 50_000;
const MESSAGE_BYTES: usize = 400;

fn message(n: usize) -> Msg {
    message_of(n, MESSAGE_BYTES)
}

fn message_of(n: usize, bytes: usize) -> Msg {
    let mut text = format!("message {n}: ");
    while text.len() < bytes {
        text.push_str("lorem ipsum dolor sit amet, consectetur adipiscing elit ");
    }
    text.truncate(bytes);
    if n.is_multiple_of(2) {
        Msg::user(text)
    } else {
        Msg::assistant(text)
    }
}

fn long_session() -> Session {
    Session {
        id: "long-1".into(),
        parent_id: None,
        title: "Long session".into(),
        badge: "L".into(),
        badge_color: 1,
        messages: (0..MESSAGES).map(message).collect(),
        updated: 1_000,
        unread: false,
    }
}

fn probe_dir() -> PathBuf {
    std::env::var_os("LUMEN_PROBE_DIR").map_or_else(
        || std::env::temp_dir().join(format!("lumen-probe-{}", std::process::id())),
        PathBuf::from,
    )
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_idle() {
    let (_state, _dir) = fresh_state("probe-idle");
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_write_store() {
    let mut state = State::new_with_data_dir(probe_dir());
    state.sessions.push(long_session());
    state.save();
}

/// A 6.5 MB store of 60 sessions of short messages (many small strings, as a real history is),
/// for `probe_parse_timing`.
#[test]
#[ignore = "timing probe fixture; needs LUMEN_PROBE_DIR"]
fn probe_write_many_sessions() {
    let mut state = State::new_with_data_dir(probe_dir());
    for n in 0..60 {
        let mut session = long_session();
        session.id = format!("many-{n}");
        session.messages = (0..800).map(|m| message_of(m, 48)).collect();
        state.sessions.push(session);
    }
    state.save();
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_load_store() {
    let start = Instant::now();
    let state = State::new_with_data_dir(probe_dir());
    eprintln!(
        "probe_load_store: State::new_with_data_dir {:?}",
        start.elapsed()
    );
    let loaded = state
        .sessions
        .iter()
        .find(|session| session.id == "long-1")
        .map_or(0, |session| session.messages.len());
    eprintln!("probe_load_store: {loaded} messages");
    assert_eq!(loaded, MESSAGES);
}

/// The peak resident set of the previous load (`serde_json::from_reader` over the file), the
/// baseline `probe_load_store` is compared with.
#[test]
#[ignore = "memory probe; run one per process"]
fn probe_load_store_from_reader() {
    let file = fs::File::open(probe_dir().join("sessions.json")).ok();
    let parsed = file.and_then(|file| {
        serde_json::from_reader::<_, persist::Persisted>(std::io::BufReader::with_capacity(
            256 * 1024,
            file,
        ))
        .ok()
    });
    assert!(parsed.is_some_and(|p| !p.sessions.is_empty()));
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_save_sync() {
    let dir = fresh_dir("probe-save-sync");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.sessions.push(long_session());
    state.save();
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_save_desktop() {
    let dir = fresh_dir("probe-save-desktop");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.store.save_debounce = Duration::from_millis(1);
    state.sessions.push(long_session());
    state.save();
    assert!(wait_until(|| {
        state.tick();
        *state.save_status() == SaveStatus::Idle && !state.save_pending()
    }));
    assert!(fs::metadata(dir.join("data/sessions.json")).is_ok_and(|meta| meta.len() > 1_000_000));
}

/// Startup followed by the first save: the worst moment (every transcript is parsed, encoded once
/// for the store and, because the log has no checkpoint yet, once more for the log).
#[test]
#[ignore = "memory probe; run one per process"]
fn probe_load_then_save() {
    let mut state = State::new_with_data_dir(probe_dir());
    state.sessions[0].title = "touched".into();
    state.save();
}

#[test]
#[ignore = "memory probe; run one per process"]
fn probe_load_then_save_desktop() {
    let mut state = State::new_with_data_dir(probe_dir());
    state.store.save_debounce = Duration::from_millis(1);
    state.sessions[0].title = "touched".into();
    state.save();
    assert!(wait_until(|| {
        state.tick();
        *state.save_status() == SaveStatus::Idle && !state.save_pending()
    }));
}

/// Parse time of the store: whole text then `from_str`, the old `from_reader` stream, and the
/// chunked split parse the load uses now. Printed; run with `--release` for numbers that mean
/// anything.
#[test]
#[ignore = "timing probe; needs LUMEN_PROBE_DIR with a store"]
fn probe_parse_timing() {
    let path = probe_dir().join("sessions.json");
    let median = |mut runs: Vec<Duration>| {
        runs.sort();
        runs[runs.len() / 2]
    };
    let mut text_runs = Vec::new();
    let mut stream_runs = Vec::new();
    let mut reader_runs = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        let parsed = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<persist::Persisted>(&text).ok());
        text_runs.push(start.elapsed());
        assert!(parsed.is_some());
        let start = Instant::now();
        let parsed = fs::File::open(&path).ok().and_then(|file| {
            serde_json::from_reader::<_, persist::Persisted>(std::io::BufReader::with_capacity(
                256 * 1024,
                file,
            ))
            .ok()
        });
        reader_runs.push(start.elapsed());
        assert!(parsed.is_some());
        let start = Instant::now();
        let parsed = persist::read_persisted(&path);
        stream_runs.push(start.elapsed());
        assert!(parsed.is_some());
    }
    eprintln!(
        "parse median: read_to_string+from_str {:?}, from_reader {:?}, split parse {:?}",
        median(text_runs),
        median(reader_runs),
        median(stream_runs)
    );
}
