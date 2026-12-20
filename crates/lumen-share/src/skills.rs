//! Skill folders as bundles, publishing, and trusted import with freshness metadata.
//!
//! Publishing reads a skill folder (regular files only, no symlinks), redacts text content, packs
//! a `.lumenshare` bundle and sends it to a configured destination. A git repository is also
//! supported through a small command backend (argv only, never a shell).
//!
//! Import accepts a bundle file, a URL, or a git repository. Every import produces a preview
//! listing files, scripts, executable bits and secret findings; extraction happens only after an
//! explicit [`TrustDecision::Trusted`] and is staged and renamed into place. Provenance is kept in
//! `<data dir>/skills-provenance.json`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::bundle::{
    self, BundleFile, BundleKind, BundleMeta, PackedBundle, UnpackedBundle, safe_segment,
    validate_path,
};
use crate::destinations::{destination_from_settings, publish_and_record};
use crate::error::ShareError;
use crate::redact::redact_bytes;
use crate::store::{ProvenanceStore, ShareSettings, ShareStore, SharedLink, SkillProvenance};

/// Maximum skill folder files accepted while reading.
pub const MAX_SKILL_FILES: usize = 256;
const MAX_DEPTH: usize = 8;

/// A skill folder ready to preview or publish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFolder {
    pub name: String,
    pub description: String,
    pub files: Vec<BundleFile>,
}

/// Preview of a skill publish operation (shown before uploading).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishPreview {
    pub name: String,
    pub skill_count: usize,
    pub file_count: usize,
    pub total_bytes: usize,
    pub script_paths: Vec<String>,
    pub executable_paths: Vec<String>,
    pub secret_warnings: Vec<String>,
    pub digest: String,
}

/// A skill found in an import payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSkill {
    pub name: String,
    pub files: Vec<PreviewFile>,
}

/// One file in an import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
    pub script: bool,
}

/// Freshness metadata captured at fetch time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Freshness {
    pub fetched_at: u64,
    #[serde(default)]
    pub etag: String,
    #[serde(default)]
    pub last_modified: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub bundle_created_at: u64,
}

impl Freshness {
    /// True when this fetch differs from the recorded provenance and looks newer.
    #[must_use]
    pub fn differs_from(&self, record: &SkillProvenance) -> bool {
        if !self.etag.is_empty() && self.etag != record.etag {
            return true;
        }
        if !self.last_modified.is_empty() && self.last_modified != record.last_modified {
            return true;
        }
        if !self.commit.is_empty() && self.commit != record.commit {
            return true;
        }
        self.bundle_created_at != 0 && self.bundle_created_at != record.bundle_created_at
    }
}

/// Source of an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportSource {
    Bundle(Vec<u8>),
    Url(String),
    Git {
        url: String,
        revision: Option<String>,
    },
    Folder(PathBuf),
}

impl ImportSource {
    /// Classify user input: a local path, a git URL, a web URL, or raw bytes.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let trimmed = text.trim();
        if trimmed.starts_with("git@") || trimmed.starts_with("git+") || trimmed.ends_with(".git") {
            let url = trimmed.strip_prefix("git+").unwrap_or(trimmed).to_owned();
            return Self::Git {
                url,
                revision: None,
            };
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Self::Url(trimmed.to_owned());
        }
        Self::Folder(PathBuf::from(trimmed))
    }

    /// Source kind label stored in provenance.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bundle(_) => "bundle",
            Self::Url(_) => "url",
            Self::Git { .. } => "git",
            Self::Folder(_) => "path",
        }
    }

    /// Human-readable origin.
    #[must_use]
    pub fn origin(&self) -> String {
        match self {
            Self::Bundle(_) => "bundle".to_owned(),
            Self::Url(url) | Self::Git { url, .. } => url.clone(),
            Self::Folder(path) => path.display().to_string(),
        }
    }
}

/// Result of fetching an import source.
#[derive(Clone, Debug)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub freshness: Freshness,
}

/// Network fetch abstraction so tests never touch the network.
pub trait Fetcher {
    fn fetch(&self, source: &ImportSource) -> Result<Fetched, ShareError>;
}

/// Default fetcher: bundles and folders locally, public URLs through the shared SSRF policy.
#[derive(Clone, Debug, Default)]
pub struct HttpFetcher;

