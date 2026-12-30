use super::*;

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

pub(super) fn find_skill_dir(root: &Path) -> Option<PathBuf> {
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

pub(super) fn is_ignored_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == ".git" || name == "node_modules" || name == "__pycache__")
}

pub(super) fn collect_files(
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

pub(super) fn file_executable(meta: &fs::Metadata) -> bool {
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

pub(super) fn split_frontmatter(text: &str) -> (String, String) {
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

pub(super) fn frontmatter_value(front: &str, key: &str) -> Option<String> {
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

pub(super) fn is_script_path(path: &str) -> bool {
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

pub(super) fn preview_from_files(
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
    let content_warnings = files
        .iter()
        .flat_map(|file| crate::content_scan::scan_file(&file.path, &file.data))
        .collect();
    Ok(ImportPreview {
        content_warnings,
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

pub(super) fn archive_from_files(
    files: &[BundleFile],
    name: &str,
    now: u64,
) -> Result<Vec<u8>, ShareError> {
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

pub(super) fn split_skill_path(path: &str) -> (String, String) {
    let rest = path.strip_prefix("skills/").unwrap_or(path);
    match rest.split_once('/') {
        Some((skill, relative)) => (skill.to_owned(), relative.to_owned()),
        None => ("skill".to_owned(), rest.to_owned()),
    }
}

pub(super) fn discover_skill_folders(root: &Path) -> Result<Vec<SkillFolder>, ShareError> {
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

pub(super) fn folders_to_bundle_files(folders: &[SkillFolder]) -> Vec<BundleFile> {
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

/// Rename a folder, waiting out Windows: it refuses while anything has a file inside open, such
/// as a virus scanner or our own skill listing. Those handles are short-lived.
pub(super) fn rename_settled(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut wait = Duration::from_millis(10);
    loop {
        match fs::rename(from, to) {
            Err(err)
                if cfg!(windows)
                    && err.kind() == std::io::ErrorKind::PermissionDenied
                    && wait <= Duration::from_millis(640) =>
            {
                std::thread::sleep(wait);
                wait *= 2;
            }
            other => return other,
        }
    }
}

pub(super) fn set_executable(path: &Path) {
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

pub(super) fn digest_files(files: &[BundleFile]) -> String {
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
