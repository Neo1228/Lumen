//! Self-contained `.lumenshare` bundles: a deterministic tar archive deflated with gzip, holding
//! `manifest.json` and the redacted files. The manifest lists every file with its size, SHA-256
//! and executable bit; its signature covers the sorted entries and metadata.
//!
//! Safety rules: only regular files, relative normal paths, no duplicate or case-colliding paths,
//! no symlinks, size caps on files, total content and archive, and a re-hash on unpack.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::Path;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use lumen_common::hash::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::error::ShareError;
use crate::redact::{RedactionReport, redact_bytes};

pub const EXT: &str = "lumenshare";
pub const MANIFEST_PATH: &str = "manifest.json";
pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_ENTRIES: usize = 512;
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = 40 * 1024 * 1024;
pub const MAX_NAME_CHARS: usize = 64;

/// What a bundle carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleKind {
    Session,
    Artifact,
    Skills,
    Workspace,
}

impl BundleKind {
    /// Stable lowercase name used in manifests and records.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Artifact => "artifact",
            Self::Skills => "skills",
            Self::Workspace => "workspace",
        }
    }

    /// Parse a kind slug.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "session" => Some(Self::Session),
            "artifact" => Some(Self::Artifact),
            "skills" => Some(Self::Skills),
            "workspace" => Some(Self::Workspace),
            _ => None,
        }
    }
}

/// One file listed in a bundle manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub executable: bool,
}

/// Header of a bundle. Its `signature` is the SHA-256 of the canonical form of every other field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub kind: BundleKind,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub created_at: u64,
    #[serde(default)]
    pub creator: String,
    pub entries: Vec<Entry>,
    pub signature: String,
}

/// File content to pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleFile {
    pub path: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

impl BundleFile {
    /// A regular file.
    #[must_use]
    pub fn new(path: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            path: path.into(),
            data: data.into(),
            executable: false,
        }
    }

    /// Mark the file executable.
    #[must_use]
    pub fn executable(mut self, executable: bool) -> Self {
        self.executable = executable;
        self
    }
}

/// A packed bundle and the manifest stored inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedBundle {
    pub manifest: Manifest,
    pub bytes: Vec<u8>,
}

/// An unpacked and verified bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedBundle {
    pub manifest: Manifest,
    pub files: Vec<BundleFile>,
}

/// Metadata for a new manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundleMeta {
    pub name: String,
    pub description: String,
    pub creator: String,
    pub created_at: u64,
}

/// Validate a bundle name: 1..=64 ASCII letters, digits, spaces, `-`, `_`, `.`, not starting with a
/// dot or dash and never blank.
pub fn validate_name(name: &str) -> Result<(), ShareError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_NAME_CHARS {
        return Err(ShareError::Bundle(
            "name must be 1 to 64 characters".to_owned(),
        ));
    }
    if trimmed.starts_with('.') || trimmed.starts_with('-') {
        return Err(ShareError::Bundle("name has an invalid prefix".to_owned()));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
    {
        return Err(ShareError::Bundle("name has invalid characters".to_owned()));
    }
    Ok(())
}

/// Validate a path inside a bundle: `/`-separated, relative, no empty, `.` or `..` segments, no
/// backslashes, drive letters, NUL or control characters, and no reserved manifest name.
pub fn validate_path(path: &str) -> Result<(), ShareError> {
    if path.is_empty() || path.len() > 255 {
        return Err(ShareError::Path("path length is out of range".to_owned()));
    }
    if path == MANIFEST_PATH {
        return Err(ShareError::Path("manifest.json is reserved".to_owned()));
    }
    if path.starts_with('/') || path.ends_with('/') {
        return Err(ShareError::Path(format!("path must be relative: {path}")));
    }
    if path.contains('\\') || path.contains(':') || path.chars().any(char::is_control) {
        return Err(ShareError::Path(format!(
            "path has forbidden characters: {path}"
        )));
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(ShareError::Path(format!(
                "path has an unsafe segment: {path}"
            )));
        }
    }
    Ok(())
}