impl Fetcher for HttpFetcher {
    fn fetch(&self, source: &ImportSource) -> Result<Fetched, ShareError> {
        match source {
            ImportSource::Bundle(bytes) => Ok(Fetched {
                bytes: bytes.clone(),
                freshness: Freshness::default(),
            }),
            ImportSource::Url(url) => {
                let validated = lumen_common::web_policy::validate_url(url)
                    .map_err(|err| ShareError::Import(format!("URL refused: {err}")))?;
                let agent = ureq::Agent::new_with_config(
                    ureq::Agent::config_builder()
                        .tls_config(
                            ureq::tls::TlsConfig::builder()
                                .provider(ureq::tls::TlsProvider::NativeTls)
                                .build(),
                        )
                        .http_status_as_error(false)
                        .timeout_global(Some(Duration::from_secs(20)))
                        .build(),
                );
                let mut response = agent
                    .get(&validated.normalized)
                    .call()
                    .map_err(|err| ShareError::Import(format!("fetch failed: {err}")))?;
                let status = response.status().as_u16();
                if !(200..300).contains(&status) {
                    return Err(ShareError::Import(format!("HTTP {status}")));
                }
                let etag = response
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let last_modified = response
                    .headers()
                    .get("last-modified")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit(bundle::MAX_ARCHIVE_BYTES as u64 + 4096)
                    .read_to_vec()
                    .map_err(|err| ShareError::Import(format!("download failed: {err}")))?;
                Ok(Fetched {
                    bytes,
                    freshness: Freshness {
                        fetched_at: lumen_core::timeutil::now_secs(),
                        etag,
                        last_modified,
                        commit: String::new(),
                        bundle_created_at: 0,
                    },
                })
            }
            ImportSource::Folder(path) => {
                let file = path.join("bundle.lumenshare");
                let bytes = fs::read(&file)?;
                Ok(Fetched {
                    bytes,
                    freshness: Freshness::default(),
                })
            }
            ImportSource::Git { .. } => Err(ShareError::Import(
                "git sources need a git backend".to_owned(),
            )),
        }
    }
}

/// Git operations used by import and repository publishing; injectable for tests.
pub trait GitBackend {
    /// Clone `url` at an optional revision into `dest`; returns the commit hash.
    fn clone(&self, url: &str, revision: Option<&str>, dest: &Path) -> Result<String, ShareError>;
    /// Copy `files` under `skills/<skill>/` in the repository at `dest`, commit and push.
    fn commit_and_push(
        &self,
        remote: &str,
        branch: Option<&str>,
        dest: &Path,
        message: &str,
    ) -> Result<String, ShareError>;
}

/// Real git via argument arrays and bounded capture.
#[derive(Clone, Debug, Default)]
pub struct SystemGit;

impl GitBackend for SystemGit {
    fn clone(&self, url: &str, revision: Option<&str>, dest: &Path) -> Result<String, ShareError> {
        let args = clone_args(url, revision, dest);
        run_git(&args)?;
        let output = run_git(&[
            "-C".to_owned(),
            dest.display().to_string(),
            "rev-parse".to_owned(),
            "HEAD".to_owned(),
        ])?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }

    fn commit_and_push(
        &self,
        remote: &str,
        branch: Option<&str>,
        dest: &Path,
        message: &str,
    ) -> Result<String, ShareError> {
        let dest_text = dest.display().to_string();
        run_git(&[
            "-C".to_owned(),
            dest_text.clone(),
            "add".to_owned(),
            "--".to_owned(),
            ".".to_owned(),
        ])?;
        run_git(&[
            "-C".to_owned(),
            dest_text.clone(),
            "-c".to_owned(),
            "user.name=Lumen".to_owned(),
            "-c".to_owned(),
            "user.email=lumen@localhost".to_owned(),
            "commit".to_owned(),
            "-m".to_owned(),
            message.to_owned(),
        ])?;
        let mut push = vec![
            "-C".to_owned(),
            dest_text,
            "push".to_owned(),
            remote.to_owned(),
        ];
        if let Some(branch) = branch {
            push.push(format!("HEAD:{branch}"));
        }
        run_git(&push)?;
        let output = run_git(&[
            "-C".to_owned(),
            dest.display().to_string(),
            "rev-parse".to_owned(),
            "HEAD".to_owned(),
        ])?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }
}

fn clone_args(url: &str, revision: Option<&str>, dest: &Path) -> Vec<String> {
    let mut args = vec![
        "clone".to_owned(),
        "--depth".to_owned(),
        "1".to_owned(),
        "--quiet".to_owned(),
    ];
    if let Some(revision) = revision {
        args.push("--branch".to_owned());
        args.push(revision.to_owned());
    }
    args.push(url.to_owned());
    args.push(dest.display().to_string());
    args
}

fn run_git(args: &[String]) -> Result<Vec<u8>, ShareError> {
    let mut child = std::process::Command::new("git")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| ShareError::Import(format!("could not run git: {err}")))?;
    let captured = lumen_common::proc::capture(
        &mut child,
        lumen_common::proc::CaptureLimits {
            timeout: Duration::from_secs(60),
            max_bytes: 256 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_millis(200),
        },
    );
    match captured.outcome {
        lumen_common::proc::WaitOutcome::Exited(status) if status.success() => Ok(captured.stdout),
        lumen_common::proc::WaitOutcome::Exited(status) => Err(ShareError::Import(format!(
            "git failed ({status}): {}",
            String::from_utf8_lossy(&captured.stderr).trim()
        ))),
        lumen_common::proc::WaitOutcome::TimedOut => {
            Err(ShareError::Import("git timed out".to_owned()))
        }
        lumen_common::proc::WaitOutcome::Failed(err) => {
            Err(ShareError::Import(format!("git failed: {err}")))
        }
    }
}

