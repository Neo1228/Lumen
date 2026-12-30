use super::*;

pub(super) fn reject_symlink_request(root: &Path, requested: &str) -> Result<(), ToolError> {
    let raw = Path::new(requested);
    let mut current = if raw.is_absolute() {
        PathBuf::new()
    } else {
        root.to_path_buf()
    };
    for component in raw.components() {
        match component {
            std::path::Component::Normal(name) => {
                current.push(name);
                if let Ok(meta) = fs::symlink_metadata(&current)
                    && meta.file_type().is_symlink()
                {
                    return Err(format!("apply_patch refuses to edit symlink: {requested}").into());
                }
            }
            std::path::Component::CurDir => {}
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn reject_symlink_in_path(root: &Path, resolved: &Path) -> Result<(), ToolError> {
    let relative = resolved.strip_prefix(root).map_err(|_err| {
        ToolError::Message(format!(
            "path escapes workspace root: {}",
            resolved.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component.as_os_str());
        if let Ok(meta) = fs::symlink_metadata(&current)
            && meta.file_type().is_symlink()
        {
            return Err(format!("refusing to edit through symlink: {}", current.display()).into());
        }
    }
    Ok(())
}

pub(super) fn workspace_relative(root: &Path, resolved: &Path) -> Option<String> {
    resolved
        .strip_prefix(root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty() && !rel.starts_with('/'))
}

pub(super) fn read_current(
    path: &Path,
    display: &str,
) -> Result<Option<(String, Encoding)>, ToolError> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("apply_patch {display}: cannot inspect file: {err}").into()),
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("apply_patch {display}: refusing to edit a symlink target").into())
        }
        Ok(meta) if meta.is_dir() => {
            Err(format!("apply_patch {display}: target is a directory").into())
        }
        Ok(meta) if meta.len() > MAX_PATCH_FILE_BYTES as u64 => Err(format!(
            "apply_patch {display}: file is larger than {MAX_PATCH_FILE_BYTES} bytes"
        )
        .into()),
        Ok(_) => {
            let bytes = fs::read(path)
                .map_err(|err| format!("apply_patch {display}: cannot read file: {err}"))?;
            if bytes.len() > MAX_PATCH_FILE_BYTES {
                return Err(format!(
                    "apply_patch {display}: file is larger than {MAX_PATCH_FILE_BYTES} bytes"
                )
                .into());
            }
            let decoded = text_encoding::decode(&bytes).map_err(|_err| {
                format!(
                    "apply_patch {display}: file is not UTF-8 or UTF-16 text; patches support text files only"
                )
            })?;
            Ok(Some(decoded))
        }
    }
}

/// Whether both paths name one file on disk: a case-only spelling, or on Unix a hard link. Windows
/// exposes no stable file id, so a hard link there counts as another file; the rename then writes
/// that name before it deletes the old one, and no content is lost.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(
            (fs::metadata(a), fs::metadata(b)),
            (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino()
        )
    }
    #[cfg(not(unix))]
    {
        matches!(
            (
                lumen_common::paths::canonicalize(a),
                lumen_common::paths::canonicalize(b)
            ),
            (Ok(a), Ok(b)) if a == b
        )
    }
}

