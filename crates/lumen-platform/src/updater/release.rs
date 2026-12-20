//! The release model and its two wire formats: GitHub's releases API and Lumen's own
//! `latest.json` manifest (schema 1).

use serde::Deserialize;

use super::channel::{Arch, Channel, Os, Target};
use crate::error::{PlatformError, Result};
use crate::version::Version;

/// How an artifact is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactKind {
    /// macOS: `.app.tar.gz`, unpacked and swapped in as a bundle.
    AppTarGz,
    /// Linux: a single `.AppImage` that replaces the running one.
    AppImage,
    /// Linux and others: `.tar.gz` holding the `lumen` binary.
    TarGz,
    /// Windows: `.zip` holding `lumen.exe`.
    WinZip,
    /// macOS disk image: opened for the user, never installed by Lumen.
    Dmg,
    /// Anything else (packages, installers): opened in the browser for a manual install.
    Other,
}

impl ArtifactKind {
    /// Kind from a file name; `None` for files that are not payloads (checksums, signatures).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".sig")
            || lower.ends_with(".minisig")
            || lower.ends_with(".sha256")
            || lower.starts_with("sha256sums")
            || lower.ends_with(".json")
            || lower.ends_with(".desktop")
        {
            return None;
        }
        Some(if lower.ends_with(".app.tar.gz") {
            Self::AppTarGz
        } else if lower.ends_with(".appimage") {
            Self::AppImage
        } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            Self::TarGz
        } else if lower.ends_with(".zip") {
            Self::WinZip
        } else if lower.ends_with(".dmg") {
            Self::Dmg
        } else {
            Self::Other
        })
    }

    /// True when Lumen can install this kind itself.
    #[must_use]
    pub const fn installable(self) -> bool {
        matches!(
            self,
            Self::AppTarGz | Self::AppImage | Self::TarGz | Self::WinZip
        )
    }
}

/// One downloadable file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub name: String,
    pub url: String,
    pub kind: ArtifactKind,
    pub os: Option<Os>,
    pub arch: Option<Arch>,
    pub size: Option<u64>,
    /// Lowercase hex SHA-256 from the manifest or `SHA256SUMS`.
    pub sha256: Option<String>,
}

/// How far a release's metadata is trusted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Assurance {
    /// Nothing verifies the metadata beyond the HTTPS connection (no checksums found).
    #[default]
    None,
    /// Checksums came over HTTPS from the release source; no signature.
    Checksum,
    /// The manifest or `SHA256SUMS` carries a valid signature from the trusted key.
    Signed,
}

/// A published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub prerelease: bool,
    pub notes: String,
    /// Human page for the release (release notes in the browser).
    pub page_url: String,
    /// Publication time, seconds since the Unix epoch.
    pub published: Option<u64>,
    /// Minimum OS version per OS, `(os, "13.0")`.
    pub min_os: Vec<(Os, String)>,
    pub artifacts: Vec<Artifact>,
    pub assurance: Assurance,
}

impl Release {
    /// The artifact for `target`: platform match first (explicit fields, else name tokens),
    /// installable kinds before manual ones.
    #[must_use]
    pub fn artifact_for(&self, target: Target) -> Option<&Artifact> {
        let matches_target = |artifact: &&Artifact| {
            let os = artifact.os.or_else(|| os_from_name(&artifact.name));
            let arch = artifact.arch.or_else(|| arch_from_name(&artifact.name));
            let os_ok = os.map_or_else(
                || kind_fits_os(artifact.kind, target.os),
                |os| os == target.os,
            );
            os_ok && arch.is_none_or(|arch| arch == target.arch)
        };
        let mut candidates: Vec<&Artifact> = self.artifacts.iter().filter(matches_target).collect();
        candidates.sort_by_key(|artifact| !artifact.kind.installable());
        candidates.into_iter().next()
    }