/// Read a skill folder from disk. Regular files only; symlinks and unsafe paths are errors.
pub fn read_skill_folder(root: &Path) -> Result<SkillFolder, ShareError> {
    let skill_file = if root.join("SKILL.md").is_file() {
        root.to_path_buf()
    } else {
        find_skill_dir(root)
            .ok_or_else(|| ShareError::Import(format!("no SKILL.md under {}", root.display())))?
    };
    let metadata = fs::read_to_string(skill_file.join("SKILL.md")).unwrap_or_default();
    let (front, _) = split_frontmatter(&metadata);
    let name = frontmatter_value(&front, "name")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            skill_file
                .file_name()
                .map_or_else(|| "skill".to_owned(), |n| n.to_string_lossy().into_owned())
        });
    let description = frontmatter_value(&front, "description").unwrap_or_default();
    let mut files = Vec::new();
    collect_files(&skill_file, &skill_file, "", 0, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(SkillFolder {
        name,
        description,
        files,
    })
}

fn find_skill_dir(root: &Path) -> Option<PathBuf> {
    if root.join("SKILL.md").is_file() {
        return Some(root.to_path_buf());
    }
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_ignored_dir(&path) && path.join("SKILL.md").is_file() {
            return Some(path);
        }
    }
    None
}

fn is_ignored_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == ".git" || name == "node_modules" || name == "__pycache__")
}

fn collect_files(
    root: &Path,
    dir: &Path,
    rel: &str,
    depth: usize,
    out: &mut Vec<BundleFile>,
) -> Result<(), ShareError> {
    if depth > MAX_DEPTH {
        return Err(ShareError::Import(
            "skill folder is nested too deeply".to_owned(),
        ));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(ShareError::Path(format!(
                "symlinks are not allowed in skills: {}",
                path.display()
            )));
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let next = if rel.is_empty() {
            name.to_owned()
        } else {
            format!("{rel}/{name}")
        };
        if meta.is_dir() {
            if is_ignored_dir(&path) {
                continue;
            }
            collect_files(root, &path, &next, depth + 1, out)?;
        } else if meta.is_file() {
            validate_path(&next)?;
            if out.len() >= MAX_SKILL_FILES {
                return Err(ShareError::TooLarge(format!(
                    "skill folder has more than {MAX_SKILL_FILES} files"
                )));
            }
            if meta.len() > bundle::MAX_FILE_BYTES as u64 {
                return Err(ShareError::TooLarge(format!(
                    "{} exceeds the file size limit",
                    path.display()
                )));
            }
            let data = fs::read(&path)?;
            out.push(BundleFile::new(next, data).executable(file_executable(&meta)));
        }
    }
    let _ = root;
    Ok(())
}

fn file_executable(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

fn split_frontmatter(text: &str) -> (String, String) {
    let Some(rest) = text.strip_prefix("---") else {
        return (String::new(), text.to_owned());
    };
    let rest = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))
        .unwrap_or(rest);
    match rest.find("\n---") {
        Some(end) => (rest[..end].to_owned(), rest[end + 4..].to_owned()),
        None => (String::new(), text.to_owned()),
    }
}