pub(super) fn plan_patch(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<PatchPlan, ToolError> {
    let ops = parse_apply_patch_args(args)?;
    let mut order: Vec<String> = Vec::new();
    let mut states: HashMap<String, FileState> = HashMap::new();
    let mut current_content: HashMap<String, Option<String>> = HashMap::new();
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for op in &ops {
        let requested = match op.old_path.as_deref() {
            Some(old) if old != op.path => old,
            _ => &op.path,
        };
        if !allow_outside {
            reject_symlink_request(root, requested)?;
        }
        let resolved = resolve_tool_path(root, requested, allow_outside)?;
        if !allow_outside {
            if let Some(protected) = protected_write_target(root, requested, &resolved) {
                return Err(format!(
                    "apply_patch refuses to modify {protected} inside the workspace"
                )
                .into());
            }
            reject_symlink_in_path(root, &resolved)?;
        }
        if let Some(meta) = fs::symlink_metadata(&resolved).ok()
            && meta.file_type().is_symlink()
        {
            return Err(format!("apply_patch refuses to edit symlink: {requested}").into());
        }
        let key = resolved.to_string_lossy().into_owned();
        if !states.contains_key(&key) {
            let read = read_current(&resolved, requested)?;
            let encoding = read.as_ref().map(|(_, encoding)| *encoding);
            let original = read.map(|(text, _)| text);
            let encoding = encoding.unwrap_or_default();
            let before_bytes = original
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding));
            states.insert(
                key.clone(),
                FileState {
                    requested: requested.to_owned(),
                    resolved: resolved.clone(),
                    rel: workspace_relative(root, &resolved),
                    original: original.clone(),
                    kind: ChangeKind::Modified,
                    encoding,
                    before_bytes,
                },
            );
            current_content.insert(key.clone(), original);
            order.push(key.clone());
        }
        // Validate protected target for the destination path too (rename/new path).
        if !allow_outside {
            reject_symlink_request(root, &op.path)?;
        }
        let dest_resolved = resolve_tool_path(root, &op.path, allow_outside)?;
        if !allow_outside {
            if let Some(protected) = protected_write_target(root, &op.path, &dest_resolved) {
                return Err(format!(
                    "apply_patch refuses to modify {protected} inside the workspace"
                )
                .into());
            }
            reject_symlink_in_path(root, &dest_resolved)?;
        }
        let dest_key = dest_resolved.to_string_lossy().into_owned();
        if dest_key != key && !states.contains_key(&dest_key) {
            let read = read_current(&dest_resolved, &op.path)?;
            let encoding = read.as_ref().map(|(_, encoding)| *encoding);
            let original = read.map(|(text, _)| text);
            let encoding = encoding.unwrap_or_default();
            let before_bytes = original
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding));
            states.insert(
                dest_key.clone(),
                FileState {
                    requested: op.path.clone(),
                    resolved: dest_resolved.clone(),
                    rel: workspace_relative(root, &dest_resolved),
                    original: original.clone(),
                    kind: ChangeKind::Modified,
                    encoding,
                    before_bytes,
                },
            );
            current_content.insert(dest_key.clone(), original);
            order.push(dest_key.clone());
        }
        let renames = dest_key != key;
        if renames {
            if same_file(&resolved, &dest_resolved) {
                return Err(format!(
                    "apply_patch: `{requested}` and `{}` are the same file; renaming it onto itself would delete it",
                    op.path
                )
                .into());
            }
            // The renamed file keeps the source's encoding.
            let encoding = states.get(&key).map(|state| state.encoding);
            if let (Some(encoding), Some(state)) = (encoding, states.get_mut(&dest_key)) {
                state.encoding = encoding;
            }
        }
        // The content the change starts from is the source's; for a rename it lands elsewhere.
        let current = current_content.get(&key).cloned().flatten();
        let next = next_content(op, current)?;
        if renames {
            current_content.insert(key, None);
            // A file renamed twice still comes from the one on disk.
            let origin = moves
                .iter()
                .find(|(_, to)| *to == resolved)
                .map_or_else(|| resolved.clone(), |(from, _)| from.clone());
            moves.push((origin, dest_resolved));
        }
        current_content.insert(dest_key, next);
    }

    let (files, preview_files, truncated) = planned_files(&order, states, current_content);
    if files.is_empty() {
        return Err("apply_patch: patch makes no changes".into());
    }
    // Kept only for a cut preview: the whole change is built from these when someone reads it.
    let full = if truncated {
        full_diff(
            files
                .iter()
                .map(|file| Side {
                    unseen: None,
                    path: file.state.requested.clone(),
                    kind: file.state.kind,
                    before: file.state.original.clone(),
                    after: file.after.clone(),
                    before_bytes: file.state.before_bytes.clone(),
                })
                .collect(),
        )
    } else {
        FullDiff::default()
    };
    Ok(PatchPlan {
        root: root.to_path_buf(),
        moves,
        files,
        preview: ApprovalPreview {
            files: preview_files,
            truncated,
            full,
        },
    })
}

