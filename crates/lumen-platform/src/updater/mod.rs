//! Self-update: find a newer release on a channel, verify it, download it with resume, unpack it
//! into a staging directory, and (on the user's click) swap it in with a helper and relaunch.
//!
//! Trust model: with a public key configured, the manifest (or `SHA256SUMS`) must carry a valid
//! detached Ed25519/minisign signature or the release is refused; the signed hashes then protect
//! every payload. Without a key the hashes still come over HTTPS from the release source, which
//! the UI labels "checksum only": such a release is shown but [`prepare`] refuses to download
//! it unless the user opted in to unsigned updates. A release without any hash is never
//! downloaded. A build that embeds a release key ignores any key from settings, and the
//! opt-in too.

pub mod channel;
pub mod download;
pub mod install;
pub mod release;
pub mod schedule;
pub mod stage;
pub mod verify;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub use channel::{Arch, Channel, Os, Target};
pub use download::Progress;
pub use release::{Artifact, ArtifactKind, Assurance, Release};
pub use schedule::Mode;
use verify::PublicKey;

use crate::error::{PlatformError, Result};
use crate::http;
use crate::version::Version;

/// Releases of the project on GitHub; used when no feed URL is configured.
pub const DEFAULT_FEED: &str = "https://api.github.com/repos/Neo1228/Lumen/releases";
/// Release-signing key shipped with the app (minisign `.pub` text from
/// `lumen update keygen --out ./keys`; see `docs/guide/updates.md`). Release engineering passes
/// it at build time in `LUMEN_UPDATE_PUBKEY`; a build without it embeds no key (never invent
/// one). When set it is the only trust anchor: a key in `updates.json` cannot replace it.
pub const BUILTIN_PUBLIC_KEY: &str = match option_env!("LUMEN_UPDATE_PUBKEY") {
    Some(key) => key,
    None => "",
};

const FEED_TIMEOUT: Duration = Duration::from_secs(45);

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate { latest: Version },
    Available(Box<Release>),
}

/// The trust anchor for a check: the built-in key when the build embeds one, else the user's
/// key (self-hosted feeds), else none.
pub fn trust_key(configured: &str) -> Result<Option<PublicKey>> {
    trust_key_with(BUILTIN_PUBLIC_KEY, configured)
}

fn trust_key_with(builtin: &str, configured: &str) -> Result<Option<PublicKey>> {
    let text = if builtin.trim().is_empty() {
        configured
    } else {
        builtin
    };
    if text.trim().is_empty() {
        Ok(None)
    } else {
        PublicKey::parse(text).map(Some)
    }
}

fn fill_hashes(release: &mut Release, sums: &std::collections::HashMap<String, String>) {
    for artifact in &mut release.artifacts {
        if artifact.sha256.is_none() {
            artifact.sha256 = sums.get(&artifact.name).cloned();
        }
    }
}

/// The signature at `url`; `missing` says what an absent one means. A failure to fetch it (a
/// refused certificate, no network) stays what it was.
fn fetch_signature(url: &str, missing: &str) -> Result<String> {
    http::get_text_if_found(url, &[], FEED_TIMEOUT)?
        .ok_or_else(|| PlatformError::Verify(missing.to_owned()))
}

/// Ask `feed_url` (a GitHub releases API URL or a Lumen manifest URL) for the newest release on
/// `channel`, verifying it as the trust model describes.
pub fn check(
    feed_url: &str,
    channel: Channel,
    current: &Version,
    key: Option<&PublicKey>,
) -> Result<CheckOutcome> {
    lumen_common::admin_policy::current()
        .check_update_channel(channel.as_str())
        .map_err(PlatformError::Protocol)?;
    let body = http::get_text(
        feed_url,
        &[("Accept", "application/vnd.github+json, application/json")],
        FEED_TIMEOUT,
    )?;
    let release = if release::looks_like_manifest(&body) {
        let mut release = release::parse_manifest(&body)?;
        if let Some(key) = key {
            let signature = fetch_signature(
                &format!("{feed_url}.minisig"),
                "the manifest is not signed but a signing key is configured",
            )?;
            verify::verify_detached(key, body.as_bytes(), &signature)?;
            release.assurance = Assurance::Signed;
        } else if release.artifacts.iter().any(|a| a.sha256.is_some()) {
            release.assurance = Assurance::Checksum;
        }
        release
    } else {
        let github = release::newest(release::parse_github(&body)?, channel).ok_or_else(|| {
            PlatformError::Protocol(format!("no {} release found", channel.as_str()))
        })?;
        let mut release = github.release;
        if let Some(sums_url) = &github.sums_url {
            let sums = http::get_text(sums_url, &[], FEED_TIMEOUT)?;
            if let Some(key) = key {
                let sig_url = github.sums_sig_url.as_deref().ok_or_else(|| {
                    PlatformError::Verify(
                        "SHA256SUMS is not signed but a signing key is configured".to_owned(),
                    )
                })?;
                let signature = fetch_signature(
                    sig_url,
                    "SHA256SUMS is not signed but a signing key is configured",
                )?;
                verify::verify_detached(key, sums.as_bytes(), &signature)?;
                release.assurance = Assurance::Signed;
            } else {
                release.assurance = Assurance::Checksum;
            }
            fill_hashes(&mut release, &verify::parse_sha256sums(&sums));
        } else if key.is_some() {
            return Err(PlatformError::Verify(
                "the release has no signed SHA256SUMS but a signing key is configured".to_owned(),
            ));
        }
        release
    };
    if release.version > *current && channel.accepts(&release.version) {
        Ok(CheckOutcome::Available(Box::new(release)))
    } else {
        Ok(CheckOutcome::UpToDate {
            latest: release.version,
        })
    }
}