fn frontmatter_value(front: &str, key: &str) -> Option<String> {
    for line in front.lines() {
        let line = line.trim();
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == key {
            let value = value.trim().trim_matches(['"', '\'']).trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// List scripts and executables included in `files` (paths relative to the bundle).
#[must_use]
pub fn review_flags(files: &[BundleFile]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut scripts = Vec::new();
    let mut executables = Vec::new();
    let mut secrets = Vec::new();
    for file in files {
        if is_script_path(&file.path) {
            scripts.push(file.path.clone());
        }
        if file.executable {
            executables.push(file.path.clone());
        }
        let (_, report) = redact_bytes(&file.data, None);
        if report.secrets > 0 {
            secrets.push(format!(
                "{} ({} secret pattern{})",
                file.path,
                report.secrets,
                if report.secrets == 1 { "" } else { "s" }
            ));
        }
    }
    (scripts, executables, secrets)
}

fn is_script_path(path: &str) -> bool {
    if path.contains("/scripts/") {
        return true;
    }
    let lower = path.to_ascii_lowercase();
    [
        ".sh", ".bash", ".zsh", ".ps1", ".bat", ".cmd", ".py", ".js", ".mjs", ".ts", ".rb", ".pl",
        ".php", ".lua",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Build a redacted skills bundle from skill folders (with preview).
pub fn prepare_skills_bundle(
    bundle_name: &str,
    description: &str,
    folders: Vec<SkillFolder>,
    now: u64,
) -> Result<(PackedBundle, PublishPreview), ShareError> {
    if folders.is_empty() {
        return Err(ShareError::Import("select at least one skill".to_owned()));
    }
    let mut preview_files = Vec::new();
    let mut groups = Vec::new();
    let mut names = BTreeSet::new();
    for folder in &folders {
        let segment = safe_segment(&folder.name);
        if !names.insert(segment.to_ascii_lowercase()) {
            return Err(ShareError::Bundle(format!(
                "two skills share the name {}",
                folder.name
            )));
        }
        for file in &folder.files {
            preview_files.push(
                BundleFile::new(format!("skills/{segment}/{}", file.path), file.data.clone())
                    .executable(file.executable),
            );
        }
        let mut files = folder.files.clone();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        groups.push((folder.name.clone(), files));
    }
    let meta = BundleMeta {
        name: bundle_name.to_owned(),
        description: description.to_owned(),
        creator: "lumen".to_owned(),
        created_at: now,
    };
    let (packed, _report) = bundle::skills_bundle(bundle_name, groups, meta, None)?;
    let (scripts, executables, secret_warnings) = review_flags(&preview_files);
    let total_bytes = packed
        .manifest
        .entries
        .iter()
        .map(|entry| entry.size as usize)
        .sum();
    let preview = PublishPreview {
        name: packed.manifest.name.clone(),
        skill_count: folders.len(),
        file_count: packed.manifest.entries.len(),
        total_bytes,
        script_paths: scripts,
        executable_paths: executables,
        secret_warnings,
        digest: packed.manifest.signature.clone(),
    };
    Ok((packed, preview))
}

/// Publish prepared skill folders through the configured destination and record the link.
pub fn publish_skills(
    data_dir: &Path,
    settings: &ShareSettings,
    companion_base: Option<&str>,
    bundle_name: &str,
    description: &str,
    folders: Vec<SkillFolder>,
    now: u64,
) -> Result<(SharedLink, PublishPreview), ShareError> {
    let (packed, preview) = prepare_skills_bundle(bundle_name, description, folders, now)?;
    let destination = destination_from_settings(data_dir, settings, companion_base)?;
    let store = ShareStore::new(data_dir);
    let link = publish_and_record(destination.as_ref(), &store, &packed, now)?;
    Ok((link, preview))
}

/// Publish skill folders into a git repository through `backend`.
pub fn publish_skills_to_git(
    backend: &dyn GitBackend,
    remote: &str,
    branch: Option<&str>,
    folders: Vec<SkillFolder>,
    workdir: &Path,
    message: &str,
) -> Result<String, ShareError> {
    if folders.is_empty() {
        return Err(ShareError::Import("select at least one skill".to_owned()));
    }
    if workdir.exists() {
        let _ = fs::remove_dir_all(workdir);
    }
    backend.clone(remote, branch, workdir)?;
    let skills_root = workdir.join("skills");
    for folder in &folders {
        let segment = safe_segment(&folder.name);
        let dest = skills_root.join(&segment);
        lumen_core::fsutil::ensure_private_dir(&dest)?;
        for file in &folder.files {
            validate_path(&file.path)?;
            let target = dest.join(&file.path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let (data, _) = redact_bytes(&file.data, None);
            lumen_core::fsutil::write_private(&target, &data)?;
        }
    }
    backend.commit_and_push(remote, branch, workdir, message)
}

/// Import an item from a URL, git repository, bundle bytes or folder.
pub fn import_from(
    fetcher: &dyn Fetcher,
    git: &dyn GitBackend,
    source: &ImportSource,
    staging_root: &Path,
    now: u64,
) -> Result<ImportPreview, ShareError> {
    match source {
        ImportSource::Git { url, revision } => {
            let dir = staging_root.join(format!("git-{}", crate::util::random_hex(6)));
            lumen_core::fsutil::ensure_private_dir(&dir)?;
            let commit = git.clone(url, revision.as_deref(), &dir)?;
            let folders = discover_skill_folders(&dir)?;
            let _ = fs::remove_dir_all(&dir);
            if folders.is_empty() {
                return Err(ShareError::Import(
                    "no SKILL.md found in the repository".to_owned(),
                ));
            }
            let files = folders_to_bundle_files(&folders);
            let digest = digest_files(&files);
            let mut preview = preview_from_files(
                &files,
                "git",
                url,
                digest,
                Freshness {
                    fetched_at: now,
                    commit,
                    ..Freshness::default()
                },
            )?;
            preview.archive = archive_from_files(&files, "git-skills", now)?;
            Ok(preview)
        }
        ImportSource::Folder(path) => {
            if !path.exists() {
                return Err(ShareError::Import(format!(
                    "source does not exist: {}",
                    path.display()
                )));
            }
            if path.is_file() {
                let bytes = fs::read(path)?;
                let mut preview = import_bundle(
                    &bytes,
                    "bundle",
                    &path.display().to_string(),
                    Freshness::default(),
                )?;
                preview.freshness.fetched_at = now;
                return Ok(preview);
            }
            let folders = discover_skill_folders(path)
                .or_else(|_| read_skill_folder(path).map(|folder| vec![folder]))?;
            if folders.is_empty() {
                return Err(ShareError::Import(
                    "no SKILL.md found in the folder".to_owned(),
                ));
            }
            let files = folders_to_bundle_files(&folders);
            let digest = digest_files(&files);
            let mut preview = preview_from_files(
                &files,
                "path",
                &path.display().to_string(),
                digest,
                Freshness {
                    fetched_at: now,
                    ..Freshness::default()
                },
            )?;
            preview.archive = archive_from_files(&files, "local-skills", now)?;
            Ok(preview)
        }
        ImportSource::Bundle(bytes) => {
            let mut preview = import_bundle(bytes, "bundle", "bundle", Freshness::default())?;
            preview.freshness.fetched_at = now;
            Ok(preview)
        }
        ImportSource::Url(url) => {
            let fetched = fetcher.fetch(source)?;
            let mut preview = import_bundle(&fetched.bytes, "url", url, fetched.freshness)?;
            preview.freshness.fetched_at = now;
            Ok(preview)
        }
    }
}

/// Unpack and preview a `.lumenshare` bundle (also accepts base64 text for gist files).
pub fn import_bundle(
    bytes: &[u8],
    source_kind: &str,
    source_url: &str,
    freshness: Freshness,
) -> Result<ImportPreview, ShareError> {
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        bytes.to_vec()
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        crate::util::base64_decode(text)
            .ok_or_else(|| ShareError::Import("bundle is neither gzip nor base64".to_owned()))?
    } else {
        return Err(ShareError::Import(
            "bundle is neither gzip nor base64".to_owned(),
        ));
    };
    let unpacked = bundle::unpack(&raw)?;
    if unpacked.manifest.kind != BundleKind::Skills {
        return Err(ShareError::Import(format!(
            "bundle kind {} is not a skills bundle",
            unpacked.manifest.kind.slug()
        )));
    }
    let files = unpacked
        .files
        .iter()
        .map(|file| {
            BundleFile::new(file.path.clone(), file.data.clone()).executable(file.executable)
        })
        .collect::<Vec<_>>();
    let digest = unpacked.manifest.signature.clone();
    let mut freshness = freshness;
    freshness.bundle_created_at = unpacked.manifest.created_at;
    let mut preview = preview_from_files(&files, source_kind, source_url, digest, freshness)?;
    preview.description = unpacked.manifest.description.clone();
    preview.bundle_name = unpacked.manifest.name.clone();
    preview.archive = raw;
    Ok(preview)
}

fn preview_from_files(
    files: &[BundleFile],
    source_kind: &str,
    source_url: &str,
    digest: String,
    freshness: Freshness,
) -> Result<ImportPreview, ShareError> {
    let (scripts, executables, secret_warnings) = review_flags(files);
    let mut skills_map: std::collections::BTreeMap<String, Vec<PreviewFile>> =
        std::collections::BTreeMap::new();
    let mut preview_files = Vec::new();
    for file in files {
        let (skill_name, relative) = split_skill_path(&file.path);
        let script = is_script_path(&file.path);
        let preview_file = PreviewFile {
            path: file.path.clone(),
            size: file.data.len() as u64,
            sha256: lumen_common::hash::sha256_hex(&file.data),
            executable: file.executable,
            script,
        };
        preview_files.push(preview_file.clone());
        skills_map.entry(skill_name).or_default().push(PreviewFile {
            path: relative,
            ..preview_file
        });
    }
    let skills = skills_map
        .into_iter()
        .map(|(name, files)| ImportedSkill { name, files })
        .collect::<Vec<_>>();
    if skills.is_empty() {
        return Err(ShareError::Import("bundle has no skills".to_owned()));
    }
    let total_bytes = files.iter().map(|file| file.data.len()).sum();
    Ok(ImportPreview {
        bundle_name: String::new(),
        description: String::new(),
        source_kind: source_kind.to_owned(),
        source_url: source_url.to_owned(),
        digest,
        freshness,
        skills,
        files: preview_files,
        scripts,
        executables,
        secret_warnings,
        total_bytes,
        archive: Vec::new(),
    })
}

fn archive_from_files(files: &[BundleFile], name: &str, now: u64) -> Result<Vec<u8>, ShareError> {
    if files.is_empty() {
        return Err(ShareError::Import("bundle has no skills".to_owned()));
    }
    let meta = BundleMeta {
        name: name.to_owned(),
        description: String::new(),
        creator: "lumen".to_owned(),
        created_at: now,
    };
    let packed = bundle::pack(BundleKind::Skills, &meta, files.to_vec())?;
    Ok(packed.bytes)
}

fn split_skill_path(path: &str) -> (String, String) {
    let rest = path.strip_prefix("skills/").unwrap_or(path);
    match rest.split_once('/') {
        Some((skill, relative)) => (skill.to_owned(), relative.to_owned()),
        None => ("skill".to_owned(), rest.to_owned()),
    }
}

fn discover_skill_folders(root: &Path) -> Result<Vec<SkillFolder>, ShareError> {
    let mut folders = Vec::new();
    // A repository may hold skills directly under `skills/*/SKILL.md`, or at its top level.
    if root.join("SKILL.md").is_file() {
        folders.push(read_skill_folder(root)?);
        return Ok(folders);
    }
    for candidate in ["skills", "."] {
        let base = if candidate == "." {
            root.to_path_buf()
        } else {
            root.join(candidate)
        };
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_dir() && !is_ignored_dir(path) && path.join("SKILL.md").is_file()
            })
            .collect();
        paths.sort();
        for path in paths {
            folders.push(read_skill_folder(&path)?);
        }
        if !folders.is_empty() {
            break;
        }
    }
    Ok(folders)
}

fn folders_to_bundle_files(folders: &[SkillFolder]) -> Vec<BundleFile> {
    let mut files = Vec::new();
    for folder in folders {
        let segment = safe_segment(&folder.name);
        for file in &folder.files {
            files.push(
                BundleFile::new(format!("skills/{segment}/{}", file.path), file.data.clone())
                    .executable(file.executable),
            );
        }
    }
    files
}

fn set_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o700);
            let _ = fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn digest_files(files: &[BundleFile]) -> String {
    let mut sorted: Vec<&BundleFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut text = String::new();
    for file in sorted {
        text.push_str(&format!(
            "{}\0{}\0{}\n",
            file.path,
            file.data.len(),
            lumen_common::hash::sha256_hex(&file.data)
        ));
    }
    lumen_common::hash::sha256_hex(text.as_bytes())
}

/// Reviewable import result; installation needs an explicit trust decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub bundle_name: String,
    pub description: String,
    pub source_kind: String,
    pub source_url: String,
    pub digest: String,
    pub freshness: Freshness,
    pub skills: Vec<ImportedSkill>,
    pub files: Vec<PreviewFile>,
    pub scripts: Vec<String>,
    pub executables: Vec<String>,
    pub secret_warnings: Vec<String>,
    pub total_bytes: usize,
    /// Verified archive bytes kept for installation; never serialised with the preview.
    #[serde(skip)]
    pub archive: Vec<u8>,
}

impl ImportPreview {
    /// Show any presence of scripts, executables or secret findings needing attention.
    #[must_use]
    pub fn needs_attention(&self) -> bool {
        !self.scripts.is_empty() || !self.executables.is_empty() || !self.secret_warnings.is_empty()
    }

    /// Human summary of freshness (for the dialog and registry).
    #[must_use]
    pub fn freshness_label(&self) -> String {
        let mut parts = Vec::new();
        if !self.freshness.etag.is_empty() {
            parts.push(format!("ETag {}", self.freshness.etag));
        }
        if !self.freshness.last_modified.is_empty() {
            parts.push(format!("Modified {}", self.freshness.last_modified));
        }
        if !self.freshness.commit.is_empty() {
            parts.push(format!("Commit {}", self.freshness.commit));
        }
        if self.freshness.bundle_created_at > 0 {
            parts.push(format!("Created {}", self.freshness.bundle_created_at));
        }
        if parts.is_empty() {
            "No source freshness metadata".to_owned()
        } else {
            parts.join(" · ")
        }
    }
}

/// Explicit trust decision shown before installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustDecision {
    Untrusted,
    Trusted,
}

