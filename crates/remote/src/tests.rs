#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a failed unwrap is a failed test"
)]

use lumen_common::fs_atomic::write_private;
use lumen_common::testutil::TestDir;
use std::fs;

use russh::keys::{Algorithm, PrivateKey};

use crate::auth::AuthData;
use crate::server::{InputFate, forward_input};
use crate::{ensure_host_key, ensure_password_file, load_authorized_keys};
use lumen_common::secrets::constant_time_eq;

fn random_key() -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn host_key_and_password_persist() {
    let dir = TestDir::new("keys");
    let key_path = dir.join("host_key");
    let first = ensure_host_key(&key_path).unwrap();
    let second = ensure_host_key(&key_path).unwrap();
    assert_eq!(
        first.public_key().key_data(),
        second.public_key().key_data()
    );
    let pw_path = dir.join("remote_password");
    let pw1 = ensure_password_file(&pw_path).unwrap();
    let pw2 = ensure_password_file(&pw_path).unwrap();
    assert_eq!(pw1, pw2);
    assert!(pw1.len() >= 32);
    assert_eq!(fs::read_to_string(&pw_path).unwrap().trim(), pw1);
}

#[test]
fn corrupt_host_key_is_an_error_not_silently_replaced() {
    let dir = TestDir::new("corrupt");
    let path = dir.join("host_key");
    fs::write(&path, "not a key").unwrap();
    assert!(ensure_host_key(&path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "not a key");
}

#[cfg(unix)]
#[test]
fn private_files_are_0600_even_over_a_stale_loose_temp_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TestDir::new("perm");
    let key_path = dir.join("host_key");
    let stale = key_path.with_extension("tmp");
    fs::write(&stale, "stale").unwrap();
    fs::set_permissions(&stale, fs::Permissions::from_mode(0o644)).unwrap();
    ensure_host_key(&key_path).unwrap();
    assert_eq!(mode(&key_path), 0o600);
    let pw_path = dir.join("remote_password");
    ensure_password_file(&pw_path).unwrap();
    assert_eq!(mode(&pw_path), 0o600);
}

#[test]
fn authorized_keys_roundtrip_and_constant_time_compare() {
    let dir = TestDir::new("authorized");
    let key = random_key();
    let auth_path = dir.join("authorized_keys");
    assert!(load_authorized_keys(&auth_path).unwrap().is_empty());
    let line = key.public_key().to_openssh().unwrap();
    write_private(&auth_path, format!("# laptop\n\n{line}").as_bytes()).unwrap();
    let keys = load_authorized_keys(&auth_path).unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key_data(), key.public_key().key_data());
    for (a, b, equal) in [
        (&b"secret"[..], &b"secret"[..], true),
        (b"secret", b"secrex", false),
        (b"secret", b"short", false),
        (b"", b"", true),
    ] {
        assert_eq!(constant_time_eq(a, b), equal, "{a:?} vs {b:?}");
    }
}

#[test]
fn empty_password_never_authenticates() {
    let auth = AuthData::new(Vec::new(), Some(String::new()));
    assert!(!auth.check_password(""));
    assert!(!auth.has_credentials());
    let auth = AuthData::new(Vec::new(), Some("pw".to_owned()));
    assert!(auth.check_password("pw"));
    assert!(!auth.check_password("px"));
    assert!(auth.has_credentials());
    assert!(!AuthData::new(Vec::new(), None).check_password(""));
}

#[test]
fn public_key_auth_matches_key_data_only() {
    let (allowed, other) = (random_key(), random_key());
    let auth = AuthData::new(vec![allowed.public_key().clone()], None);
    assert!(auth.check_public_key(allowed.public_key()));
    assert!(!auth.check_public_key(other.public_key()));
}

#[test]
fn input_queue_is_bounded_and_reports_overflow_instead_of_blocking() {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(2);
    assert_eq!(forward_input(&tx, b"a"), InputFate::Delivered);
    assert_eq!(forward_input(&tx, b"b"), InputFate::Delivered);
    assert_eq!(forward_input(&tx, b"c"), InputFate::Overflow);
    assert_eq!(rx.recv().unwrap(), b"a");
    assert_eq!(forward_input(&tx, b"c"), InputFate::Delivered);
    drop(rx);
    assert_eq!(forward_input(&tx, b"d"), InputFate::Closed);
}

#[test]
fn output_queue_applies_backpressure_to_the_application() {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
    tx.blocking_send(b"a".to_vec()).unwrap();
    assert!(
        tx.try_send(b"b".to_vec()).is_err(),
        "a full queue must refuse, not grow"
    );
    assert_eq!(rx.blocking_recv().unwrap(), b"a");
    tx.blocking_send(b"b".to_vec()).unwrap();
}

#[test]
fn keys_with_restrictions_the_server_cannot_enforce_are_not_loaded() {
    let dir = TestDir::new("restricted");
    let path = dir.join("authorized_keys");
    let key = random_key();
    let line = key.public_key().to_openssh().unwrap();
    for options in [
        "from=\"10.0.0.0/8\"",
        "command=\"/usr/bin/true\"",
        "no-pty,command=\"echo a,b\"",
        "environment=\"X=1\"",
        "cert-authority",
        "principals=\"alice\"",
        "expiry-time=\"20300101\"",
    ] {
        write_private(&path, format!("{options} {line}\n").as_bytes()).unwrap();
        assert!(
            load_authorized_keys(&path).unwrap().is_empty(),
            "a key with `{options}` would run with more power than its owner allowed"
        );
    }
}

#[cfg(unix)]
#[test]
fn an_authorized_keys_file_others_can_write_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TestDir::new("writable keys");
    let path = dir.join("authorized_keys");
    let line = random_key().public_key().to_openssh().unwrap();
    fs::write(&path, format!("{line}\n")).unwrap();
    let chmod = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    for loose in [0o620, 0o602, 0o666] {
        chmod(loose);
        let err = load_authorized_keys(&path).unwrap_err().to_string();
        assert!(
            err.contains("written by other users") && err.contains("run: chmod 600 "),
            "{err}"
        );
    }
    // Readable by others is fine: public keys are not secrets.
    for usable in [0o644, 0o600] {
        chmod(usable);
        assert_eq!(load_authorized_keys(&path).unwrap().len(), 1);
    }
}

#[cfg(unix)]
#[test]
fn secret_files_readable_by_others_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TestDir::new("loose");
    let (key_path, password_path) = (dir.join("host_key"), dir.join("password"));
    ensure_host_key(&key_path).unwrap();
    ensure_password_file(&password_path).unwrap();
    for path in [&key_path, &password_path] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let key_err = ensure_host_key(&key_path).unwrap_err().to_string();
    assert!(
        key_err.contains("accessible by other users") && key_err.contains("chmod 600"),
        "{key_err}"
    );
    let password_err = ensure_password_file(&password_path)
        .unwrap_err()
        .to_string();
    assert!(
        password_err.contains("accessible by other users"),
        "{password_err}"
    );
    // Tightening the mode makes them usable again.
    for path in [&key_path, &password_path] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(ensure_host_key(&key_path).is_ok());
    assert!(ensure_password_file(&password_path).is_ok());
}