/// Signature over metadata and sorted entries.
#[must_use]
pub fn signature(
    kind: BundleKind,
    name: &str,
    description: &str,
    created_at: u64,
    creator: &str,
    entries: &[Entry],
) -> String {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut canonical = format!(
        "lumenshare\0{}\0{}\0{}\0{}\0{}\0{}\n",
        SCHEMA_VERSION,
        kind.slug(),
        name,
        description,
        created_at,
        creator
    );
    for entry in sorted {
        canonical.push_str(&format!(
            "{}\0{}\0{}\0{}\n",
            entry.path, entry.size, entry.sha256, entry.executable
        ));
    }
    sha256_hex(canonical.as_bytes())
}

/// Pack files without redaction. `meta.created_at` is the archive timestamp.
pub fn pack(
    kind: BundleKind,
    meta: &BundleMeta,
    files: Vec<BundleFile>,
) -> Result<PackedBundle, ShareError> {
    let manifest = build_manifest(kind, meta, &files)?;
    let bytes = encode_archive(&manifest, &files)?;
    Ok(PackedBundle { manifest, bytes })
}

/// Pack files after a redaction pass over UTF-8 content and paths.
pub fn pack_redacted(
    kind: BundleKind,
    meta: &BundleMeta,
    mut files: Vec<BundleFile>,
    home: Option<&Path>,
) -> Result<(PackedBundle, RedactionReport), ShareError> {
    let mut report = RedactionReport::default();
    for file in &mut files {
        let (data, hits) = redact_bytes(&file.data, home);
        file.data = data;
        report.merge(&hits);
    }
    let packed = pack(kind, meta, files)?;
    Ok((packed, report))
}

/// Convert a filesystem path into a safe bundle path segment (never empty, never `.`/`..`).
#[must_use]
pub fn safe_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', '-']);
    if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Pack a session transcript and any referenced artifacts.
pub fn session_bundle(
    name: &str,
    transcript: &str,
    artifacts: Vec<BundleFile>,
    meta: BundleMeta,
    home: Option<&Path>,
) -> Result<(PackedBundle, RedactionReport), ShareError> {
    let mut files = vec![BundleFile::new(
        "session/transcript.md",
        transcript.as_bytes().to_vec(),
    )];
    for artifact in artifacts {
        validate_path(&artifact.path)?;
        let prefixed = format!("artifacts/{}", artifact.path.trim_start_matches('/'));
        files.push(BundleFile {
            path: prefixed,
            data: artifact.data,
            executable: artifact.executable,
        });
    }
    let meta = fill_meta(meta, name);
    pack_redacted(BundleKind::Session, &meta, files, home)
}

/// Pack a single artifact file.
pub fn artifact_bundle(
    name: &str,
    path: &str,
    data: Vec<u8>,
    meta: BundleMeta,
    home: Option<&Path>,
) -> Result<(PackedBundle, RedactionReport), ShareError> {
    let file_name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "artifact".to_owned());
    let entry = format!("artifact/{}", safe_segment(&file_name));
    let meta = fill_meta(meta, name);
    pack_redacted(
        BundleKind::Artifact,
        &meta,
        vec![BundleFile::new(entry, data)],
        home,
    )
}

/// Pack workspace settings files.
pub fn workspace_bundle(
    name: &str,
    files: Vec<BundleFile>,
    meta: BundleMeta,
    home: Option<&Path>,
) -> Result<(PackedBundle, RedactionReport), ShareError> {
    let mut prefixed = Vec::with_capacity(files.len());
    for file in files {
        validate_path(&file.path)?;
        prefixed.push(BundleFile {
            path: format!("workspace/{}", file.path),
            data: file.data,
            executable: file.executable,
        });
    }
    let meta = fill_meta(meta, name);
    pack_redacted(BundleKind::Workspace, &meta, prefixed, home)
}

/// Pack skill folders under `skills/<skill>/...`. Each folder must contain `SKILL.md`.
pub fn skills_bundle(
    name: &str,
    skills: Vec<(String, Vec<BundleFile>)>,
    meta: BundleMeta,
    home: Option<&Path>,
) -> Result<(PackedBundle, RedactionReport), ShareError> {
    if skills.is_empty() {
        return Err(ShareError::Bundle("no skills selected".to_owned()));
    }
    let mut files = Vec::new();
    for (skill_name, skill_files) in skills {
        let segment = safe_segment(&skill_name);
        let mut has_manifest = false;
        for file in skill_files {
            validate_path(&file.path)?;
            if file.path == "SKILL.md" {
                has_manifest = true;
            }
            files.push(BundleFile {
                path: format!("skills/{segment}/{}", file.path),
                data: file.data,
                executable: file.executable,
            });
        }
        if !has_manifest {
            return Err(ShareError::Bundle(format!(
                "skill {skill_name} has no SKILL.md"
            )));
        }
    }
    let meta = fill_meta(meta, name);
    pack_redacted(BundleKind::Skills, &meta, files, home)
}

