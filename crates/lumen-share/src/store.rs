//! On-disk sharing state under `<data dir>/shares`: the link index, the local companion bundle
//! copies and the settings file (`sharing.json`, 0600). Also the installed-skill provenance
//! registry (`skills-provenance.json`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bundle::{BundleKind, PackedBundle};
use crate::error::ShareError;

/// Directory under the data dir holding share records and companion bundles.
pub const SHARES_DIR: &str = "shares";
/// Settings file under the data dir.
pub const SETTINGS_FILE: &str = "sharing.json";
/// Installed skill provenance file under the data dir.
pub const PROVENANCE_FILE: &str = "skills-provenance.json";
const INDEX_FILE: &str = "index.json";

/// Where a published bundle lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinationKind {
    FileExport,
    Companion,
    GitHubGist,
    S3,
}

impl DestinationKind {
    /// Stable lowercase name.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::FileExport => "file_export",
            Self::Companion => "companion",
            Self::GitHubGist => "github_gist",
            Self::S3 => "s3",
        }
    }

    /// Parse a destination slug.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "file_export" | "file" => Some(Self::FileExport),
            "companion" | "local_link" => Some(Self::Companion),
            "github_gist" | "gist" => Some(Self::GitHubGist),
            "s3" => Some(Self::S3),
            _ => None,
        }
    }

    /// All destinations in settings order.
    pub const ALL: [Self; 4] = [
        Self::FileExport,
        Self::Companion,
        Self::GitHubGist,
        Self::S3,
    ];
}

/// One published link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedLink {
    pub id: String,
    pub kind: BundleKind,
    pub name: String,
    pub destination: DestinationKind,
    /// Link opened by a recipient, or the exported file path for file exports.
    pub url: String,
    #[serde(default)]
    pub local_path: Option<String>,
    #[serde(default)]
    pub remote_id: String,
    #[serde(default)]
    pub token: String,
    pub created_at: u64,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub bundle_sha256: String,
    #[serde(default)]
    pub bundle_bytes: u64,
}

impl SharedLink {
    /// True while the link is neither revoked nor expired.
    #[must_use]
    pub fn is_active(&self, now: u64) -> bool {
        !self.revoked && self.expires_at.is_none_or(|expires| now < expires)
    }
}

/// The local index of published links and companion bundle copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareStore {
    data_dir: PathBuf,
}

impl ShareStore {
    /// Store rooted at `data_dir/shares`.
    #[must_use]
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// Data directory.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Directory holding the index and bundle copies.
    #[must_use]
    pub fn root(&self) -> PathBuf {
        self.data_dir.join(SHARES_DIR)
    }

    /// Index file path.
    #[must_use]
    pub fn index_path(&self) -> PathBuf {
        self.root().join(INDEX_FILE)
    }

    /// Bundle path served by the companion route for `id`.
    #[must_use]
    pub fn bundle_path(&self, id: &str) -> PathBuf {
        self.root()
            .join(id)
            .join(format!("bundle.{}", crate::bundle::EXT))
    }

