use super::*;

pub(super) fn parse_edits_array(edits: &[Value]) -> Result<Vec<FileOp>, ToolError> {
    if edits.is_empty() {
        return Err("apply_patch: `edits` is empty".into());
    }
    let mut ops = Vec::new();
    for (index, entry) in edits.iter().enumerate() {
        entry.as_object().ok_or_else(|| {
            ToolError::Message(format!("apply_patch: edits[{index}] must be an object"))
        })?;
        let path = pick_str(entry, &["path", "file"])
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| {
                ToolError::Message(format!("apply_patch: edits[{index}] needs a `path`"))
            })?
            .to_owned();
        if let Some(blocks) = entry.get("blocks").and_then(Value::as_array) {
            let mut parsed = Vec::new();
            for (block_index, block) in blocks.iter().enumerate() {
                let old = pick_str(block, &["old_text", "search", "find", "old"])
                    .ok_or_else(|| {
                        ToolError::Message(format!(
                            "apply_patch: edits[{index}].blocks[{block_index}] needs `search` or `old_text`"
                        ))
                    })?
                    .to_owned();
                let new = pick_str(block, &["new_text", "replace", "replacement", "new"])
                    .ok_or_else(|| {
                        ToolError::Message(format!(
                            "apply_patch: edits[{index}].blocks[{block_index}] needs `replace` or `new_text`"
                        ))
                    })?
                    .to_owned();
                let replace_all = block
                    .get("replace_all")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                parsed.push(SearchBlock {
                    old,
                    new,
                    replace_all,
                    hunk: None,
                });
            }
            if parsed.is_empty() {
                return Err(format!("apply_patch: edits[{index}].blocks is empty").into());
            }
            ops.push(FileOp {
                path: path.clone(),
                old_path: None,
                kind: OpKind::Blocks {
                    path,
                    blocks: parsed,
                },
            });
            continue;
        }
        let Some(old) = pick_str(entry, &["old_text", "search", "find", "old"]) else {
            return Err(format!(
                "apply_patch: edits[{index}] needs `old_text`/`search` and `new_text`/`replace` (or `blocks`)"
            )
            .into());
        };
        let Some(new) = pick_str(entry, &["new_text", "replace", "replacement", "new"]) else {
            return Err(format!("apply_patch: edits[{index}] needs `new_text`/`replace`").into());
        };
        if old.is_empty() {
            return Err(
                format!("apply_patch: edits[{index}] search text must not be empty").into(),
            );
        }
        let replace_all = entry
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        ops.push(FileOp {
            path: path.clone(),
            old_path: None,
            kind: OpKind::Blocks {
                path,
                blocks: vec![SearchBlock {
                    old: old.to_owned(),
                    new: new.to_owned(),
                    replace_all,
                    hunk: None,
                }],
            },
        });
    }
    Ok(ops)
}

pub(super) fn parse_apply_patch_args(args: &Value) -> Result<Vec<FileOp>, ToolError> {
    if let Some(text) = pick_str(args, &["patch", "diff", "input"]) {
        return decode_patch_text(text);
    }
    if let Some(edits) = args.get("edits").and_then(Value::as_array) {
        return parse_edits_array(edits);
    }
    let Some(path) = pick_str(args, &["path", "file"]).filter(|p| !p.trim().is_empty()) else {
        return Err(
            "apply_patch requires a `patch` string, an `edits` array, or `path` with `old_text`/`search` and `new_text`/`replace`"
                .into(),
        );
    };
    let Some(old) = pick_str(args, &["old_text", "search", "find", "old"]) else {
        return Err("apply_patch with `path` requires `old_text` or `search`".into());
    };
    let Some(new) = pick_str(args, &["new_text", "replace", "replacement", "new"]) else {
        return Err("apply_patch with `path` requires `new_text` or `replace`".into());
    };
    if old.is_empty() {
        return Err("apply_patch search text must not be empty".into());
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(vec![FileOp {
        path: path.to_owned(),
        old_path: None,
        kind: OpKind::Blocks {
            path: path.to_owned(),
            blocks: vec![SearchBlock {
                old: old.to_owned(),
                new: new.to_owned(),
                replace_all,
                hunk: None,
            }],
        },
    }])
}
