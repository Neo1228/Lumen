//! End-to-end updater tests against a fake release server and a fake bundle: manifest and
//! GitHub-style feeds, signature policy, resumed download, tamper detection, staging.

use std::sync::atomic::AtomicBool;

use super::verify::{SecretKey, sha256_hex};
use super::*;
use crate::testing::{Entry, FakeServer, Route, tar_gz};

const MAC: Target = Target {
    os: Os::Macos,
    arch: Arch::Aarch64,
};

fn current() -> Version {
    Version::parse("0.1.0").expect("version")
}

/// Incompressible filler so the archive is large enough to cut mid-transfer.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

fn bundle() -> Vec<u8> {
    tar_gz(&[
        Entry("Lumen.app/", b"", b'5', 0o755),
        Entry(
            "Lumen.app/Contents/MacOS/lumen",
            &noise(20_000),
            b'0',
            0o755,
        ),
    ])
}

fn github_feed(server: &FakeServer, version: &str, payload: &[u8], prerelease: bool) -> String {
    format!(
        r#"[{{"tag_name":"v{version}","prerelease":{prerelease},"body":"notes for {version}","html_url":"https://h.invalid/r",
        "published_at":"2026-12-01T00:00:00Z","assets":[
        {{"name":"Lumen-{version}-macos-aarch64.app.tar.gz","browser_download_url":"{}","size":{}}},
        {{"name":"SHA256SUMS","browser_download_url":"{}"}},
        {{"name":"SHA256SUMS.minisig","browser_download_url":"{}"}}]}}]"#,
        server.url("/dl/app.tar.gz"),
        payload.len(),
        server.url("/dl/SHA256SUMS"),
        server.url("/dl/SHA256SUMS.minisig"),
    )
}

fn publish(server: &FakeServer, version: &str, payload: &[u8], key: Option<&SecretKey>) {
    server.text("/releases", &github_feed(server, version, payload, false));
    server.set("/dl/app.tar.gz", Route::Body(payload.to_vec()));
    let sums = format!(
        "{}  Lumen-{version}-macos-aarch64.app.tar.gz\n",
        sha256_hex(payload)
    );
    server.text("/dl/SHA256SUMS", &sums);
    if let Some(key) = key {
        server.text(
            "/dl/SHA256SUMS.minisig",
            &key.sign(sums.as_bytes(), "file:SHA256SUMS"),
        );
    }
}

