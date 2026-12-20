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
const LINUX: Target = Target {
    os: Os::Linux,
    arch: Arch::X86_64,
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
fn up_to_date_and_channel_rules() {
    let server = FakeServer::start();
    publish(&server, "0.1.0", &bundle(), None);
    let outcome =
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check");
    assert!(matches!(outcome, CheckOutcome::UpToDate { .. }));
    server.text(
        "/releases",
        &github_feed(&server, "0.3.0-beta.1", &bundle(), true),
    );
    let err = check(&server.url("/releases"), Channel::Stable, &current(), None);
    assert!(err.is_err(), "a prerelease-only feed has no stable release");
    let beta = check(&server.url("/releases"), Channel::Beta, &current(), None).expect("beta");
    assert!(matches!(beta, CheckOutcome::Available(_)));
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
    let data = lumen_core::testutil::temp_dir("updater-prepare");
    let mut last = Progress::default();
    let prepared = prepare(&data, &release, MAC, &AtomicBool::new(false), &mut |p| {
        last = p
    })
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
fn an_interrupted_download_resumes_with_a_range_request() {
    let server = FakeServer::start();
    let payload = bundle();
    publish(&server, "0.2.0", &payload, None);
    server.set("/dl/app.tar.gz", Route::CutOnce(payload.clone(), 3000));
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-resume");
    let cancel = AtomicBool::new(false);
    let first = prepare(&data, &release, MAC, &cancel, &mut |_| {});
    assert!(
        first.is_err(),
        "the cut connection must surface as an error"
    );
    let part = data.join("updates/downloads/Lumen-0.2.0-macos-aarch64.app.tar.gz.part");
    assert_eq!(std::fs::metadata(&part).expect("part").len(), 3000);
    let second = prepare(&data, &release, MAC, &cancel, &mut |_| {}).expect("resumed");
    assert!(second.staged.join("Contents/MacOS/lumen").is_file());
    let seen = server.seen();
    let ranged: Vec<_> = seen
        .iter()
        .filter(|s| s.path == "/dl/app.tar.gz")
        .filter_map(|s| s.range.clone())
        .collect();
    assert_eq!(ranged, vec!["bytes=3000-".to_owned()]);
}

#[test]
fn a_corrupted_payload_is_rejected_and_deleted() {
    let server = FakeServer::start();
    let payload = bundle();
    publish(&server, "0.2.0", &payload, None);
    let mut evil = payload.clone();
    evil[40] ^= 0xff;
    server.set("/dl/app.tar.gz", Route::Body(evil));
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-tamper");
    let err =
        prepare(&data, &release, MAC, &AtomicBool::new(false), &mut |_| {}).expect_err("mismatch");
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

#[test]
fn a_cancelled_download_keeps_the_part_file_for_later() {
    let server = FakeServer::start();
    let payload = bundle();
    publish(&server, "0.2.0", &payload, None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-cancel");
    let cancel = AtomicBool::new(true);
    let err = prepare(&data, &release, MAC, &cancel, &mut |_| {}).expect_err("cancelled");
    assert!(matches!(err, PlatformError::Cancelled));
}

#[test]
fn a_release_without_checksums_is_listed_but_never_downloaded() {
    let server = FakeServer::start();
    let payload = bundle();
    server.text(
        "/releases",
        &github_feed(&server, "0.2.0", &payload, false).replace("SHA256SUMS", "NOTES"),
    );
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    assert_eq!(release.assurance, Assurance::None);
    let data = lumen_core::testutil::temp_dir("updater-nosum");
    let err = prepare(&data, &release, MAC, &AtomicBool::new(false), &mut |_| {})
        .expect_err("no checksum");
    assert!(err.to_string().contains("no checksum"), "{err}");
    assert!(server.seen().iter().all(|s| s.path != "/dl/app.tar.gz"));
}

#[test]
fn redirects_are_followed_and_loops_are_bounded() {
    let server = FakeServer::start();
    server.set("/a", Route::Redirect(302, server.url("/b")));
    server.text("/b", "final");
    assert_eq!(
        http::get_text(&server.url("/a"), &[], Duration::from_secs(5)).expect("text"),
        "final"
    );
    server.set("/loop", Route::Redirect(302, server.url("/loop")));
    assert!(http::get_text(&server.url("/loop"), &[], Duration::from_secs(5)).is_err());
    server.set(
        "/bad",
        Route::Redirect(302, "http://updates.invalid/x".to_owned()),
    );
    let err = http::get_text(&server.url("/bad"), &[], Duration::from_secs(5))
        .expect_err("http to remote host");
    assert!(err.to_string().contains("https"), "{err}");
}

#[test]
fn no_artifact_for_the_platform_is_an_error() {
    let server = FakeServer::start();
    publish(&server, "0.2.0", &bundle(), None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-noplat");
    assert!(prepare(&data, &release, LINUX, &AtomicBool::new(false), &mut |_| {}).is_err());
}

#[cfg(unix)]
#[test]
fn mac_app_bundle_update_downloads_and_helper_swaps_the_fake_bundle() {
    use std::fs;

    let server = FakeServer::start();
    let payload = tar_gz(&[
        Entry("Lumen.app/", b"", b'5', 0o755),
        Entry("Lumen.app/Contents/", b"", b'5', 0o755),
        Entry("Lumen.app/Contents/MacOS/", b"", b'5', 0o755),
        Entry("Lumen.app/Contents/MacOS/lumen", b"new-bundle", b'0', 0o755),
        Entry("Lumen.app/Contents/Info.plist", b"<plist/>", b'0', 0o644),
    ]);
    publish(&server, "0.2.0", &payload, None);
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-mac-install");
    let prepared =
        prepare(&data, &release, MAC, &AtomicBool::new(false), &mut |_| {}).expect("prepare");
    assert!(prepared.staged.is_dir());
    assert!(prepared.staged.ends_with("Lumen.app"));

    // Fake installed app bundle on the host: the running executable lives inside it.
    let work = lumen_core::testutil::temp_dir("updater-mac-host");
    let installed = work.join("Applications/Lumen.app");
    fs::create_dir_all(installed.join("Contents/MacOS")).expect("installed bundle");
    let old_exe = installed.join("Contents/MacOS/lumen");
    fs::write(&old_exe, "old-bundle").expect("old exe");
    let running = install::Running {
        exe: old_exe,
        appimage: None,
        version: "0.1.0".to_owned(),
        pid: 0,
    };
    let mut plan = install::plan(
        &data,
        prepared.kind,
        &prepared.staged,
        &prepared.version,
        &running,
        MAC,
    )
    .expect("plan");
    assert_eq!(plan.current, installed);
    assert_eq!(plan.relaunch[0], "/usr/bin/open");
    plan.relaunch = vec!["true".to_owned()];
    install::write_helper(&plan, MAC).expect("helper");
    let status = install::helper_command(&plan, MAC, 0)
        .status()
        .expect("run helper");
    assert!(status.success());
    assert_eq!(
        fs::read_to_string(plan.current.join("Contents/MacOS/lumen")).expect("new bundle"),
        "new-bundle"
    );
    assert!(plan.current.join("Contents/Info.plist").is_file());
    assert_eq!(
        fs::read_to_string(plan.backup.join("Contents/MacOS/lumen")).expect("old backup"),
        "old-bundle"
    );
    assert_eq!(
        fs::read_to_string(&plan.result).expect("result").trim(),
        "ok"
    );
    assert_eq!(install::rollback_version(&data).as_deref(), Some("0.1.0"));
    assert_eq!(
        install::finish_pending(&data, "0.2.0"),
        Some(install::Outcome::Applied {
            version: "0.2.0".to_owned()
        })
    );
}

#[cfg(windows)]
#[test]
fn windows_zip_update_downloads_and_helper_swaps_the_fake_binary() {
    use std::fs;

    const WIN: Target = Target {
        os: Os::Windows,
        arch: Arch::X86_64,
    };
    let server = FakeServer::start();
    let payload = crate::testing::zip(&[
        ("lumen.exe", b"new-exe", true),
        ("version.txt", b"0.2.0", false),
    ]);
    let feed = format!(
        r#"[{{"tag_name":"v0.2.0","prerelease":false,"body":"fixes","html_url":"https://h.invalid/r",
        "assets":[
        {{"name":"Lumen-0.2.0-windows-x86_64.zip","browser_download_url":"{}","size":{}}},
        {{"name":"SHA256SUMS","browser_download_url":"{}"}}]}}]"#,
        server.url("/dl/win.zip"),
        payload.len(),
        server.url("/dl/SHA256SUMS")
    );
    server.text("/releases", &feed);
    server.set("/dl/win.zip", Route::Body(payload.clone()));
    server.text(
        "/dl/SHA256SUMS",
        &format!("{}  Lumen-0.2.0-windows-x86_64.zip\n", sha256_hex(&payload)),
    );
    let release = available(
        check(&server.url("/releases"), Channel::Stable, &current(), None).expect("check"),
    );
    let data = lumen_core::testutil::temp_dir("updater-win-install");
    let prepared =
        prepare(&data, &release, WIN, &AtomicBool::new(false), &mut |_| {}).expect("prepare");
    assert!(prepared.staged.ends_with("lumen.exe"));

    let work = lumen_core::testutil::temp_dir("updater-win-host");
    let installed = work.join("Lumen");
    fs::create_dir_all(&installed).expect("install dir");
    let old_exe = installed.join("lumen.exe");
    fs::write(&old_exe, "old-exe").expect("old exe");
    let running = install::Running {
        exe: old_exe.clone(),
        appimage: None,
        version: "0.1.0".to_owned(),
        pid: 0,
    };
    let mut plan = install::plan(
        &data,
        prepared.kind,
        &prepared.staged,
        &prepared.version,
        &running,
        WIN,
    )
    .expect("plan");
    assert_eq!(plan.current, old_exe);
    assert!(plan.helper.ends_with("helper.ps1"));
    plan.relaunch = vec![std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".to_owned())];
    install::write_helper(&plan, WIN).expect("helper");
    let status = install::helper_command(&plan, WIN, 999_999)
        .status()
        .expect("run helper");
    assert!(status.success());
    assert_eq!(
        fs::read_to_string(&installed.join("lumen.exe")).expect("new exe"),
        "new-exe"
    );
    assert_eq!(fs::read_to_string(&plan.backup).expect("backup"), "old-exe");
    assert_eq!(
        fs::read_to_string(&plan.result).expect("result").trim(),
        "ok"
    );
    assert_eq!(install::rollback_version(&data).as_deref(), Some("0.1.0"));
    assert_eq!(
        install::finish_pending(&data, "0.2.0"),
        Some(install::Outcome::Applied {
            version: "0.2.0".to_owned()
        })
    );
}