/// Unpack and verify a `.lumenshare` archive.
pub fn unpack(bytes: &[u8]) -> Result<UnpackedBundle, ShareError> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(ShareError::TooLarge(format!(
            "archive is {} bytes (limit {MAX_ARCHIVE_BYTES})",
            bytes.len()
        )));
    }
    let decoder = GzDecoder::new(bytes);
    let mut limited = decoder.take((MAX_TOTAL_BYTES + MAX_ENTRIES * 1024 + 4096) as u64 + 1);
    let mut tar = Vec::new();
    limited
        .read_to_end(&mut tar)
        .map_err(|err| ShareError::Bundle(format!("gzip stream is invalid: {err}")))?;
    let raw_len = tar.len() as u64;
    let max_tar = (MAX_TOTAL_BYTES + MAX_ENTRIES * 1024 + 4096) as u64;
    if raw_len > max_tar {
        return Err(ShareError::TooLarge(
            "uncompressed archive exceeds the total size limit".to_owned(),
        ));
    }
    let mut raw_files = parse_tar(&tar)?;
    let manifest_bytes = raw_files
        .remove(MANIFEST_PATH)
        .ok_or_else(|| ShareError::Bundle("manifest.json is missing".to_owned()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|err| ShareError::Bundle(format!("manifest is invalid: {err}")))?;
    verify_manifest(&manifest)?;
    let mut files = Vec::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        let data = raw_files.remove(&entry.path).ok_or_else(|| {
            ShareError::Bundle(format!("missing file listed in manifest: {}", entry.path))
        })?;
        if data.len() as u64 != entry.size {
            return Err(ShareError::Bundle(format!(
                "size mismatch for {}",
                entry.path
            )));
        }
        if sha256_hex(&data) != entry.sha256 {
            return Err(ShareError::Bundle(format!(
                "digest mismatch for {}",
                entry.path
            )));
        }
        files.push(BundleFile {
            path: entry.path.clone(),
            data,
            executable: entry.executable,
        });
    }
    if let Some((extra, _)) = raw_files.iter().next() {
        return Err(ShareError::Bundle(format!(
            "archive has an unlisted file: {extra}"
        )));
    }
    Ok(UnpackedBundle { manifest, files })
}

fn fill_meta(meta: BundleMeta, fallback_name: &str) -> BundleMeta {
    let name = if meta.name.trim().is_empty() {
        fallback_name.to_owned()
    } else {
        meta.name
    };
    BundleMeta { name, ..meta }
}