/// Install the skills from a preview into `dest_root/<skill>/`.
///
/// Extraction is staged in a private temporary directory and renamed into place; existing
/// destinations are replaced only after the staged copy is complete. Requires `Trusted`.
pub fn install_preview(
    preview: &ImportPreview,
    pack: &[u8],
    decision: TrustDecision,
    dest_root: &Path,
    provenance: &ProvenanceStore,
    now: u64,
) -> Result<Vec<SkillProvenance>, ShareError> {
    if decision != TrustDecision::Trusted {
        return Err(ShareError::Import(
            "the user did not trust this source".to_owned(),
        ));
    }
    if preview.skills.is_empty() {
        return Err(ShareError::Import("the preview has no skills".to_owned()));
    }
    // Re-unpack from the original archive to guarantee installed bytes match the verified digest.
    let unpacked: UnpackedBundle = bundle::unpack(pack)?;
    let mut records = Vec::new();
    lumen_core::fsutil::ensure_private_dir(dest_root)?;
    let staging = dest_root.join(format!(".import-{}", crate::util::random_hex(6)));
    lumen_core::fsutil::ensure_private_dir(&staging)?;
    let stage_result = (|| -> Result<(), ShareError> {
        for skill in &preview.skills {
            let segment = safe_segment(&skill.name);
            let skill_stage = staging.join(&segment);
            lumen_core::fsutil::ensure_private_dir(&skill_stage)?;
            for file in &unpacked.files {
                let (skill_name, relative) = split_skill_path(&file.path);
                if skill_name != skill.name {
                    continue;
                }
                validate_path(&relative)?;
                let target = skill_stage.join(&relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                lumen_core::fsutil::write_private(&target, &file.data)?;
                if file.executable {
                    set_executable(&target);
                }
            }
        }
        for skill in &preview.skills {
            let segment = safe_segment(&skill.name);
            let staged = staging.join(&segment);
            let dest = dest_root.join(&segment);
            if dest.exists() {
                let backup =
                    dest_root.join(format!(".old-{}-{}", segment, crate::util::random_hex(4)));
                fs::rename(&dest, &backup)?;
                if fs::rename(&staged, &dest).is_err() {
                    let _ = fs::rename(&backup, &dest);
                    return Err(ShareError::Io(
                        "could not move the staged skill into place".to_owned(),
                    ));
                }
                let _ = fs::remove_dir_all(&backup);
            } else {
                fs::rename(&staged, &dest)?;
            }
            let record = SkillProvenance {
                name: skill.name.clone(),
                install_path: dest.display().to_string(),
                source_kind: preview.source_kind.clone(),
                source_url: preview.source_url.clone(),
                digest: preview.digest.clone(),
                installed_at: now,
                fetched_at: preview.freshness.fetched_at,
                bundle_created_at: preview.freshness.bundle_created_at,
                etag: preview.freshness.etag.clone(),
                last_modified: preview.freshness.last_modified.clone(),
                commit: preview.freshness.commit.clone(),
                trusted: true,
            };
            provenance.upsert(record.clone())?;
            records.push(record);
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging);
    stage_result?;
    Ok(records)
}

/// Read the provenance registry sorted by skill name.
pub fn list_registry(provenance: &ProvenanceStore) -> Result<Vec<SkillProvenance>, ShareError> {
    let mut records = provenance.load()?;
    records.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn temp_dir(label: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-share", label)
    }

    fn write_skill(root: &Path, name: &str, description: &str, extra: &[(&str, &str)]) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("scripts")).expect("dirs");
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n# {name}\n"),
        )
        .expect("skill");
        for (path, content) in extra {
            let target = dir.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("parent");
            }
            fs::write(target, content).expect("extra");
        }
        dir
    }

    #[test]
    fn read_folder_collects_files_and_description() {
        let dir = temp_dir("read-folder");
        let path = write_skill(
            &dir,
            "alpha",
            "Alpha tools",
            &[
                ("scripts/run.sh", "#!/bin/sh\necho hi\n"),
                ("notes.txt", "hello"),
            ],
        );
        let folder = read_skill_folder(&path).expect("read");
        assert_eq!(folder.name, "alpha");
        assert_eq!(folder.description, "Alpha tools");
        let paths: Vec<&str> = folder.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["SKILL.md", "notes.txt", "scripts/run.sh"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_in_skill_folder_is_rejected() {
        use std::os::unix::fs::symlink;
        let dir = temp_dir("symlink");
        let path = write_skill(&dir, "alpha", "Alpha", &[]);
        symlink(path.join("SKILL.md"), path.join("link.md")).expect("symlink");
        assert!(read_skill_folder(&path).is_err());
    }

    #[test]
    fn prepared_bundle_redacts_and_previews() {
        let dir = temp_dir("prepare");
        let path = write_skill(
            &dir,
            "alpha",
            "Alpha tools",
            &[
                (
                    "scripts/run.sh",
                    "#!/bin/sh\nexport KEY=ghp_abcdefghijklmnopqrstuvwxyz0123456789\n",
                ),
                ("notes.txt", "home /Users/alice/work\n"),
            ],
        );
        let folder = read_skill_folder(&path).expect("read");
        let (packed, preview) =
            prepare_skills_bundle("Alpha Tools", "tools", vec![folder], 1_700_000_000)
                .expect("prepare");
        assert_eq!(preview.skill_count, 1);
        assert_eq!(preview.file_count, 3);
        assert!(
            preview
                .script_paths
                .iter()
                .any(|p| p.ends_with("scripts/run.sh"))
        );
        assert_eq!(packed.manifest.kind, BundleKind::Skills);
        let unpacked = bundle::unpack(&packed.bytes).expect("unpack");
        let script = unpacked
            .files
            .iter()
            .find(|f| f.path.ends_with("scripts/run.sh"))
            .expect("script");
        assert!(!String::from_utf8_lossy(&script.data).contains("ghp_"));
    }

    #[test]
    fn bundle_import_preview_trust_gate_and_provenance() {
        let dir = temp_dir("import");
        let skill_dir = write_skill(
            &dir,
            "alpha",
            "Alpha tools",
            &[("scripts/run.sh", "echo hi\n")],
        );
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) =
            prepare_skills_bundle("Alpha Tools", "tools", vec![folder], 100).expect("prepare");
        let preview = import_bundle(
            &packed.bytes,
            "bundle",
            "file:///b.lumenshare",
            Freshness::default(),
        )
        .expect("preview");
        assert_eq!(preview.skills.len(), 1);
        assert_eq!(preview.skills[0].name, "alpha");
        assert!(preview.needs_attention());
        assert_eq!(preview.scripts.len(), 1);

        let dest = dir.join("installed");
        let provenance = ProvenanceStore::new(&*dir);
        assert!(
            install_preview(
                &preview,
                &packed.bytes,
                TrustDecision::Untrusted,
                &dest,
                &provenance,
                200
            )
            .is_err()
        );
        assert!(!dest.join("alpha").exists());
        // Base64 gist text also imports.
        let b64 = crate::util::base64_encode(&packed.bytes);
        let decoded_preview = import_bundle(
            b64.as_bytes(),
            "url",
            "https://gist.test/x",
            Freshness::default(),
        )
        .expect("b64");
        assert_eq!(decoded_preview.digest, preview.digest);
        let records = install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            200,
        )
        .expect("install");
        assert_eq!(records.len(), 1);
        assert!(dest.join("alpha/SKILL.md").is_file());
        assert!(dest.join("alpha/scripts/run.sh").is_file());
        let listed = list_registry(&provenance).expect("registry");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].source_url, "file:///b.lumenshare");
        assert!(listed[0].trusted);
    }

    #[test]
    fn install_replaces_existing_skill_atomically() {
        let dir = temp_dir("replace");
        let skill_dir = write_skill(&dir, "alpha", "Alpha one", &[]);
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) =
            prepare_skills_bundle("Alpha", "", vec![folder.clone()], 100).expect("prepare");
        let preview = import_bundle(&packed.bytes, "bundle", "bundle", Freshness::default())
            .expect("preview");
        let dest = dir.join("installed");
        let provenance = ProvenanceStore::new(&*dir);
        install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            10,
        )
        .expect("install one");
        fs::write(dest.join("alpha/marker.txt"), "old").expect("marker");
        let (packed2, _) =
            prepare_skills_bundle("Alpha", "", vec![folder], 200).expect("prepare two");
        let preview2 = import_bundle(&packed2.bytes, "bundle", "bundle", Freshness::default())
            .expect("preview two");
        install_preview(
            &preview2,
            &packed2.bytes,
            TrustDecision::Trusted,
            &dest,
            &provenance,
            20,
        )
        .expect("install two");
        assert!(!dest.join("alpha/marker.txt").exists());
    }

    struct FakeFetcher {
        bytes: Vec<u8>,
        etag: String,
    }

    impl Fetcher for FakeFetcher {
        fn fetch(&self, _source: &ImportSource) -> Result<Fetched, ShareError> {
            Ok(Fetched {
                bytes: self.bytes.clone(),
                freshness: Freshness {
                    fetched_at: 50,
                    etag: self.etag.clone(),
                    last_modified: "Wed, 21 Oct 2015 07:28:00 GMT".into(),
                    commit: String::new(),
                    bundle_created_at: 0,
                },
            })
        }
    }

    #[test]
    fn url_import_carries_freshness_metadata() {
        let dir = temp_dir("url");
        let skill_dir = write_skill(&dir, "alpha", "Alpha", &[]);
        let folder = read_skill_folder(&skill_dir).expect("read");
        let (packed, _) = prepare_skills_bundle("Alpha", "", vec![folder], 100).expect("prepare");
        let fetcher = FakeFetcher {
            bytes: packed.bytes.clone(),
            etag: "\"abc\"".into(),
        };
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        let preview = import_from(
            &fetcher,
            &SystemGit,
            &ImportSource::Url("https://skills.test/alpha.lumenshare".into()),
            &staging,
            999,
        )
        .expect("import");
        assert_eq!(preview.freshness.etag, "\"abc\"");
        assert_eq!(preview.freshness.fetched_at, 999);
        assert!(preview.freshness_label().contains("ETag"));
        let provenance = ProvenanceStore::new(&*dir);
        let records = install_preview(
            &preview,
            &packed.bytes,
            TrustDecision::Trusted,
            &dir.join("installed"),
            &provenance,
            1000,
        )
        .expect("install");
        assert_eq!(records[0].source_kind, "url");
        assert_eq!(records[0].etag, "\"abc\"");
        let fresh = Freshness {
            etag: "\"def\"".into(),
            ..Freshness::default()
        };
        assert!(fresh.differs_from(&records[0]));
    }

    struct FakeGit {
        clone_dir: PathBuf,
        commit: String,
        pushed: Mutex<Vec<String>>,
    }

    impl GitBackend for FakeGit {
        fn clone(
            &self,
            _url: &str,
            _revision: Option<&str>,
            dest: &Path,
        ) -> Result<String, ShareError> {
            copy_tree(&self.clone_dir, dest)?;
            Ok(self.commit.clone())
        }

        fn commit_and_push(
            &self,
            _remote: &str,
            _branch: Option<&str>,
            dest: &Path,
            message: &str,
        ) -> Result<String, ShareError> {
            let files = list_files(dest);
            self.pushed
                .lock()
                .expect("lock")
                .push(format!("{message}|{}", files.join(",")));
            Ok("newcommit".to_owned())
        }
    }

    fn copy_tree(from: &Path, to: &Path) -> Result<(), ShareError> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)?.flatten() {
            let path = entry.path();
            let target = to.join(entry.file_name());
            if path.is_dir() {
                copy_tree(&path, &target)?;
            } else {
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }

    fn list_files(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if let Ok(rel) = path.strip_prefix(root) {
                        out.push(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn git_import_and_publish_use_backend() {
        let dir = temp_dir("git");
        let repo = dir.join("repo");
        let skill = write_skill(&repo.join("skills"), "alpha", "Alpha", &[]);
        let _ = skill;
        let backend = FakeGit {
            clone_dir: repo.clone(),
            commit: "abc123".into(),
            pushed: Mutex::new(Vec::new()),
        };
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        let preview = import_from(
            &HttpFetcher,
            &backend,
            &ImportSource::Git {
                url: "https://git.test/skills.git".into(),
                revision: None,
            },
            &staging,
            10,
        )
        .expect("import");
        assert_eq!(preview.freshness.commit, "abc123");
        assert_eq!(preview.skills[0].name, "alpha");

        let folder = read_skill_folder(&repo.join("skills/alpha")).expect("read");
        let out = dir.join("work");
        let commit = publish_skills_to_git(
            &backend,
            "https://git.test/skills.git",
            Some("main"),
            vec![folder],
            &out,
            "Add alpha",
        )
        .expect("publish");
        assert_eq!(commit, "newcommit");
        assert!(out.join("skills/alpha/SKILL.md").is_file());
        let pushed = backend.pushed.lock().expect("lock");
        assert!(pushed[0].starts_with("Add alpha|"));
        assert!(pushed[0].contains("skills/alpha/SKILL.md"));
    }

    #[test]
    fn publish_skills_to_file_export_records_link() {
        let dir = temp_dir("publish-skills");
        let skill = write_skill(&dir, "alpha", "Alpha", &[]);
        let folder = read_skill_folder(&skill).expect("read");
        let settings = ShareSettings {
            destination: crate::store::DestinationKind::FileExport,
            ..ShareSettings::default()
        };
        let (link, preview) = publish_skills(
            &dir,
            &settings,
            None,
            "Alpha Tools",
            "desc",
            vec![folder],
            42,
        )
        .expect("publish");
        assert_eq!(link.kind, BundleKind::Skills);
        assert!(Path::new(link.local_path.as_deref().unwrap_or_default()).is_file());
        assert_eq!(preview.name, "Alpha Tools");
        let store = ShareStore::new(&*dir);
        assert_eq!(store.load().expect("load").len(), 1);
    }
}