/// What a file holds after one operation; `None` when it is gone.
fn next_content(op: &FileOp, current: Option<String>) -> Result<Option<String>, ToolError> {
    let display = &op.path;
    Ok(match &op.kind {
        OpKind::Unified {
            hunks,
            create,
            delete,
        } => {
            if *create {
                if current.is_some() {
                    return Err(unified_error(
                        display,
                        "new-file diff targets a file that already exists",
                    ));
                }
                let mut out = String::new();
                for hunk in hunks {
                    for line in &hunk.lines {
                        if line.kind != ChangeKindLine::Removed {
                            out.push_str(&line.text);
                            out.push('\n');
                        }
                    }
                }
                Some(out)
            } else if *delete {
                let Some(existing) = current.as_deref() else {
                    return Err(unified_error(
                        display,
                        "delete diff targets a file that does not exist",
                    ));
                };
                if hunks.is_empty() {
                    None
                } else {
                    let remaining = apply_unified_hunks(existing, hunks, display)?;
                    if remaining.trim().is_empty() {
                        None
                    } else {
                        return Err(unified_error(
                            display,
                            "delete hunk does not remove the whole file; regenerate the diff",
                        ));
                    }
                }
            } else {
                let Some(existing) = current.as_deref() else {
                    return Err(unified_error(
                        display,
                        "file does not exist; use `--- /dev/null` or `*** Add File:` to create it",
                    ));
                };
                Some(apply_unified_hunks(existing, hunks, display)?)
            }
        }
        OpKind::Blocks { path, blocks } => {
            let Some(existing) = current.as_deref() else {
                return Err(unified_error(
                    path,
                    "file does not exist; use `*** Add File:` or a unified new-file diff to create it",
                ));
            };
            Some(apply_search_blocks(existing, blocks, path)?)
        }
        OpKind::Create { path, content } => {
            if current.is_some() {
                return Err(unified_error(
                    path,
                    "file already exists; use an update instead of create",
                ));
            }
            let mut content = content.clone();
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            Some(content)
        }
        OpKind::Delete { path } => {
            if current.is_none() {
                return Err(unified_error(path, "file does not exist"));
            }
            None
        }
    })
}

