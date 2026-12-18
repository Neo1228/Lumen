//! Store tests: caps, persistence, restore and daemon probing.

use super::*;
use crate::testutil::temp_dir;

fn snapshot(tab_id: &str, updated_unix: u64) -> TerminalSnapshot {
    TerminalSnapshot {
        tab_id: tab_id.to_string(),
        cwd: "/tmp".to_string(),
        rows: 24,
        cols: 80,
        scrollback: vec!["hello".to_string()],
        cursor: (0, 0),
        source: "live".to_string(),
        pid: None,
        daemon_socket: String::new(),
        updated_unix,
    }
}

#[test]
fn store_path_is_terminals_json() {
    let dir = Path::new("/tmp/lumen-data");
    assert_eq!(store_path(dir), dir.join("terminals.json"));
}

#[test]
fn load_missing_and_corrupt_returns_default() {
    let dir = temp_dir("load");
    let nested = dir.join("missing");
    assert!(load(&nested).snapshots.is_empty());

    assert!(fs::write(store_path(&dir), "{not valid json").is_ok());
    assert!(load(&dir).snapshots.is_empty());

    assert!(fs::write(store_path(&dir), "{\"snapshots\":\"bad\"}").is_ok());
    assert!(load(&dir).snapshots.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_keeps_a_non_utf8_store_as_corrupt_copy() {
    let dir = temp_dir("non-utf8");
    assert!(fs::write(store_path(&dir), [0xff, 0xfe, 0x00]).is_ok());
    assert!(load(&dir).snapshots.is_empty());
    let kept = fs::read(lumen_core::fsutil::corrupt_copy_path(&store_path(&dir)));
    assert_eq!(kept.ok(), Some(vec![0xff, 0xfe, 0x00]));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_rejects_oversized_store() {
    let dir = temp_dir("oversized");
    let mut body = "{".to_string();
    body.push_str(&" ".repeat((MAX_STORE_BYTES + 8) as usize));
    body.push_str("\"snapshots\":[]}");
    assert!(fs::write(store_path(&dir), body).is_ok());
    assert!(load(&dir).snapshots.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn upsert_caps_snapshots_scrollback_and_line_length() {
    let mut store = TerminalStore::default();
    let mut lines: Vec<String> = (0..600).map(|index| format!("line-{index:03}")).collect();
    lines.push(format!("\x1b[31m{}\x1b[0m", "x".repeat(1_000)));

    for index in 0..10u64 {
        upsert_live(
            &mut store,
            LiveTerminal {
                tab_id: &format!("tab-{index}"),
                cwd: "/tmp/project",
                rows: 24,
                cols: 80,
                lines: &lines,
                cursor: (3, 4),
                pid: Some(100 + index as u32),
                now_unix: 1_000 + index,
            },
        );
    }

    assert_eq!(store.snapshots.len(), MAX_SNAPSHOTS);
    assert_eq!(
        store.snapshots.first().map(|item| item.tab_id.as_str()),
        Some("tab-2")
    );
    assert_eq!(
        store.snapshots.last().map(|item| item.tab_id.as_str()),
        Some("tab-9")
    );

    if let Some(snapshot) = store.snapshots.last() {
        assert_eq!(snapshot.source, "live");
        assert_eq!(snapshot.cursor, (3, 4));
        assert_eq!(snapshot.pid, Some(109));
        assert_eq!(snapshot.daemon_socket, "");
        assert_eq!(snapshot.scrollback.len(), MAX_SCROLLBACK_LINES);
        assert_eq!(
            snapshot.scrollback.first().map(String::as_str),
            Some("line-101")
        );
        let expected_long = "x".repeat(MAX_LINE_CHARS);
        assert_eq!(
            snapshot.scrollback.last().map(String::as_str),
            Some(expected_long.as_str())
        );
    }

    upsert_live(
        &mut store,
        LiveTerminal {
            tab_id: "tab-9",
            cwd: "/tmp/renamed",
            rows: 40,
            cols: 120,
            lines: &["fresh".to_string()],
            cursor: (0, 0),
            pid: None,
            now_unix: 2_000,
        },
    );
    assert_eq!(store.snapshots.len(), MAX_SNAPSHOTS);
    let matches: Vec<&TerminalSnapshot> = store
        .snapshots
        .iter()
        .filter(|item| item.tab_id == "tab-9")
        .collect();
    assert_eq!(matches.len(), 1);
    if let Some(snapshot) = matches.first() {
        assert_eq!(snapshot.cwd, "/tmp/renamed");
        assert_eq!(snapshot.rows, 40);
        assert_eq!(snapshot.cols, 120);
        assert_eq!(snapshot.scrollback, vec!["fresh".to_string()]);
        assert_eq!(snapshot.updated_unix, 2_000);
    }
}

#[test]
fn save_and_load_roundtrip_caps_and_normalizes() {
    let dir = temp_dir("roundtrip");
    let mut store = TerminalStore::default();
    for index in 0..10u64 {
        store.snapshots.push(snapshot(
            &format!("tab-{index}"),
            10u64.saturating_sub(index),
        ));
    }
    if let Some(first) = store.snapshots.first_mut() {
        first.scrollback = (0..600)
            .map(|index| format!("\x1b[32mline-{index}\x1b[0m"))
            .collect();
    }
    assert!(save(&store, &dir).is_ok());

    let text = fs::read_to_string(store_path(&dir)).unwrap_or_default();
    assert!(text.contains('\n'), "pretty json should have newlines");
    assert!(text.contains("\"snapshots\""));

    let loaded = load(&dir);
    assert_eq!(loaded.snapshots.len(), MAX_SNAPSHOTS);
    assert!(loaded.snapshots.iter().all(|item| item.tab_id != "tab-8"));
    assert!(loaded.snapshots.iter().all(|item| item.tab_id != "tab-9"));
    assert!(loaded.snapshots.iter().any(|item| item.tab_id == "tab-0"));
    if let Some(snapshot) = loaded.snapshots.iter().find(|item| item.tab_id == "tab-0") {
        assert_eq!(snapshot.scrollback.len(), MAX_SCROLLBACK_LINES);
        assert_eq!(
            snapshot.scrollback.first().map(String::as_str),
            Some("line-100")
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_dedupes_tab_ids_keeping_newest() {
    let dir = temp_dir("dedupe");
    let mut older = snapshot("tab", 10);
    older.cwd = "/old".to_string();
    let mut newer = snapshot("tab", 20);
    newer.cwd = "/new".to_string();
    let mut empty_id = snapshot("  ", 30);
    empty_id.cwd = "/ignored".to_string();
    let body = serde_json::json!({ "snapshots": [older, newer, empty_id] });
    assert!(fs::write(store_path(&dir), body.to_string()).is_ok());
    let loaded = load(&dir);
    assert_eq!(loaded.snapshots.len(), 1);
    assert_eq!(loaded.snapshots[0].cwd, "/new");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn restore_marks_stopped_when_no_daemon() {
    let dir = temp_dir("restore");
    let mut store = TerminalStore::default();
    let lines = vec!["keep me".to_string()];
    upsert_live(
        &mut store,
        LiveTerminal {
            tab_id: "tab-live",
            cwd: "/tmp/project",
            rows: 30,
            cols: 100,
            lines: &lines,
            cursor: (5, 7),
            pid: Some(std::process::id()),
            now_unix: 42,
        },
    );
    if let Some(snapshot) = store.snapshots.first_mut() {
        snapshot.daemon_socket = dir.join("missing.sock").to_string_lossy().into_owned();
    }
    assert!(save(&store, &dir).is_ok());

    let restored = restore_all(&dir);
    assert_eq!(restored.len(), 1);
    if let Some(snapshot) = restored.first() {
        assert_eq!(snapshot.source, "restored-stopped");
        assert_eq!(snapshot.pid, None);
        assert_eq!(snapshot.daemon_socket, "");
        assert_eq!(snapshot.cwd, "/tmp/project");
        assert_eq!(snapshot.cursor, (5, 7));
        assert_eq!(snapshot.scrollback, lines);
        assert_eq!(snapshot.rows, 30);
        assert_eq!(snapshot.cols, 100);
    }

    let persisted = load(&dir);
    assert_eq!(
        persisted
            .snapshots
            .first()
            .map(|snapshot| snapshot.source.as_str()),
        Some("restored-stopped")
    );
    assert_eq!(
        persisted
            .snapshots
            .first()
            .and_then(|snapshot| snapshot.pid),
        None
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn restore_keeps_daemon_source_only_when_socket_connects() {
    use std::os::unix::net::UnixListener;

    let dir = crate::testutil::short_temp_dir();
    let socket_path = dir.join("d.sock");
    let listener = UnixListener::bind(&socket_path);
    assert!(listener.is_ok(), "bind test socket");
    let listener = listener.ok();

    let mut store = TerminalStore::default();
    upsert_live(
        &mut store,
        LiveTerminal {
            tab_id: "tab-daemon",
            cwd: "/tmp/project",
            rows: 24,
            cols: 80,
            lines: &[],
            cursor: (0, 0),
            pid: None,
            now_unix: 50,
        },
    );
    if let Some(snapshot) = store.snapshots.first_mut() {
        snapshot.source = "daemon".to_string();
        snapshot.daemon_socket = socket_path.to_string_lossy().into_owned();
    }
    assert!(save(&store, &dir).is_ok());

    let restored = restore_all(&dir);
    assert_eq!(
        restored.first().map(|snapshot| snapshot.source.as_str()),
        Some("daemon")
    );

    drop(listener);
    let _ = fs::remove_file(&socket_path);
    let restored = restore_all(&dir);
    assert_eq!(
        restored.first().map(|snapshot| snapshot.source.as_str()),
        Some("restored-stopped")
    );
    assert_eq!(restored.first().and_then(|snapshot| snapshot.pid), None);
    assert_eq!(
        restored
            .first()
            .map(|snapshot| snapshot.daemon_socket.as_str()),
        Some("")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn is_pid_alive_detects_current_process_and_rejects_absurd_pid() {
    use crate::testutil::is_pid_alive;
    assert!(is_pid_alive(std::process::id()));
    assert!(!is_pid_alive(0));
    assert!(!is_pid_alive(u32::MAX));
    assert!(!is_pid_alive(u32::MAX - 1));
}

#[test]
#[cfg(unix)]
fn saved_store_is_owner_readable_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("mode");
    let mut store = TerminalStore::default();
    store.snapshots.push(snapshot("tab", 1));
    assert!(save(&store, &dir).is_ok());
    let mode = fs::metadata(store_path(&dir))
        .map(|meta| meta.permissions().mode() & 0o777)
        .unwrap_or(0);
    assert_eq!(mode, 0o600);
    // A second save replaces the file and keeps the mode.
    assert!(save(&store, &dir).is_ok());
    let leftovers = fs::read_dir(&dir)
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    assert_eq!(leftovers, 1, "no temp files may remain after a save");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_store_is_preserved_once_before_the_next_save_overwrites_it() {
    let dir = temp_dir("corrupt-copy");
    let path = store_path(&dir);
    assert!(fs::write(&path, "{broken").is_ok());
    assert!(load(&dir).snapshots.is_empty());
    let copy = lumen_core::fsutil::corrupt_copy_path(&path);
    assert_eq!(fs::read_to_string(&copy).ok().as_deref(), Some("{broken"));
    // The first copy wins: a later, different corrupt file does not replace it.
    assert!(fs::write(&path, "{other").is_ok());
    assert!(load(&dir).snapshots.is_empty());
    assert_eq!(fs::read_to_string(&copy).ok().as_deref(), Some("{broken"));
    // A missing file is not corruption.
    let _ = fs::remove_dir_all(&dir);
    let empty = temp_dir("no-corrupt-copy");
    assert!(load(&empty).snapshots.is_empty());
    assert!(!lumen_core::fsutil::corrupt_copy_path(&store_path(&empty)).exists());
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn within_returns_fast_answers_and_gives_up_on_slow_ones() {
    assert_eq!(within(Duration::from_secs(60), || 7), Some(7));
    // The worker parks until the test releases it, so `within` can only give up, never race it.
    let (release, parked) = mpsc::channel::<()>();
    let slow = within(Duration::from_millis(50), move || {
        let _ = parked.recv();
        1
    });
    assert_eq!(slow, None);
    let _ = release.send(());
}

#[test]
fn daemon_reachable_rejects_blank_and_non_socket_paths() {
    let dir = temp_dir("not-a-socket");
    assert!(!daemon_reachable(&dir, ""));
    assert!(!daemon_reachable(&dir, "   "));
    let file = dir.join("plain");
    assert!(fs::write(&file, b"x").is_ok());
    assert!(!daemon_reachable(&dir, &file.to_string_lossy()));
    assert!(!daemon_reachable(
        &dir,
        &dir.join("missing.sock").to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sanitize_lines_caps_lines_and_line_length() {
    let raw: Vec<String> = (0..600)
        .map(|index| format!("\x1b[31m{index:04}-{}\x1b[0m", "y".repeat(600)))
        .collect();
    let cleaned = sanitize_lines(&raw);
    assert_eq!(cleaned.len(), MAX_SCROLLBACK_LINES);
    assert!(
        cleaned
            .iter()
            .all(|line| line.chars().count() == MAX_LINE_CHARS)
    );
    assert!(
        cleaned
            .first()
            .is_some_and(|line| line.starts_with("0100-y"))
    );
    assert!(
        cleaned
            .last()
            .is_some_and(|line| line.starts_with("0599-y"))
    );
    assert!(sanitize_lines(&[]).is_empty());
}

#[test]
#[cfg(unix)]
fn daemon_socket_must_be_a_private_socket_owned_by_the_data_dir_owner() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let dir = crate::testutil::short_temp_dir();
    let socket_path = dir.join("trusted.sock");
    let listener = UnixListener::bind(&socket_path).expect("bind");
    assert!(daemon_reachable(&dir, &socket_path.to_string_lossy()));
    assert!(socket_is_trusted(&dir, &socket_path));

    // A socket another local user could write to is not a private capability.
    let mut perms = fs::metadata(&socket_path).expect("meta").permissions();
    perms.set_mode(0o777);
    fs::set_permissions(&socket_path, perms).expect("chmod");
    assert!(!socket_is_trusted(&dir, &socket_path));
    assert!(!daemon_reachable(&dir, &socket_path.to_string_lossy()));

    // A regular file at the socket path never counts, even when it is private.
    let file = dir.join("plain.sock");
    fs::write(&file, b"").expect("write");
    let mut perms = fs::metadata(&file).expect("meta").permissions();
    perms.set_mode(0o600);
    fs::set_permissions(&file, perms).expect("chmod");
    assert!(!socket_is_trusted(&dir, &file));

    drop(listener);
    let _ = fs::remove_dir_all(&dir);
}