    /// Minimum OS version this release needs on `os`.
    #[must_use]
    pub fn min_os_for(&self, os: Os) -> Option<&str> {
        self.min_os
            .iter()
            .find(|(candidate, _)| *candidate == os)
            .map(|(_, version)| version.as_str())
    }
}

fn kind_fits_os(kind: ArtifactKind, os: Os) -> bool {
    match kind {
        ArtifactKind::AppTarGz | ArtifactKind::Dmg => os == Os::Macos,
        ArtifactKind::AppImage => os == Os::Linux,
        ArtifactKind::TarGz => os == Os::Linux,
        ArtifactKind::WinZip => os == Os::Windows,
        ArtifactKind::Other => false,
    }
}

fn tokens(name: &str) -> Vec<String> {
    name.to_ascii_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

fn os_from_name(name: &str) -> Option<Os> {
    tokens(name).iter().find_map(|token| Os::parse(token))
}

fn arch_from_name(name: &str) -> Option<Arch> {
    tokens(name).iter().find_map(|token| Arch::parse(token))
}

/// `2026-12-01T10:00:00Z` (also with a fractional part or `+00:00`) as Unix seconds.
#[must_use]
pub fn parse_iso8601(text: &str) -> Option<u64> {
    let text = text.trim();
    let (date, time) = text.split_once(['T', ' '])?;
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: i64 = date.next()?.parse().ok()?;
    let day: i64 = date.next()?.parse().ok()?;
    let time = time.trim_end_matches('Z');
    let time = time.split(['+', '.']).next()?;
    let mut parts = time.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next().unwrap_or("0").parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// Names of the checksum and signature assets of a GitHub release.
pub const SUMS_NAME: &str = "SHA256SUMS";

/// A GitHub release as the release plus the URLs of its `SHA256SUMS` and signature assets.
#[derive(Clone, Debug)]
pub struct GithubRelease {
    pub release: Release,
    pub sums_url: Option<String>,
    pub sums_sig_url: Option<String>,
}

/// Parse the body of `GET /repos/{owner}/{repo}/releases` (an array) or `.../releases/latest`
/// (one object). Drafts and unparsable tags are skipped.
pub fn parse_github(body: &str) -> Result<Vec<GithubRelease>> {
    let value: serde_json::Value = serde_json::from_str(body)?;
    let items: Vec<serde_json::Value> = match value {
        serde_json::Value::Array(items) => items,
        object @ serde_json::Value::Object(_) => vec![object],
        _ => {
            return Err(PlatformError::Protocol(
                "release feed is not JSON objects".to_owned(),
            ));
        }
    };
    let mut out = Vec::new();
    for item in items {
        let Ok(raw) = serde_json::from_value::<GhRelease>(item) else {
            continue;
        };
        if raw.draft {
            continue;
        }
        let Ok(version) = Version::parse(&raw.tag_name) else {
            continue;
        };
        let find = |name: &str| {
            raw.assets
                .iter()
                .find(|asset| asset.name.eq_ignore_ascii_case(name))
                .map(|asset| asset.browser_download_url.clone())
        };
        let sums_url = find(SUMS_NAME);
        let sums_sig_url =
            find(&format!("{SUMS_NAME}.minisig")).or_else(|| find(&format!("{SUMS_NAME}.sig")));
        let artifacts = raw
            .assets
            .iter()
            .filter_map(|asset| {
                let kind = ArtifactKind::from_name(&asset.name)?;
                Some(Artifact {
                    name: asset.name.clone(),
                    url: asset.browser_download_url.clone(),
                    kind,
                    os: None,
                    arch: None,
                    size: asset.size,
                    sha256: None,
                })
            })
            .collect();
        out.push(GithubRelease {
            release: Release {
                prerelease: raw.prerelease || version.is_prerelease(),
                version,
                notes: raw.body.unwrap_or_default(),
                page_url: raw.html_url,
                published: raw.published_at.as_deref().and_then(parse_iso8601),
                min_os: Vec::new(),
                artifacts,
                assurance: Assurance::None,
            },
            sums_url,
            sums_sig_url,
        });
    }
    Ok(out)
}

#[derive(Deserialize)]
struct ManifestArtifact {
    #[serde(default)]
    name: String,
    url: String,
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    arch: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    notes_url: String,
    #[serde(default)]
    published: Option<String>,
    #[serde(default)]
    min_os: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    artifacts: Vec<ManifestArtifact>,
}

/// True when `body` is a Lumen manifest (JSON object with a numeric `schema`).
#[must_use]
pub fn looks_like_manifest(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .is_some_and(|value| {
            value
                .get("schema")
                .is_some_and(serde_json::Value::is_number)
        })
}

/// Parse a Lumen `latest.json` manifest. Artifact hashes are mandatory for installable kinds.
pub fn parse_manifest(body: &str) -> Result<Release> {
    let manifest: Manifest = serde_json::from_str(body)?;
    if manifest.schema != 1 {
        return Err(PlatformError::Protocol(format!(
            "unsupported manifest schema {}",
            manifest.schema
        )));
    }
    let version = Version::parse(&manifest.version)?;
    let mut artifacts = Vec::new();
    for raw in manifest.artifacts {
        let name = if raw.name.is_empty() {
            raw.url
                .rsplit('/')
                .next()
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("")
                .to_owned()
        } else {
            raw.name
        };
        let Some(kind) = ArtifactKind::from_name(&name) else {
            continue;
        };
        let sha256 = raw.sha256.map(|hash| hash.trim().to_ascii_lowercase());
        if let Some(hash) = &sha256
            && (hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(PlatformError::Protocol(format!(
                "artifact {name}: malformed sha256"
            )));
        }
        if kind.installable() && sha256.is_none() {
            return Err(PlatformError::Protocol(format!(
                "artifact {name} has no sha256"
            )));
        }
        artifacts.push(Artifact {
            name,
            url: raw.url,
            kind,
            os: raw.os.as_deref().and_then(Os::parse),
            arch: raw.arch.as_deref().and_then(Arch::parse),
            size: raw.size,
            sha256,
        });
    }
    Ok(Release {
        prerelease: version.is_prerelease(),
        version,
        notes: manifest.notes,
        page_url: manifest.notes_url,
        published: manifest.published.as_deref().and_then(parse_iso8601),
        min_os: manifest
            .min_os
            .into_iter()
            .filter_map(|(os, version)| Some((Os::parse(&os)?, version)))
            .collect(),
        artifacts,
        assurance: Assurance::None,
    })
}

/// The newest release `channel` offers (by version, not by list order).
#[must_use]
pub fn newest(releases: Vec<GithubRelease>, channel: Channel) -> Option<GithubRelease> {
    releases
        .into_iter()
        .filter(|candidate| channel.accepts(&candidate.release.version))
        .max_by(|a, b| a.release.version.cmp(&b.release.version))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = r#"[
      {"tag_name":"v0.3.0-beta.1","prerelease":true,"draft":false,"body":"beta notes","html_url":"https://h.invalid/b",
       "published_at":"2026-12-01T10:00:00Z","assets":[
         {"name":"Lumen-0.3.0-beta.1-macos-aarch64.app.tar.gz","browser_download_url":"https://h.invalid/a1","size":10},
         {"name":"SHA256SUMS","browser_download_url":"https://h.invalid/sums"},
         {"name":"SHA256SUMS.minisig","browser_download_url":"https://h.invalid/sums.minisig"}]},
      {"tag_name":"v0.2.0","prerelease":false,"body":"stable notes","html_url":"https://h.invalid/s","assets":[
         {"name":"Lumen-0.2.0.dmg","browser_download_url":"https://h.invalid/d"},
         {"name":"Lumen-0.2.0-macos-aarch64.app.tar.gz","browser_download_url":"https://h.invalid/m","size":5},
         {"name":"Lumen-0.2.0-macos-x86_64.app.tar.gz","browser_download_url":"https://h.invalid/mx"},
         {"name":"Lumen-x86_64-0.2.0.AppImage","browser_download_url":"https://h.invalid/l"},
         {"name":"Lumen-0.2.0-windows-x64.zip","browser_download_url":"https://h.invalid/w"}]},
      {"tag_name":"v9.9.9","draft":true,"assets":[]},
      {"tag_name":"nightly","assets":[]}
    ]"#;

    #[test]
    fn github_feed_skips_drafts_and_unparsable_tags() {
        let all = parse_github(GH).expect("parse");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].sums_url.as_deref(), Some("https://h.invalid/sums"));
        assert_eq!(
            all[0].sums_sig_url.as_deref(),
            Some("https://h.invalid/sums.minisig")
        );
        assert_eq!(all[0].release.published, Some(1_796_119_200));
        assert!(
            all[0]
                .release
                .artifacts
                .iter()
                .all(|a| a.name != "SHA256SUMS")
        );
    }

    #[test]
    fn channels_pick_the_newest_accepted_release() {
        let stable = newest(parse_github(GH).expect("p"), Channel::Stable).expect("stable");
        assert_eq!(stable.release.version.to_string(), "0.2.0");
        let beta = newest(parse_github(GH).expect("p"), Channel::Beta).expect("beta");
        assert_eq!(beta.release.version.to_string(), "0.3.0-beta.1");
    }

    #[test]
    fn artifacts_match_the_platform_by_name_tokens() {
        let release = newest(parse_github(GH).expect("p"), Channel::Stable)
            .expect("r")
            .release;
        let pick = |os, arch| {
            release
                .artifact_for(Target { os, arch })
                .map(|a| a.name.as_str())
        };
        assert_eq!(
            pick(Os::Macos, Arch::Aarch64),
            Some("Lumen-0.2.0-macos-aarch64.app.tar.gz")
        );
        assert_eq!(
            pick(Os::Macos, Arch::X86_64),
            Some("Lumen-0.2.0-macos-x86_64.app.tar.gz")
        );
        assert_eq!(
            pick(Os::Linux, Arch::X86_64),
            Some("Lumen-x86_64-0.2.0.AppImage")
        );
        assert_eq!(pick(Os::Linux, Arch::Aarch64), None);
        assert_eq!(
            pick(Os::Windows, Arch::X86_64),
            Some("Lumen-0.2.0-windows-x64.zip")
        );
    }

    #[test]
    fn manifest_requires_hashes_for_installable_artifacts() {
        let ok = r#"{"schema":1,"version":"0.4.0","notes":"n","published":"2026-12-02T00:00:00Z",
          "min_os":{"macos":"13.0"},
          "artifacts":[{"os":"macos","arch":"aarch64","url":"https://h.invalid/Lumen-0.4.0.app.tar.gz",
          "sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3}]}"#;
        assert!(looks_like_manifest(ok));
        let release = parse_manifest(ok).expect("manifest");
        assert_eq!(release.min_os_for(Os::Macos), Some("13.0"));
        assert_eq!(release.artifacts[0].kind, ArtifactKind::AppTarGz);
        let no_hash = ok.replace(
            r#""sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","#,
            "",
        );
        assert!(parse_manifest(&no_hash).is_err());
        let bad_hash = ok.replace("ba7816bf", "zz7816bf");
        assert!(parse_manifest(&bad_hash).is_err());
        assert!(parse_manifest(&ok.replace("\"schema\":1", "\"schema\":2")).is_err());
        assert!(!looks_like_manifest("[]"));
    }

    #[test]
    fn iso_dates_parse_to_epoch_seconds() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601("2000-03-01T00:00:01.5Z"), Some(951_868_801));
        assert_eq!(parse_iso8601("nope"), None);
        assert_eq!(parse_iso8601("2026-13-01T00:00:00Z"), None);
    }
}
