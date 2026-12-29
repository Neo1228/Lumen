use super::*;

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
    /// Static check findings by file and line, see [`crate::content_scan`].
    #[serde(default)]
    pub content_warnings: Vec<crate::content_scan::FileFinding>,
    pub total_bytes: usize,
    /// Verified archive bytes kept for installation; never serialised with the preview.
    #[serde(skip)]
    pub archive: Vec<u8>,
}

impl ImportPreview {
    /// Show any presence of scripts, executables or secret findings needing attention.
    #[must_use]
    pub fn needs_attention(&self) -> bool {
        !self.scripts.is_empty()
            || !self.executables.is_empty()
            || !self.secret_warnings.is_empty()
            || !self.content_warnings.is_empty()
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

/// Where a skill that an import replaces is moved: beside `dest_root`, so it is not listed.
#[must_use]
pub fn backup_root(dest_root: &Path) -> PathBuf {
    dest_root.with_file_name("skill-backups")
}

/// Names of the previewed skills that already exist under `dest_root` and would be replaced.
#[must_use]
pub fn replaced_by(preview: &ImportPreview, dest_root: &Path) -> Vec<String> {
    preview
        .skills
        .iter()
        .filter(|skill| dest_root.join(safe_segment(&skill.name)).exists())
        .map(|skill| skill.name.clone())
        .collect()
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
                // The skill being replaced may be the user's own work: it is kept, not deleted.
                let kept = backup_root(dest_root);
                lumen_core::fsutil::ensure_private_dir(&kept)?;
                let backup = kept.join(format!("{}-{}", segment, crate::util::random_hex(4)));
                rename_settled(&dest, &backup)?;
                if rename_settled(&staged, &dest).is_err() {
                    let _ = rename_settled(&backup, &dest);
                    return Err(ShareError::Io(
                        "could not move the staged skill into place".to_owned(),
                    ));
                }
            } else {
                rename_settled(&staged, &dest)?;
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
