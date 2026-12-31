//! Store tests: caps, persistence, restore and daemon probing.

use super::*;
use lumen_common::testutil::temp_dir;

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
        remote: None,
        agent: None,
    }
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
#[cfg(unix)]
fn restore_keeps_daemon_source_only_when_socket_connects() {
    use std::os::unix::net::UnixListener;

    let dir = lumen_common::testutil::short_temp_dir();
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
            remote: None,
            agent: None,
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
fn each_corrupt_store_is_preserved_before_the_next_save_overwrites_it() {
    let dir = temp_dir("corrupt-copy");
    let path = store_path(&dir);
    assert!(fs::write(&path, "{broken").is_ok());
    assert!(load(&dir).snapshots.is_empty());
    let copy = lumen_core::fsutil::corrupt_copy_path(&path);
    assert_eq!(fs::read_to_string(&copy).ok().as_deref(), Some("{broken"));
    // A later, different corrupt file gets a copy of its own; the older one moves back.
    assert!(fs::write(&path, "{other").is_ok());
    assert!(load(&dir).snapshots.is_empty());
    assert_eq!(fs::read_to_string(&copy).ok().as_deref(), Some("{other"));
    let older = path.with_file_name(format!(
        "{}.1",
        copy.file_name().unwrap_or_default().to_string_lossy()
    ));
    assert_eq!(fs::read_to_string(older).ok().as_deref(), Some("{broken"));
    // A missing file is not corruption.
    let _ = fs::remove_dir_all(&dir);
    let empty = temp_dir("no-corrupt-copy");
    assert!(load(&empty).snapshots.is_empty());
    assert!(!lumen_core::fsutil::corrupt_copy_path(&store_path(&empty)).exists());
    let _ = fs::remove_dir_all(&empty);
}

#[test]
#[cfg(unix)]
fn daemon_socket_must_be_a_private_socket_owned_by_the_data_dir_owner() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let dir = lumen_common::testutil::short_temp_dir();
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