fn build_manifest(
    kind: BundleKind,
    meta: &BundleMeta,
    files: &[BundleFile],
) -> Result<Manifest, ShareError> {
    validate_name(&meta.name)?;
    if files.is_empty() {
        return Err(ShareError::Bundle("bundle has no files".to_owned()));
    }
    if files.len() > MAX_ENTRIES {
        return Err(ShareError::TooLarge(format!(
            "{} files (limit {MAX_ENTRIES})",
            files.len()
        )));
    }
    let mut seen = BTreeSet::new();
    let mut folded = BTreeSet::new();
    let mut total = 0usize;
    let mut entries = Vec::with_capacity(files.len());
    for file in files {
        validate_path(&file.path)?;
        if !seen.insert(file.path.clone()) {
            return Err(ShareError::Path(format!("duplicate path: {}", file.path)));
        }
        if !folded.insert(file.path.to_ascii_lowercase()) {
            return Err(ShareError::Path(format!(
                "path collides with another on case-insensitive systems: {}",
                file.path
            )));
        }
        let size = file.data.len();
        if size > MAX_FILE_BYTES {
            return Err(ShareError::TooLarge(format!(
                "{} is {size} bytes (limit {MAX_FILE_BYTES})",
                file.path
            )));
        }
        total += size;
        if total > MAX_TOTAL_BYTES {
            return Err(ShareError::TooLarge(format!(
                "bundle content exceeds {MAX_TOTAL_BYTES} bytes"
            )));
        }
        entries.push(Entry {
            path: file.path.clone(),
            size: size as u64,
            sha256: sha256_hex(&file.data),
            executable: file.executable,
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let signature = signature(
        kind,
        &meta.name,
        &meta.description,
        meta.created_at,
        &meta.creator,
        &entries,
    );
    Ok(Manifest {
        schema_version: SCHEMA_VERSION,
        kind,
        name: meta.name.clone(),
        description: meta.description.clone(),
        created_at: meta.created_at,
        creator: meta.creator.clone(),
        entries,
        signature,
    })
}

fn verify_manifest(manifest: &Manifest) -> Result<(), ShareError> {
    if manifest.schema_version != SCHEMA_VERSION {
        return Err(ShareError::Bundle(format!(
            "unsupported schema version {}",
            manifest.schema_version
        )));
    }
    validate_name(&manifest.name)?;
    if manifest.entries.is_empty() || manifest.entries.len() > MAX_ENTRIES {
        return Err(ShareError::Bundle(
            "manifest entry count is out of range".to_owned(),
        ));
    }
    let mut previous: Option<&str> = None;
    let mut total = 0u64;
    for entry in &manifest.entries {
        validate_path(&entry.path)?;
        if let Some(prev) = previous
            && entry.path.as_str() <= prev
        {
            return Err(ShareError::Bundle(
                "manifest entries are not strictly sorted".to_owned(),
            ));
        }
        previous = Some(&entry.path);
        if entry.size > MAX_FILE_BYTES as u64 {
            return Err(ShareError::TooLarge(format!(
                "{} exceeds the file cap",
                entry.path
            )));
        }
        total += entry.size;
        if total > MAX_TOTAL_BYTES as u64 {
            return Err(ShareError::TooLarge(
                "bundle content exceeds the total cap".to_owned(),
            ));
        }
    }
    let expected = signature(
        manifest.kind,
        &manifest.name,
        &manifest.description,
        manifest.created_at,
        &manifest.creator,
        &manifest.entries,
    );
    if expected != manifest.signature {
        return Err(ShareError::Bundle(
            "manifest signature does not match its entries".to_owned(),
        ));
    }
    Ok(())
}

fn encode_archive(manifest: &Manifest, files: &[BundleFile]) -> Result<Vec<u8>, ShareError> {
    let manifest_json = serde_json::to_vec(manifest)
        .map_err(|err| ShareError::Bundle(format!("could not serialise manifest: {err}")))?;
    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut tar = TarWriter::new(encoder);
    tar.add(MANIFEST_PATH, &manifest_json, false, manifest.created_at)?;
    let mut ordered: Vec<&BundleFile> = files.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    for file in ordered {
        tar.add(&file.path, &file.data, file.executable, manifest.created_at)?;
    }
    let encoder = tar.finish()?;
    let bytes = encoder
        .finish()
        .map_err(|err| ShareError::Io(err.to_string()))?;
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(ShareError::TooLarge(format!(
            "packed archive is {} bytes (limit {MAX_ARCHIVE_BYTES})",
            bytes.len()
        )));
    }
    Ok(bytes)
}

struct TarWriter<W: Write> {
    inner: W,
}

impl<W: Write> TarWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner }
    }

    fn add(
        &mut self,
        path: &str,
        data: &[u8],
        executable: bool,
        mtime: u64,
    ) -> Result<(), ShareError> {
        let (prefix, name) = split_tar_name(path)?;
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        let mode = if executable {
            b"0000755\0"
        } else {
            b"0000644\0"
        };
        header[100..108].copy_from_slice(mode);
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        write_octal(&mut header[124..136], data.len() as u64);
        write_octal(&mut header[136..148], mtime);
        // Checksum field is spaces while the sum is computed.
        header[148..156].copy_from_slice(b"        ");
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        let checksum = format!("{sum:06o}\0 ");
        header[148..156].copy_from_slice(checksum.as_bytes());
        self.inner
            .write_all(&header)
            .map_err(|err| ShareError::Io(err.to_string()))?;
        self.inner
            .write_all(data)
            .map_err(|err| ShareError::Io(err.to_string()))?;
        let pad = (512 - (data.len() % 512)) % 512;
        if pad > 0 {
            self.inner
                .write_all(&vec![0u8; pad])
                .map_err(|err| ShareError::Io(err.to_string()))?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<W, ShareError> {
        self.inner
            .write_all(&[0u8; 1024])
            .map_err(|err| ShareError::Io(err.to_string()))?;
        Ok(self.inner)
    }
}

fn write_octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let text = format!("{value:0width$o}", width = digits);
    let bytes = text.as_bytes();
    let start = bytes.len().saturating_sub(digits);
    field[..digits].fill(b'0');
    let copy = &bytes[start..];
    let offset = digits - copy.len();
    field[offset..digits].copy_from_slice(copy);
    field[digits] = 0;
}

