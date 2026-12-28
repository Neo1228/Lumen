//! The extra roots of a task that spans repositories. A tool call is checked against exactly one
//! root — the working directory or one of [`ChatRequest::extra_roots`] — with the same rules as a
//! session with a single folder, so nothing outside the chosen folders becomes reachable.
//!
//! [`ChatRequest::extra_roots`]: crate::ChatRequest

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::approval::preview_for_call;
use super::defs::arg_str;
use super::error::ToolError;
use super::paths::{is_within, resolve_tool_path};
use crate::types::{ApprovalPreview, FileChange, HarnessMode};

/// The root a call works in. Relative paths always belong to `primary`; an absolute path inside
/// an extra root selects that root. A call that would change files of two roots is refused.
pub(crate) fn root_for_call<'a>(
    primary: &'a Path,
    extra: &'a [PathBuf],
    name: &str,
    args: &Value,
) -> Result<&'a Path, ToolError> {
    if extra.is_empty() {
        return Ok(primary);
    }
    let requested: Vec<String> = match name {
        "apply_patch" | "edit" => preview_for_call(primary, HarnessMode::Full, name, args)
            .ok()
            .flatten()
            .map(|preview| preview.files.into_iter().map(|file| file.path).collect())
            .unwrap_or_default(),
        _ => arg_str(args, "path")
            .filter(|path| !path.trim().is_empty())
            .map(str::to_owned)
            .into_iter()
            .collect(),
    };
    let mut chosen: Option<&Path> = None;
    for path in requested {
        let root = root_of(primary, extra, &path);
        if chosen.is_some_and(|known| known != root) {
            return Err(ToolError::Message(format!(
                "{name} may only change files of one repository per call; split it"
            )));
        }
        chosen = Some(root);
    }
    Ok(chosen.unwrap_or(primary))
}

fn root_of<'a>(primary: &'a Path, extra: &'a [PathBuf], requested: &str) -> &'a Path {
    if !Path::new(requested).is_absolute() {
        return primary;
    }
    let Ok(resolved) = resolve_tool_path(primary, requested, true) else {
        return primary;
    };
    if is_within(primary, &resolved) {
        return primary;
    }
    extra
        .iter()
        .find(|root| {
            lumen_common::paths::canonicalize(root).is_ok_and(|root| is_within(&root, &resolved))
        })
        .map_or(primary, PathBuf::as_path)
}

/// Name the files of an extra root by their full path, so approvals say which repository.
pub(crate) fn absolute_preview(
    primary: &Path,
    root: &Path,
    preview: Option<ApprovalPreview>,
) -> Option<ApprovalPreview> {
    let mut preview = preview?;
    if root != primary {
        for file in &mut preview.files {
            file.path = absolute(root, &file.path);
        }
    }
    Some(preview)
}

/// A change in an extra root carries its full path: a relative one means the working directory.
pub(crate) fn absolute_changes(primary: &Path, root: &Path, changes: &mut [FileChange]) {
    if root != primary {
        for change in changes {
            change.path = absolute(root, &change.path);
        }
    }
}

fn absolute(root: &Path, path: &str) -> String {
    root.join(path).to_string_lossy().into_owned()
}

/// Listing and search results are relative to the root they ran in; say which one.
pub(crate) fn label_output(primary: &Path, root: &Path, name: &str, text: String) -> String {
    if root != primary && matches!(name, "list_dir" | "glob" | "search_files" | "symbol_map") {
        format!("Paths below are relative to {}\n{text}", root.display())
    } else {
        text
    }
}
