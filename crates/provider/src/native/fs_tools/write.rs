use super::*;

/// Write `contents` to a unique sibling temp file, fsync it, then rename it over `target`, so a
/// crash leaves either the old file or the new one and never a truncated one.
pub(in crate::native) fn write_atomic(target: &Path, contents: &[u8]) -> std::io::Result<()> {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut opened = None;
    let mut tmp = PathBuf::new();
    for _ in 0..16 {
        let sequence = TMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut name = OsString::from(".");
        name.push(target.file_name().unwrap_or_default());
        name.push(format!(".tmp-{}-{sequence}", std::process::id()));
        let candidate = parent.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                opened = Some(file);
                tmp = candidate;
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    let Some(mut file) = opened else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create a unique temporary file",
        ));
    };
    let outcome = (|| -> std::io::Result<()> {
        file.write_all(contents)?;
        if let Ok(meta) = fs::metadata(target) {
            let _ = file.set_permissions(meta.permissions());
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, target)?;
        sync_parent(target);
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    outcome
}

pub(super) fn sync_parent(target: &Path) {
    #[cfg(unix)]
    if let Some(parent) = target.parent()
        && let Ok(dir) = fs::File::open(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = target;
}

pub(super) fn check_expected_hash(
    target: &Path,
    args: &Value,
    tool: &str,
) -> Result<(), ToolError> {
    let Some(expected) = arg_str(args, "expected_hash").filter(|h| !h.trim().is_empty()) else {
        return Ok(());
    };
    let metadata = fs::metadata(target)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    if metadata.len() > FILE_READ_LIMIT as u64 {
        return Err(format!(
            "{tool} could not hash {}: file exceeds {} bytes",
            target.display(),
            FILE_READ_LIMIT
        )
        .into());
    }
    let file = fs::File::open(target)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((FILE_READ_LIMIT as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("{tool} could not read current file for hash check: {err}"))?;
    if bytes.len() > FILE_READ_LIMIT {
        return Err(format!(
            "{tool} could not hash {}: file exceeds {FILE_READ_LIMIT} bytes",
            target.display()
        )
        .into());
    }
    let actual = content_hash(&bytes);
    if actual != expected.trim() {
        return Err(format!(
            "hash mismatch for {}: expected {expected}, actual {actual}",
            target.display()
        )
        .into());
    }
    Ok(())
}

/// A file-writing tool's result plus the change record for checkpoints.
pub(in crate::native) struct FileToolRun {
    pub outcome: ToolOutcome,
    pub change: Option<crate::types::FileChange>,
}

pub(super) fn relative_for_change(root: &Path, target: &Path) -> Option<String> {
    target
        .strip_prefix(root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty() && !rel.starts_with('/'))
        .filter(|rel| !rel.split('/').any(|part| part == ".."))
}

pub(super) fn bounded_old_bytes(target: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(target).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return None;
    }
    fs::read(target).ok()
}

pub(super) fn file_change(
    root: &Path,
    target: &Path,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
) -> Option<crate::types::FileChange> {
    let (added, removed) =
        super::super::patch::line_counts(before.as_deref().unwrap_or_default(), Some(&after));
    Some(crate::types::FileChange {
        path: relative_for_change(root, target)?,
        before: before.into(),
        after: Some(after).into(),
        added,
        removed,
        executable: false,
    })
}

pub(in crate::native) fn run_write_file(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> FileToolRun {
    let fail = |text: String| FileToolRun {
        outcome: ToolOutcome::Error(text),
        change: None,
    };
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return fail("write_file requires a non-empty path".to_string());
    };
    let Some(content) = arg_str(args, "content") else {
        return fail("write_file requires string content".to_string());
    };
    if content.len() > MAX_FILE_CONTENT_BYTES {
        return fail("write_file content exceeds 1 MB limit".to_string());
    }
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return fail(err.to_string()),
    };
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        return FileToolRun {
            outcome: ToolOutcome::Denied(protected_refusal("write_file", &protected)),
            change: None,
        };
    }
    if arg_str(args, "expected_hash").is_some() && !target.exists() {
        return fail(format!(
            "hash mismatch for {}: file does not exist",
            target.display()
        ));
    }
    if let Err(err) = check_expected_hash(&target, args, "write_file") {
        return fail(err.to_string());
    }
    let had_file = fs::symlink_metadata(&target).is_ok();
    let before = bounded_old_bytes(&target);
    let trackable = !had_file || before.is_some();
    let after = text_encoding::encode_over(content, text_encoding::file_encoding(&target));
    if let Some(parent) = target.parent()
        && !parent.exists()
        && let Err(err) = fs::create_dir_all(parent)
    {
        return fail(format!("write_file failed to create dir: {err}"));
    }
    match write_atomic(&target, &after) {
        Ok(()) => {
            let outcome = ToolOutcome::Done(format!(
                "wrote {} bytes to {} hash={}",
                after.len(),
                target.display(),
                content_hash(&after)
            ));
            let change = if trackable {
                file_change(root, &target, before, after)
            } else {
                None
            };
            FileToolRun { outcome, change }
        }
        Err(err) => fail(format!("write_file failed: {err}")),
    }
}

pub(super) struct Replacement {
    pub(super) target: PathBuf,
    pub(super) content: String,
    pub(super) encoding: Encoding,
    pub(super) updated: String,
    pub(super) occurrences: usize,
}