fn split_tar_name(path: &str) -> Result<(&str, &str), ShareError> {
    if path.len() <= 100 {
        return Ok(("", path));
    }
    let mut split = None;
    for (index, byte) in path.bytes().enumerate() {
        if byte == b'/' && index <= 155 && path.len() - index - 1 <= 100 {
            split = Some(index);
        }
    }
    let Some(index) = split else {
        return Err(ShareError::Path(format!(
            "path is too long for a tar header: {path}"
        )));
    };
    let prefix = &path[..index];
    let name = &path[index + 1..];
    if prefix.is_empty() || name.is_empty() {
        return Err(ShareError::Path(format!("path cannot be stored: {path}")));
    }
    Ok((prefix, name))
}

fn parse_tar(tar: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<u8>>, ShareError> {
    use std::collections::BTreeMap;
    let mut files = BTreeMap::new();
    let mut offset = 0usize;
    let mut ended = false;
    while offset + 512 <= tar.len() {
        let block = &tar[offset..offset + 512];
        if block.iter().all(|b| *b == 0) {
            ended = true;
            break;
        }
        verify_checksum(block)?;
        let name = read_cstr(&block[0..100]);
        let prefix = read_cstr(&block[345..500]);
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let typeflag = block[156];
        if typeflag != b'0' && typeflag != 0 {
            return Err(ShareError::Bundle(format!(
                "unsupported tar entry type for {path}"
            )));
        }
        let size = read_octal(&block[124..136])?;
        if size > MAX_FILE_BYTES as u64 {
            return Err(ShareError::TooLarge(format!("{path} exceeds the file cap")));
        }
        offset += 512;
        let end = offset
            .checked_add(size as usize)
            .ok_or_else(|| ShareError::Bundle("archive size overflow".to_owned()))?;
        if end > tar.len() {
            return Err(ShareError::Bundle("archive is truncated".to_owned()));
        }
        if path != MANIFEST_PATH {
            validate_path(&path)?;
        }
        let data = tar[offset..end].to_vec();
        if files.insert(path.clone(), data).is_some() {
            return Err(ShareError::Bundle(format!("duplicate tar entry: {path}")));
        }
        offset = end + ((512 - (size as usize % 512)) % 512);
    }
    if !ended && offset < tar.len() {
        return Err(ShareError::Bundle("tar stream is incomplete".to_owned()));
    }
    Ok(files)
}

fn read_cstr(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn read_octal(field: &[u8]) -> Result<u64, ShareError> {
    let text = read_cstr(field);
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8)
        .map_err(|_| ShareError::Bundle("tar header has an invalid number".to_owned()))
}

fn verify_checksum(block: &[u8]) -> Result<(), ShareError> {
    let stored = read_octal(&block[148..156])?;
    let mut sum = 0u64;
    for (index, byte) in block.iter().enumerate() {
        sum += if (148..156).contains(&index) {
            u64::from(b' ')
        } else {
            u64::from(*byte)
        };
    }
    if sum != stored {
        return Err(ShareError::Bundle(
            "tar header checksum does not match".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str) -> BundleMeta {
        BundleMeta {
            name: name.to_owned(),
            description: "bundle".to_owned(),
            creator: "lumen".to_owned(),
            created_at: 1_700_000_000,
        }
    }

    fn files() -> Vec<BundleFile> {
        vec![
            BundleFile::new("skills/alpha/SKILL.md", b"# Alpha\n".to_vec()),
            BundleFile::new(
                "skills/alpha/scripts/run.sh",
                b"#!/bin/sh\necho hi\n".to_vec(),
            )
            .executable(true),
        ]
    }

    #[test]
    fn round_trip_keeps_files_and_manifest() {
        let packed = pack(BundleKind::Skills, &meta("Alpha Tools"), files()).expect("pack");
        let unpacked = unpack(&packed.bytes).expect("unpack");
        assert_eq!(unpacked.manifest, packed.manifest);
        assert_eq!(unpacked.files.len(), 2);
        assert_eq!(unpacked.files[0].path, "skills/alpha/SKILL.md");
        assert!(unpacked.files[1].executable);
        assert_eq!(unpacked.files[1].data, b"#!/bin/sh\necho hi\n");
    }

    #[test]
    fn packing_is_deterministic() {
        let a = pack(BundleKind::Skills, &meta("Alpha Tools"), files()).expect("pack");
        let b = pack(BundleKind::Skills, &meta("Alpha Tools"), files()).expect("pack");
        assert_eq!(a.bytes, b.bytes);
        assert_eq!(a.manifest.signature, b.manifest.signature);
    }

    #[test]
    fn tampered_archive_is_rejected() {
        let packed = pack(BundleKind::Skills, &meta("Alpha Tools"), files()).expect("pack");
        let mut damaged = packed.bytes.clone();
        let mid = damaged.len() / 2;
        damaged[mid] ^= 0xff;
        assert!(unpack(&damaged).is_err());

        let mut flipped = packed.clone();
        flipped.manifest.entries[0].sha256 = "0".repeat(64);
        let bytes = encode_archive(&flipped.manifest, &files()).expect("encode");
        assert!(unpack(&bytes).is_err());
    }

    #[test]
    fn unsafe_paths_and_names_are_rejected() {
        for bad in [
            "../escape",
            "a/../../b",
            "/abs",
            "a//b",
            "a/./b",
            "a\\b",
            "C:/x",
            "manifest.json",
        ] {
            assert!(validate_path(bad).is_err(), "{bad} must be rejected");
        }
        for bad in ["", ".hidden", "-dash", "has/slash", "x".repeat(65).as_str()] {
            assert!(validate_name(bad).is_err(), "{bad:?} must be rejected");
        }
        let dup = vec![
            BundleFile::new("a.txt", b"one".to_vec()),
            BundleFile::new("A.txt", b"two".to_vec()),
        ];
        assert!(pack(BundleKind::Artifact, &meta("Case"), dup).is_err());
    }

    #[test]
    fn size_caps_apply() {
        let big = BundleFile::new("big.bin", vec![0u8; MAX_FILE_BYTES + 1]);
        assert!(pack(BundleKind::Artifact, &meta("Big"), vec![big]).is_err());
    }

    #[test]
    fn redacted_pack_removes_secrets() {
        let home = Path::new("/Users/alice/proj");
        let entries = vec![BundleFile::new(
            "session/transcript.md",
            b"token=ghp_abcdefghijklmnopqrstuvwxyz0123456789\npath /Users/alice/proj/x\n".to_vec(),
        )];
        let (packed, report) =
            pack_redacted(BundleKind::Session, &meta("Session"), entries, Some(home))
                .expect("pack");
        assert!(report.secrets >= 1);
        assert!(report.paths >= 1);
        let unpacked = unpack(&packed.bytes).expect("unpack");
        let text = String::from_utf8_lossy(&unpacked.files[0].data);
        assert!(!text.contains("ghp_"));
        assert!(text.contains("~/x"));
    }

    #[test]
    fn skill_bundle_requires_manifest_file() {
        let missing = vec![(
            "Alpha".to_owned(),
            vec![BundleFile::new("notes.txt", b"x".to_vec())],
        )];
        assert!(skills_bundle("Tools", missing, meta("Tools"), None).is_err());
        let ok = vec![(
            "Alpha Tools".to_owned(),
            vec![BundleFile::new("SKILL.md", b"# A\n".to_vec())],
        )];
        let (packed, _) = skills_bundle("Tools", ok, meta("Tools"), None).expect("pack");
        assert_eq!(packed.manifest.kind, BundleKind::Skills);
    }
}
