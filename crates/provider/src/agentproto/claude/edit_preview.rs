use super::*;

/// One replacement an edit tool asks for.
pub(super) struct Replacement<'a> {
    pub(super) old: &'a str,
    pub(super) new: &'a str,
    pub(super) all: bool,
}

/// The replacements of an `Edit` or `MultiEdit` call; `None` when it does not say them.
pub(super) fn replacements<'a>(tool: &str, input: &'a Value) -> Option<Vec<Replacement<'a>>> {
    let one = |edit: &'a Value| {
        Some(Replacement {
            old: edit.get("old_string")?.as_str()?,
            new: edit.get("new_string")?.as_str()?,
            all: edit
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    };
    if tool == "MultiEdit" {
        let edits = input.get("edits")?.as_array()?;
        edits.iter().map(one).collect()
    } else {
        one(input).map(|edit| vec![edit])
    }
}

/// `base` with every replacement made in turn. `None` when one does not match literally: the
/// CLI may still apply it (it forgives line ends and quote marks), so the result is not known.
pub(super) fn replaced(base: Option<&str>, edits: &[Replacement<'_>]) -> Option<String> {
    let mut text = base.map(str::to_owned);
    for edit in edits {
        text = Some(match text {
            // An empty search text creates the file.
            None if edit.old.is_empty() => edit.new.to_owned(),
            Some(text) if !edit.old.is_empty() && text.contains(edit.old) => {
                if edit.all {
                    text.replace(edit.old, edit.new)
                } else {
                    text.replacen(edit.old, edit.new, 1)
                }
            }
            _ => return None,
        });
    }
    text
}

/// What a notebook cell holds now, for a `NotebookEdit` of an existing cell.
pub(super) fn cell_source(notebook: Option<&str>, input: &Value) -> String {
    let id = input.get("cell_id").and_then(Value::as_str);
    let insert = input.get("edit_mode").and_then(Value::as_str) == Some("insert");
    let source = notebook
        .filter(|_| !insert)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|notebook| {
            let cells = notebook.get("cells")?.as_array()?;
            cells
                .iter()
                .find(|cell| cell.get("id").and_then(Value::as_str) == id)?
                .get("source")
                .cloned()
        });
    match source {
        Some(Value::String(text)) => text,
        Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

/// For the tools that write a file, read it and compute the diff the user is asked to approve.
/// What cannot be diffed (binary or very large files) is described on the preview instead.
pub(super) fn edit_preview(
    cwd: &Path,
    tool: &str,
    input: &Value,
) -> (Option<EditPlan>, Option<ApprovalPreview>) {
    let key = match tool {
        "Write" | "Edit" | "MultiEdit" => "file_path",
        "NotebookEdit" => "notebook_path",
        _ => return (None, None),
    };
    let Some(path) = input.get(key).and_then(Value::as_str) else {
        return (None, None);
    };
    let full = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        cwd.join(path)
    };
    let display = full
        .strip_prefix(cwd)
        .unwrap_or(&full)
        .to_string_lossy()
        .replace('\\', "/");
    let before = Content::read(&full);
    let fragment = |old: &str, new: &str| {
        let side = Side::fragment(&display, old, new, &before);
        (None, Some(crate::native::sides_preview(vec![side])))
    };
    let after = match tool {
        "Write" => {
            let Some(content) = input.get("content").and_then(Value::as_str) else {
                return (None, None);
            };
            Content::of_bytes(content.as_bytes().to_vec())
        }
        "NotebookEdit" => {
            let delete = input.get("edit_mode").and_then(Value::as_str) == Some("delete");
            let new = input
                .get("new_source")
                .and_then(Value::as_str)
                .filter(|_| !delete)
                .unwrap_or_default();
            let mut old = cell_source(before.text(), input);
            // A deletion must never read as no change: name the cell when it is not found.
            if delete && old.is_empty() {
                let id = input.get("cell_id").and_then(Value::as_str);
                old = format!("cell_id: {}", id.unwrap_or_default());
            }
            return fragment(&old, new);
        }
        _ => {
            let Some(edits) = replacements(tool, input) else {
                return (None, None);
            };
            let base = match &before {
                Content::Text(text) | Content::Encoded(text, _) => Some(Some(text.as_str())),
                Content::Absent => Some(None),
                Content::Opaque { .. } => None,
            };
            match base.and_then(|base| replaced(base, &edits)) {
                Some(after) => Content::of_bytes(after.into_bytes()),
                None => {
                    let old: Vec<&str> = edits.iter().map(|edit| edit.old).collect();
                    let new: Vec<&str> = edits.iter().map(|edit| edit.new).collect();
                    return fragment(&old.join("\n"), &new.join("\n"));
                }
            }
        }
    };
    if matches!(before, Content::Opaque { .. }) || matches!(after, Content::Opaque { .. }) {
        let side = Side::of(&display, before, after);
        return (None, Some(crate::native::sides_preview(vec![side])));
    }
    let Some(after) = after.text().map(str::to_owned) else {
        return (None, None);
    };
    let marked = matches!(before, Content::Encoded(..));
    let before = before.text().map(str::to_owned);
    let preview = crate::native::text_diff_preview(&display, before.as_deref(), Some(&after));
    let plan = EditPlan {
        tool: tool.to_string(),
        path: display,
        before,
        after,
        marked,
    };
    (Some(plan), Some(preview))
}