/// The files that change, with a preview cut to what a card can hold.
fn planned_files(
    order: &[String],
    mut states: HashMap<String, FileState>,
    mut current_content: HashMap<String, Option<String>>,
) -> (Vec<PlannedFile>, Vec<PreviewFile>, bool) {
    let mut files = Vec::with_capacity(order.len());
    let mut preview_files = Vec::with_capacity(order.len());
    let mut truncated = false;
    let mut preview_lines = 0usize;
    for key in order {
        let Some(mut state) = states.remove(key) else {
            continue;
        };
        let after = current_content
            .remove(key)
            .unwrap_or_else(|| state.original.clone());
        if state.original == after {
            continue;
        }
        state.kind = match (state.original.is_some(), after.is_some()) {
            (false, true) => ChangeKind::Added,
            (true, false) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        let after_copy = after.clone();
        let entry = PlannedFile { state, after };
        if preview_files.len() < PREVIEW_MAX_FILES {
            let file_index = preview_files.len();
            let mut preview = build_preview_file(
                file_index,
                &entry.state.requested,
                entry.state.kind,
                entry.state.original.as_deref(),
                after_copy.as_deref(),
                &entry.state.before_bytes,
            );
            let line_count: usize = preview.hunks.iter().map(|h| h.lines.len()).sum();
            if preview_lines + line_count > PREVIEW_MAX_LINES {
                let remaining = PREVIEW_MAX_LINES.saturating_sub(preview_lines);
                let mut kept = 0usize;
                preview.hunks.retain(|hunk| {
                    let keep = kept + hunk.lines.len() <= remaining;
                    if keep {
                        kept += hunk.lines.len();
                    }
                    keep
                });
                if preview.hunks.is_empty() && remaining > 0 {
                    // Keep a truncated first hunk so the card still shows the file change.
                    let mut first = build_preview_file(
                        file_index,
                        &entry.state.requested,
                        entry.state.kind,
                        entry.state.original.as_deref(),
                        after_copy.as_deref(),
                        &entry.state.before_bytes,
                    );
                    if let Some(hunk) = first.hunks.first_mut() {
                        hunk.lines.truncate(remaining);
                    }
                    first.hunks.truncate(1);
                    preview = first;
                }
                truncated = true;
            }
            preview_lines += preview.hunks.iter().map(|h| h.lines.len()).sum::<usize>();
            preview_files.push(preview);
        } else {
            truncated = true;
        }
        files.push(entry);
    }
    (files, preview_files, truncated)
}

/// Apply only the selected preview hunks of one file to its original content.
pub(in crate::native) fn apply_preview_selection(
    before: Option<&str>,
    preview: &ApprovalPreview,
    selected: &[String],
    full_after_hint: &str,
) -> Result<String, ToolError> {
    let Some(preview) = preview.complete() else {
        return Err("preview was truncated; approve or deny the whole change".into());
    };
    let Some(file) = preview.files.first() else {
        return Err("approval preview has no file".into());
    };
    if file.unseen.is_some() {
        return Err("part of the file is not shown; approve or deny the whole change".into());
    }
    let selected_hunks: Vec<&PreviewHunk> = file
        .hunks
        .iter()
        .filter(|hunk| selected.iter().any(|id| id == &hunk.id))
        .collect();
    if selected_hunks.is_empty() {
        return Err("no hunks were selected for approval".into());
    }
    match file.kind {
        ChangeKind::Added => {
            let mut lines = Vec::new();
            for hunk in &selected_hunks {
                for line in &hunk.lines {
                    if line.kind != ChangeKindLine::Removed {
                        lines.push(line.text.clone());
                    }
                }
            }
            keeping_eol(full_after_hint, |hint| {
                Ok(join_lines(&lines, hint.ends_with('\n')))
            })
        }
        ChangeKind::Deleted => {
            if selected_hunks.len() != file.hunks.len() {
                return Err("deleting a file requires approving the whole file".into());
            }
            Ok(String::new())
        }
        ChangeKind::Modified => {
            let original = before.unwrap_or("");
            let hunks: Vec<UnifiedHunk> = selected_hunks
                .iter()
                .map(|hunk| UnifiedHunk {
                    old_start: hunk.old_start,
                    header: hunk.header.clone(),
                    lines: hunk.lines.clone(),
                })
                .collect();
            apply_unified_hunks(original, &hunks, &file.path)
        }
    }
}

/// Content of one previewed file with only the `selected` hunks applied (external agent backends
/// that receive whole-file inputs use this to honour a partial approval).
pub(crate) fn apply_selected_hunks(
    before: Option<&str>,
    preview: &ApprovalPreview,
    selected: &[String],
    full_after: &str,
) -> Result<String, String> {
    apply_preview_selection(before, preview, selected, full_after).map_err(|err| err.to_string())
}

/// `diff` (hunks, with or without `---`/`+++` headers) applied to `before`, as the content the
/// change would leave. External agents describe an edit as a diff; this gives the "after" side
/// for an approval preview.
pub(crate) fn apply_diff_text(before: &str, diff: &str, path: &str) -> Result<String, String> {
    let with_headers = if diff.lines().any(|l| l.starts_with("--- ")) {
        diff.to_owned()
    } else {
        format!("--- a/{path}\n+++ b/{path}\n{diff}")
    };
    let ops = parse_unified_patch(&with_headers).map_err(|err| err.to_string())?;
    let mut content = before.to_owned();
    for op in ops {
        if let OpKind::Unified { hunks, .. } = op.kind {
            content = apply_unified_hunks(&content, &hunks, path).map_err(|err| err.to_string())?;
        }
    }
    Ok(content)
}

/// Every file the patch of `args` writes, moves included, however many there are.
pub(in crate::native) fn planned_paths(root: &Path, args: &Value) -> Vec<String> {
    plan_patch(root, args, true)
        .map(|plan| {
            plan.files
                .into_iter()
                .map(|file| file.state.requested)
                .collect()
        })
        .unwrap_or_default()
}

pub(in crate::native) fn patch_preview(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<ApprovalPreview, ToolError> {
    Ok(plan_patch(root, args, allow_outside)?.preview)
}