    /// Load the index; a missing file is an empty list, a corrupt file is an error.
    pub fn load(&self) -> Result<Vec<SharedLink>, ShareError> {
        let path = self.index_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(ShareError::Io(err.to_string())),
        };
        serde_json::from_str(&text)
            .map_err(|err| ShareError::Io(format!("share index is invalid: {err}")))
    }

    /// Load the index, returning an empty list when it is unreadable.
    #[must_use]
    pub fn load_or_empty(&self) -> Vec<SharedLink> {
        self.load().unwrap_or_default()
    }

    /// Save the whole index (0600).
    pub fn save(&self, links: &[SharedLink]) -> Result<(), ShareError> {
        let root = self.root();
        lumen_core::fsutil::ensure_private_dir(&root)?;
        let text =
            serde_json::to_string_pretty(links).map_err(|err| ShareError::Io(err.to_string()))?;
        lumen_core::fsutil::write_private(&self.index_path(), text)?;
        Ok(())
    }

    /// Insert or replace a link by id.
    pub fn upsert(&self, link: SharedLink) -> Result<(), ShareError> {
        let mut links = self.load().or_else(|err| {
            set_aside(&self.index_path()).map_err(|_| err)?;
            Ok::<_, ShareError>(Vec::new())
        })?;
        if let Some(existing) = links.iter_mut().find(|item| item.id == link.id) {
            *existing = link;
        } else {
            links.push(link);
        }
        self.save(&links)
    }

    /// Find a link by id.
    pub fn find(&self, id: &str) -> Result<Option<SharedLink>, ShareError> {
        Ok(self.load()?.into_iter().find(|link| link.id == id))
    }

    /// Mark a link revoked and remove a local companion bundle copy or exported file.
    pub fn revoke(&self, id: &str) -> Result<Option<SharedLink>, ShareError> {
        let mut links = self.load()?;
        let mut revoked = None;
        for link in &mut links {
            if link.id == id {
                link.revoked = true;
                if link.destination == DestinationKind::Companion {
                    let dir = self.root().join(&link.id);
                    let _ = fs::remove_dir_all(dir);
                } else if let Some(path) = &link.local_path {
                    let _ = fs::remove_file(path);
                }
                revoked = Some(link.clone());
                break;
            }
        }
        if revoked.is_some() {
            self.save(&links)?;
        }
        Ok(revoked)
    }

    /// Write a companion-served copy of `bundle` under `id` (0600).
    pub fn write_companion_bundle(
        &self,
        id: &str,
        bundle: &PackedBundle,
    ) -> Result<PathBuf, ShareError> {
        if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") {
            return Err(ShareError::Path(format!("invalid share id: {id}")));
        }
        let dir = self.root().join(id);
        lumen_core::fsutil::ensure_private_dir(&dir)?;
        let path = self.bundle_path(id);
        lumen_core::fsutil::write_private(&path, &bundle.bytes)?;
        Ok(path)
    }

    /// Read a companion-served bundle by id, after checking the token, expiry and revocation.
    pub fn read_companion_bundle(
        &self,
        id: &str,
        token: &str,
        now: u64,
    ) -> Result<Option<(SharedLink, Vec<u8>)>, ShareError> {
        let Some(link) = self.find(id)? else {
            return Ok(None);
        };
        if link.destination != DestinationKind::Companion
            || link.revoked
            || link.expires_at.is_some_and(|expires| now >= expires)
            || !constant_time_eq(link.token.as_bytes(), token.as_bytes())
        {
            return Ok(None);
        }
        let bytes = fs::read(self.bundle_path(id))?;
        Ok(Some((link, bytes)))
    }

    /// Delete a link record entirely (used by tests and cleanup).
    pub fn remove(&self, id: &str) -> Result<bool, ShareError> {
        let mut links = self.load()?;
        let before = links.len();
        links.retain(|link| link.id != id);
        if links.len() != before {
            self.save(&links)?;
            return Ok(true);
        }
        Ok(false)
    }
}

/// Constant-time byte comparison for share tokens.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in a.iter().zip(b) {
        diff |= left ^ right;
    }
    diff == 0
}

/// User-supplied S3-compatible target.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3Config {
    /// Endpoint origin with optional path prefix, e.g. `https://s3.us-east-1.amazonaws.com`.
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
    #[serde(default)]
    pub session_token: Option<String>,
    #[serde(default)]
    pub prefix: String,
    /// Optional public URL base to return instead of a presigned GET.
    #[serde(default)]
    pub public_base: Option<String>,
    /// Presigned GET lifetime in seconds (default 7 days).
    #[serde(default)]
    pub expiry_secs: Option<u64>,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("access_key", &self.access_key)
            .field("secret_key", &"[redacted]")
            .field(
                "session_token",
                &self.session_token.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

/// GitHub gist destination settings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GistConfig {
    /// Personal access token with the gist scope; when absent `gh` is used.
    #[serde(default)]
    pub token: Option<String>,
    /// API base; GitHub.com by default. A loopback HTTP base is accepted for local tests.
    #[serde(default = "default_gist_base")]
    pub base_url: String,
    /// Alternative `gh` program path.
    #[serde(default)]
    pub gh_program: Option<String>,
}

impl std::fmt::Debug for GistConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GistConfig")
            .field("token", &self.token.as_ref().map(|_| "[redacted]"))
            .field("base_url", &self.base_url)
            .finish()
    }
}

fn default_gist_base() -> String {
    "https://api.github.com".to_owned()
}