pub(super) fn compute_replacement(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<Replacement, (ToolOutcome, String)> {
    let err = |text: String| (ToolOutcome::Error(text.clone()), text);
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return Err(err("replace_in_file requires a non-empty path".to_string()));
    };
    let Some(old_text) = arg_str(args, "old_text") else {
        return Err(err("replace_in_file requires string old_text".to_string()));
    };
    let Some(new_text) = arg_str(args, "new_text") else {
        return Err(err("replace_in_file requires string new_text".to_string()));
    };
    if old_text.is_empty() {
        return Err(err("replace_in_file old_text must not be empty".to_string()));
    }
    if new_text.len() > MAX_FILE_CONTENT_BYTES {
        return Err(err(
            "replace_in_file new_text exceeds 1 MB limit".to_string()
        ));
    }
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(e) => return Err(err(e.to_string())),
    };
    if !allow_outside && let Some(protected) = protected_write_target(root, path, &target) {
        let refusal = protected_refusal("replace_in_file", &protected);
        return Err((ToolOutcome::Denied(refusal.clone()), refusal));
    }
    let metadata = match fs::metadata(&target) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Err(err("replace_in_file target is not a file".to_string())),
        Err(e) => return Err(err(format!("replace_in_file failed: {e}"))),
    };
    if metadata.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return Err(err("replace_in_file refuses files over 1 MB".to_string()));
    }
    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(e) => return Err(err(format!("replace_in_file read failed: {e}"))),
    };
    let (content, encoding) = match text_encoding::decode(&bytes) {
        Ok(decoded) => decoded,
        Err(e) => return Err(err(format!("replace_in_file read failed: {e}"))),
    };
    if let Err(e) = check_expected_hash(&target, args, "replace_in_file") {
        return Err(err(e.to_string()));
    }
    let occurrences = content.matches(old_text).count();
    if occurrences == 0 {
        return Err(err("replace_in_file old_text not found".to_string()));
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if occurrences > 1 && !replace_all {
        return Err(err(format!(
            "replace_in_file old_text matched {occurrences} times; add more context or set replace_all"
        )));
    }
    let updated = if replace_all {
        content.replace(old_text, new_text)
    } else {
        content.replacen(old_text, new_text, 1)
    };
    Ok(Replacement {
        target,
        content,
        encoding,
        updated,
        occurrences,
    })
}

pub(in crate::native) fn run_replace_in_file(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> FileToolRun {
    let replacement = match compute_replacement(root, args, allow_outside) {
        Ok(replacement) => replacement,
        Err((outcome, _)) => {
            return FileToolRun {
                outcome,
                change: None,
            };
        }
    };
    let before = text_encoding::encode(&replacement.content, replacement.encoding);
    let after = text_encoding::encode_over(&replacement.updated, replacement.encoding);
    match write_atomic(&replacement.target, &after) {
        Ok(()) => {
            let outcome = ToolOutcome::Done(format!(
                "replaced {} in {} ({} -> {} bytes) hash={}",
                crate::count_noun(replacement.occurrences, "occurrence", "occurrences"),
                replacement.target.display(),
                before.len(),
                after.len(),
                content_hash(&after)
            ));
            let change = file_change(root, &replacement.target, Some(before), after);
            FileToolRun { outcome, change }
        }
        Err(err) => FileToolRun {
            outcome: ToolOutcome::Error(format!("replace_in_file write failed: {err}")),
            change: None,
        },
    }
}

/// Preview for `write_file` or `replace_in_file`; never runs the tool.
pub(in crate::native) fn preview_write_or_replace(
    root: &Path,
    tool: &str,
    args: &Value,
    allow_outside: bool,
) -> Result<Option<crate::types::ApprovalPreview>, String> {
    match tool {
        "write_file" => {
            let path = arg_str(args, "path")
                .filter(|p| !p.trim().is_empty())
                .ok_or_else(|| "write_file requires a non-empty path".to_string())?;
            let content = arg_str(args, "content")
                .ok_or_else(|| "write_file requires string content".to_string())?;
            let target = resolve_tool_path(root, path, allow_outside).map_err(|e| e.to_string())?;
            let display = relative_for_change(root, &target).unwrap_or_else(|| path.to_owned());
            // A binary or very large file being replaced is described, not shown as absent.
            let before = Content::read(&target);
            if matches!(before, Content::Opaque { .. }) {
                let after = Content::of_bytes(content.as_bytes().to_vec());
                let side = super::super::patch::Side::of(&display, before, after);
                return Ok(Some(super::super::patch::sides_preview(vec![side])));
            }
            let encoding = before.encoding();
            let content = match encoding {
                Encoding::Utf8 => content,
                _ => content.strip_prefix('\u{feff}').unwrap_or(content),
            };
            if before.text() == Some(content) {
                return Ok(None);
            }
            Ok(Some(super::super::patch::single_file_preview(
                &display,
                before.text(),
                Some(content),
                encoding,
            )))
        }
        "replace_in_file" => {
            let replacement =
                compute_replacement(root, args, allow_outside).map_err(|(_, message)| message)?;
            let display = relative_for_change(root, &replacement.target)
                .unwrap_or_else(|| arg_str(args, "path").unwrap_or("file").to_owned());
            if replacement.content == replacement.updated {
                return Ok(None);
            }
            Ok(Some(super::super::patch::single_file_preview(
                &display,
                Some(&replacement.content),
                Some(&replacement.updated),
                replacement.encoding,
            )))
        }
        _ => Ok(None),
    }
}