/// A verified payload, unpacked and ready for [`install::plan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub version: Version,
    pub kind: ArtifactKind,
    pub artifact: String,
    /// The new bundle, AppImage or binary inside the staging directory.
    pub staged: PathBuf,
    pub assurance: Assurance,
}

/// Refuse a release whose hashes are not covered by a signature, unless the user opted in and
/// the build embeds no release key (`updates.json` must not be able to weaken a keyed build).
pub fn require_trusted(release: &Release, allow_unsigned: bool) -> Result<()> {
    require_trusted_with(BUILTIN_PUBLIC_KEY, release, allow_unsigned)
}

fn require_trusted_with(builtin: &str, release: &Release, allow_unsigned: bool) -> Result<()> {
    match release.assurance {
        Assurance::Signed => Ok(()),
        Assurance::Checksum if allow_unsigned && builtin.trim().is_empty() => Ok(()),
        Assurance::Checksum => Err(PlatformError::Verify(
            "the release is not signed with a trusted key, refusing to install it".to_owned(),
        )),
        Assurance::None => Err(PlatformError::Verify(
            "the release publishes no checksum, refusing to download".to_owned(),
        )),
    }
}

/// Download, verify and unpack the payload of `release` for `target`. A release that is not
/// signed is refused unless [`require_trusted`] accepts the opt-in.
pub fn prepare(
    data_dir: &Path,
    release: &Release,
    target: Target,
    allow_unsigned: bool,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Prepared> {
    let artifact = release.artifact_for(target).ok_or_else(|| {
        PlatformError::Config("this release has no download for your system".to_owned())
    })?;
    if !artifact.kind.installable() {
        return Err(PlatformError::Config(format!(
            "{} cannot be installed by Lumen; open the release page instead",
            artifact.name
        )));
    }
    require_trusted(release, allow_unsigned)?;
    let expected = artifact
        .sha256
        .as_deref()
        .ok_or_else(|| PlatformError::Verify(format!("no checksum for {}", artifact.name)))?;
    let downloads = install::updates_dir(data_dir).join("downloads");
    let mut attempts = 0;
    let file = loop {
        attempts += 1;
        let resumed = download::part_path(&downloads, &artifact.name).exists();
        let file = download::download(
            &artifact.url,
            &downloads,
            &artifact.name,
            artifact.size,
            cancel,
            on_progress,
        )?;
        let actual = verify::sha256_file(&file)?;
        if actual.eq_ignore_ascii_case(expected) {
            break file;
        }
        let _ = std::fs::remove_file(&file);
        if !(resumed && attempts == 1) {
            return Err(PlatformError::Verify(format!(
                "checksum mismatch for {}",
                artifact.name
            )));
        }
    };
    let staging = install::staging_dir(data_dir, &release.version);
    let _ = std::fs::remove_dir_all(&staging);
    lumen_core::fsutil::ensure_private_dir(&staging)?;
    let missing = |what: &str| PlatformError::Verify(format!("the payload contains no {what}"));
    let staged = match artifact.kind {
        ArtifactKind::AppTarGz => {
            stage::extract_tar_gz(&file, &staging)?;
            stage::find_app_bundle(&staging).ok_or_else(|| missing("app bundle"))?
        }
        ArtifactKind::AppZip => {
            stage::extract_zip(&file, &staging)?;
            stage::find_app_bundle(&staging).ok_or_else(|| missing("app bundle"))?
        }
        ArtifactKind::TarGz => {
            stage::extract_tar_gz(&file, &staging)?;
            stage::find_binary(&staging, "lumen").ok_or_else(|| missing("lumen binary"))?
        }
        ArtifactKind::WinZip => {
            stage::extract_zip(&file, &staging)?;
            stage::find_binary(&staging, "lumen.exe").ok_or_else(|| missing("lumen.exe"))?
        }
        ArtifactKind::AppImage => {
            let out = staging.join(&artifact.name);
            std::fs::rename(&file, &out)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755))?;
            }
            out
        }
        ArtifactKind::Dmg | ArtifactKind::Other => return Err(missing("installable payload")),
    };
    #[cfg(unix)]
    if matches!(artifact.kind, ArtifactKind::TarGz) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    }
    if artifact.kind != ArtifactKind::AppImage {
        let _ = std::fs::remove_file(&file);
    }
    Ok(Prepared {
        version: release.version.clone(),
        kind: artifact.kind,
        artifact: artifact.name.clone(),
        staged,
        assurance: release.assurance,
    })
}

/// Remove downloads and staging from earlier attempts (keeps the rollback backup).
pub fn clean(data_dir: &Path) {
    let dir = install::updates_dir(data_dir);
    let _ = std::fs::remove_dir_all(dir.join("downloads"));
    let _ = std::fs::remove_dir_all(dir.join("staging"));
}

#[cfg(test)]
mod tests;