impl Default for GistConfig {
    fn default() -> Self {
        Self {
            token: None,
            base_url: default_gist_base(),
            gh_program: None,
        }
    }
}

/// Everything needed to publish to a non-local destination.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShareSettings {
    pub destination: DestinationKind,
    /// Base URL used for companion links; empty asks the running companion server.
    pub companion_base: String,
    /// Companion link lifetime in seconds (default 7 days).
    pub companion_expiry_secs: u64,
    pub gist: GistConfig,
    pub s3: Option<S3Config>,
}

impl Default for ShareSettings {
    fn default() -> Self {
        Self {
            destination: DestinationKind::FileExport,
            companion_base: String::new(),
            companion_expiry_secs: 7 * 24 * 3_600,
            gist: GistConfig::default(),
            s3: None,
        }
    }
}

impl ShareSettings {
    /// Load `<data dir>/sharing.json`; missing file gives defaults.
    pub fn load(data_dir: &Path) -> Result<Self, ShareError> {
        let path = data_dir.join(SETTINGS_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(ShareError::Io(err.to_string())),
        };
        serde_json::from_str(&text)
            .map_err(|err| ShareError::Config(format!("sharing.json is invalid: {err}")))
    }

    /// Save `<data dir>/sharing.json` with private mode.
    pub fn save(&self, data_dir: &Path) -> Result<(), ShareError> {
        lumen_core::fsutil::ensure_private_dir(data_dir)?;
        let text =
            serde_json::to_string_pretty(self).map_err(|err| ShareError::Io(err.to_string()))?;
        lumen_core::fsutil::write_private(&data_dir.join(SETTINGS_FILE), text)?;
        Ok(())
    }
}

/// One installed skill's provenance and freshness metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillProvenance {
    pub name: String,
    /// Local directory containing the installed `SKILL.md`.
    pub install_path: String,
    /// Origin kind: `url`, `git`, `bundle` or `path`.
    pub source_kind: String,
    /// Origin URL or path.
    pub source_url: String,
    /// Bundle or content digest at install time.
    pub digest: String,
    pub installed_at: u64,
    #[serde(default)]
    pub fetched_at: u64,
    #[serde(default)]
    pub bundle_created_at: u64,
    #[serde(default)]
    pub etag: String,
    #[serde(default)]
    pub last_modified: String,
    #[serde(default)]
    pub commit: String,
    /// Trusted after the user reviewed the file list and script flags.
    #[serde(default)]
    pub trusted: bool,
}

/// Registry of installed skills under `<data dir>/skills-provenance.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvenanceStore {
    data_dir: PathBuf,
}

impl ProvenanceStore {
    /// Store under `data_dir`.
    #[must_use]
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// File path.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.data_dir.join(PROVENANCE_FILE)
    }

    /// Load every record.
    pub fn load(&self) -> Result<Vec<SkillProvenance>, ShareError> {
        let path = self.path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(ShareError::Io(err.to_string())),
        };
        serde_json::from_str(&text)
            .map_err(|err| ShareError::Io(format!("provenance registry is invalid: {err}")))
    }

    /// Load or empty on failure.
    #[must_use]
    pub fn load_or_empty(&self) -> Vec<SkillProvenance> {
        self.load().unwrap_or_default()
    }

    /// Save records (0600).
    pub fn save(&self, records: &[SkillProvenance]) -> Result<(), ShareError> {
        lumen_core::fsutil::ensure_private_dir(&self.data_dir)?;
        let text =
            serde_json::to_string_pretty(records).map_err(|err| ShareError::Io(err.to_string()))?;
        lumen_core::fsutil::write_private(&self.path(), text)?;
        Ok(())
    }

    /// Insert or replace a record by install path.
    pub fn upsert(&self, record: SkillProvenance) -> Result<(), ShareError> {
        let mut records = self.load().or_else(|err| {
            set_aside(&self.path()).map_err(|_| err)?;
            Ok::<_, ShareError>(Vec::new())
        })?;
        if let Some(existing) = records
            .iter_mut()
            .find(|item| item.install_path == record.install_path)
        {
            *existing = record;
        } else {
            records.push(record);
        }
        records.sort_by(|a, b| a.name.cmp(&b.name));
        self.save(&records)
    }
}

