//! Keys written by the build that used `ring` (phones trust that CA, push services know that
//! key) load unchanged. The files under `fixtures/ring-made` were written by that build.

use super::harness::TempDir;
use crate::pwa::tls::{TlsContext, certificate_hosts, tls_dir};

/// The clock the files were written at.
const MADE_AT: u64 = 1_800_000_000;
const CA_FINGERPRINT: &str = "7ea1c21a8f604b61161f71c60fb0dc98154030af24e11c9dcb8e7534140654c1";
const LEAF_FINGERPRINT: &str = "e3acb6ed348cf23461053455563ccb2c444e8c31611d3e8d4b56f262b4e479b2";
const VAPID_PUBLIC: &str =
    "BLG2ItsMuRhlkDX0xZqWj0h5clz1XjXu5sOJMXXvHnQm_cNbVh7_RuhL1qubq_yG7nf1Dw3ExeTubp_kehHddhA";

#[test]
fn a_local_ca_and_leaf_made_with_ring_are_kept() -> Result<(), String> {
    let dir = TempDir::new("tls-ring-made")?;
    let tls = tls_dir(&dir);
    std::fs::create_dir_all(&tls).map_err(|err| err.to_string())?;
    let files = [
        ("ca.pem", include_str!("fixtures/ring-made/ca-cert.txt")),
        ("ca-key.pem", include_str!("fixtures/ring-made/ca-key.txt")),
        ("cert.pem", include_str!("fixtures/ring-made/leaf-cert.txt")),
        ("key.pem", include_str!("fixtures/ring-made/leaf-key.txt")),
        ("meta.json", include_str!("fixtures/ring-made/meta.json")),
    ];
    for (name, content) in files {
        std::fs::write(tls.join(name), content).map_err(|err| err.to_string())?;
    }
    let hosts = certificate_hosts("127.0.0.1:0");

    let kept = TlsContext::local(&dir, &["127.0.0.1".to_owned()], MADE_AT)?;
    assert_eq!(kept.ca_fingerprint.as_deref(), Some(CA_FINGERPRINT));
    assert_eq!(kept.fingerprint.as_deref(), Some(LEAF_FINGERPRINT));

    // A new leaf has to be signed with the old CA key.
    let renewed = TlsContext::local(&dir, &hosts, MADE_AT + 400 * 86_400)?;
    assert_eq!(renewed.ca_fingerprint.as_deref(), Some(CA_FINGERPRINT));
    assert_ne!(renewed.fingerprint.as_deref(), Some(LEAF_FINGERPRINT));
    Ok(())
}

#[test]
fn a_push_key_made_with_ring_is_kept() -> Result<(), String> {
    let dir = TempDir::new("push-ring-made")?;
    let key: &[u8] = include_bytes!("fixtures/ring-made/vapid.p8");
    std::fs::write(dir.join("push-vapid.p8"), key).map_err(|err| err.to_string())?;
    assert_eq!(crate::pwa::push::public_key(&dir)?, VAPID_PUBLIC);
    Ok(())
}