fn available(outcome: CheckOutcome) -> Release {
    match outcome {
        CheckOutcome::Available(release) => *release,
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn unsigned_feed_with_checksums_is_offered_as_checksum_only() {
    let server = FakeServer::start();
    publish(&server, "0.2.0", &bundle(), None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    assert_eq!(release.version.to_string(), "0.2.0");
    assert_eq!(release.assurance, Assurance::Checksum);
    assert_eq!(release.notes, "notes for 0.2.0");
    assert!(release.artifacts[0].sha256.is_some());
}

#[test]
fn a_configured_key_requires_a_valid_signature() {
    let server = FakeServer::start();
    let secret = SecretKey::from_seed([3u8; 32]);
    let key = secret.public();
    publish(&server, "0.2.0", &bundle(), Some(&secret));
    let ok = available(
        check(
            &server.url("/releases"),
            Channel::Stable,
            &current(),
            Some(&key),
        )
        .expect("signed"),
    );
    assert_eq!(ok.assurance, Assurance::Signed);

    let stranger = SecretKey::from_seed([4u8; 32]).public();
    let err = check(
        &server.url("/releases"),
        Channel::Stable,
        &current(),
        Some(&stranger),
    )
    .expect_err("wrong key");
    assert!(err.to_string().contains("verification failed"), "{err}");

    server.set("/dl/SHA256SUMS.minisig", Route::Status(404));
    let err = check(
        &server.url("/releases"),
        Channel::Stable,
        &current(),
        Some(&key),
    )
    .expect_err("unsigned");
    assert!(err.to_string().contains("verification failed"), "{err}");
}

#[test]
fn a_signature_that_cannot_be_fetched_is_not_reported_as_unsigned() {
    let server = FakeServer::start();
    let secret = SecretKey::from_seed([3u8; 32]);
    publish(&server, "0.2.0", &bundle(), Some(&secret));
    server.set("/dl/SHA256SUMS.minisig", Route::Status(500));
    let err = check(
        &server.url("/releases"),
        Channel::Stable,
        &current(),
        Some(&secret.public()),
    )
    .expect_err("server error");
    assert!(err.to_string().contains("HTTP 500"), "{err}");
    assert!(!err.to_string().contains("signature could not"), "{err}");
}

#[test]
fn tampered_sums_fail_signature_verification() {
    let server = FakeServer::start();
    let secret = SecretKey::from_seed([3u8; 32]);
    publish(&server, "0.2.0", &bundle(), Some(&secret));
    server.text(
        "/dl/SHA256SUMS",
        &format!(
            "{}  Lumen-0.2.0-macos-aarch64.app.tar.gz\n",
            sha256_hex(b"evil")
        ),
    );
    let err = check(
        &server.url("/releases"),
        Channel::Stable,
        &current(),
        Some(&secret.public()),
    )
    .expect_err("tampered");
    assert!(err.to_string().contains("signature"), "{err}");
}

#[test]
fn signed_manifest_feed_works_and_unsigned_manifest_is_refused_with_a_key() {
    let server = FakeServer::start();
    let secret = SecretKey::from_seed([5u8; 32]);
    let payload = bundle();
    let manifest = format!(
        r#"{{"schema":1,"version":"0.2.0","notes":"n","artifacts":[{{"os":"macos","arch":"aarch64","url":"{}","sha256":"{}","size":{},"name":"Lumen-0.2.0.app.tar.gz"}}]}}"#,
        server.url("/dl/app.tar.gz"),
        sha256_hex(&payload),
        payload.len()
    );
    server.text("/latest.json", &manifest);
    let no_sig = check(
        &server.url("/latest.json"),
        Channel::Stable,
        &current(),
        Some(&secret.public()),
    );
    assert!(no_sig.is_err());
    server.text(
        "/latest.json.minisig",
        &secret.sign(manifest.as_bytes(), "x"),
    );
    let release = available(
        check(
            &server.url("/latest.json"),
            Channel::Stable,
            &current(),
            Some(&secret.public()),
        )
        .expect("ok"),
    );
    assert_eq!(release.assurance, Assurance::Signed);
    let keyless = available(
        check(
            &server.url("/latest.json"),
            Channel::Stable,
            &current(),
            None,
        )
        .expect("ok"),
    );
    assert_eq!(keyless.assurance, Assurance::Checksum);
}

#[test]
fn prepare_downloads_verifies_and_stages_a_bundle() {
    let server = FakeServer::start();
    let payload = bundle();
    publish(&server, "0.2.0", &payload, None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_common::testutil::temp_dir("updater-prepare");
    let mut last = Progress::default();
    let refused = prepare(
        &data,
        &release,
        MAC,
        false,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect_err("unsigned release is refused by default");
    assert!(refused.to_string().contains("not signed"), "{refused}");
    let prepared = prepare(
        &data,
        &release,
        MAC,
        true,
        &AtomicBool::new(false),
        &mut |p| last = p,
    )
    .expect("prepare");
    assert_eq!(prepared.kind, ArtifactKind::AppTarGz);
    assert!(prepared.staged.join("Contents/MacOS/lumen").is_file());
    assert_eq!(last.percent(), Some(100));
    assert!(
        !data
            .join("updates/downloads/Lumen-0.2.0-macos-aarch64.app.tar.gz")
            .exists()
    );
}

#[test]
fn an_embedded_key_cannot_be_replaced_from_settings() {
    let builtin = SecretKey::from_seed([1u8; 32]).public();
    let attacker = SecretKey::from_seed([2u8; 32]).public();
    let builtin_text = builtin.to_minisign();
    let chosen = trust_key_with(&builtin_text, &attacker.to_minisign())
        .expect("parse")
        .expect("a key");
    assert_eq!(chosen.to_minisign(), builtin_text);
    assert!(trust_key_with("", "").expect("parse").is_none());
}

#[test]
fn the_unsigned_opt_in_has_no_effect_with_an_embedded_key() {
    let server = FakeServer::start();
    publish(&server, "0.2.0", &bundle(), None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    assert_eq!(release.assurance, Assurance::Checksum);
    let builtin = SecretKey::from_seed([1u8; 32]).public().to_minisign();
    assert!(require_trusted_with("", &release, true).is_ok());
    let refused = require_trusted_with(&builtin, &release, true).expect_err("keyed build");
    assert!(refused.to_string().contains("not signed"), "{refused}");
}

#[test]
fn a_corrupted_payload_is_rejected_and_deleted() {
    let server = FakeServer::start();
    let payload = bundle();
    publish(&server, "0.2.0", &payload, None);
    let mut evil = payload;
    evil[40] ^= 0xff;
    server.set("/dl/app.tar.gz", Route::Body(evil));
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_common::testutil::temp_dir("updater-tamper");
    let err = prepare(
        &data,
        &release,
        MAC,
        true,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect_err("mismatch");
    assert!(err.to_string().contains("checksum mismatch"), "{err}");
    assert!(
        !data
            .join("updates/downloads/Lumen-0.2.0-macos-aarch64.app.tar.gz")
            .exists()
    );
    assert!(
        !data.join("updates/staging").exists()
            || std::fs::read_dir(data.join("updates/staging"))
                .map_or(true, |mut d| d.next().is_none())
    );
}