/// Keep an index that cannot be read beside the new one instead of writing over it.
fn set_aside(path: &Path) -> std::io::Result<()> {
    fs::rename(path, path.with_extension("json.bad"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-share", label)
    }

    #[test]
    fn store_round_trip_and_revoke() {
        let dir = temp_dir("store");
        let store = ShareStore::new(&*dir);
        let link = SharedLink {
            id: "abc".into(),
            kind: BundleKind::Skills,
            name: "Alpha".into(),
            destination: DestinationKind::FileExport,
            url: "/tmp/a.lumenshare".into(),
            local_path: None,
            remote_id: String::new(),
            token: String::new(),
            created_at: 10,
            expires_at: None,
            revoked: false,
            bundle_sha256: "x".into(),
            bundle_bytes: 1,
        };
        store.upsert(link.clone()).expect("upsert");
        assert_eq!(store.load().expect("load"), vec![link.clone()]);
        assert!(link.is_active(11));
        let revoked = store.revoke("abc").expect("revoke").expect("found");
        assert!(revoked.revoked);
        assert!(!revoked.is_active(11));
    }

    #[test]
    fn companion_token_expiry_and_revocation_checked() {
        let dir = temp_dir("companion");
        let store = ShareStore::new(&*dir);
        let packed = crate::bundle::pack(
            BundleKind::Artifact,
            &crate::bundle::BundleMeta {
                name: "Note".into(),
                ..crate::bundle::BundleMeta::default()
            },
            vec![crate::bundle::BundleFile::new(
                "artifact/a.txt",
                b"hello".to_vec(),
            )],
        )
        .expect("pack");
        store.write_companion_bundle("id1", &packed).expect("write");
        let link = SharedLink {
            id: "id1".into(),
            kind: BundleKind::Artifact,
            name: "Note".into(),
            destination: DestinationKind::Companion,
            url: "http://127.0.0.1:7341/s/id1/tok".into(),
            local_path: None,
            remote_id: String::new(),
            token: "tok".into(),
            created_at: 0,
            expires_at: Some(100),
            revoked: false,
            bundle_sha256: "x".into(),
            bundle_bytes: 1,
        };
        store.upsert(link).expect("upsert");
        assert!(
            store
                .read_companion_bundle("id1", "tok", 50)
                .expect("ok")
                .is_some()
        );
        assert!(
            store
                .read_companion_bundle("id1", "bad", 50)
                .expect("ok")
                .is_none()
        );
        assert!(
            store
                .read_companion_bundle("id1", "tok", 100)
                .expect("ok")
                .is_none()
        );
        store.revoke("id1").expect("revoke");
        assert!(
            store
                .read_companion_bundle("id1", "tok", 50)
                .expect("ok")
                .is_none()
        );
    }

    #[test]
    fn provenance_registry_round_trip() {
        let dir = temp_dir("prov");
        let store = ProvenanceStore::new(&*dir);
        let record = SkillProvenance {
            name: "Alpha".into(),
            install_path: "/w/.lumen/skills/alpha".into(),
            source_kind: "bundle".into(),
            source_url: "file:///x.lumenshare".into(),
            digest: "abc".into(),
            installed_at: 5,
            fetched_at: 5,
            bundle_created_at: 0,
            etag: String::new(),
            last_modified: String::new(),
            commit: String::new(),
            trusted: true,
        };
        store.upsert(record.clone()).expect("upsert");
        assert_eq!(store.load().expect("load"), vec![record]);
    }

    #[test]
    fn an_unreadable_index_is_kept_when_a_record_is_added() {
        let dir = temp_dir("bad-index");
        let store = ShareStore::new(&*dir);
        store.save(&[]).expect("create");
        fs::write(store.index_path(), "not json").expect("damage");
        let link: SharedLink = SharedLink {
            id: "abc".into(),
            kind: BundleKind::Skills,
            name: "Alpha".into(),
            destination: DestinationKind::FileExport,
            url: String::new(),
            remote_id: String::new(),
            local_path: None,
            token: String::new(),
            created_at: 1,
            expires_at: None,
            revoked: false,
            bundle_sha256: String::new(),
            bundle_bytes: 0,
        };
        store.upsert(link).expect("add");
        let kept = fs::read_to_string(store.index_path().with_extension("json.bad"));
        assert_eq!(kept.expect("kept"), "not json");
    }
}
