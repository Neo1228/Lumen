use super::*;

pub(super) fn parse_search_blocks(text: &str) -> Result<Vec<FileOp>, ToolError> {
    let lines: Vec<&str> = text.lines().map(strip_cr).collect();
    let mut ops: Vec<FileOp> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim_end();
        if trimmed == "*** Begin Patch" || trimmed == "*** End Patch" || trimmed.is_empty() {
            index += 1;
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("*** Add File:") {
            let path = path.trim();
            if path.is_empty() {
                return Err("apply_patch: `*** Add File:` needs a path".into());
            }
            index += 1;
            let mut content = String::new();
            while index < lines.len() && !lines[index].starts_with("*** ") {
                let raw = lines[index];
                let body = raw.strip_prefix('+').unwrap_or(raw);
                content.push_str(body);
                content.push('\n');
                index += 1;
            }
            ops.push(FileOp {
                path: path.to_owned(),
                old_path: None,
                kind: OpKind::Create {
                    path: path.to_owned(),
                    content,
                },
            });
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("*** Delete File:") {
            let path = path.trim();
            if path.is_empty() {
                return Err("apply_patch: `*** Delete File:` needs a path".into());
            }
            ops.push(FileOp {
                path: path.to_owned(),
                old_path: None,
                kind: OpKind::Delete {
                    path: path.to_owned(),
                },
            });
            index += 1;
            continue;
        }
        let Some(path) = trimmed.strip_prefix("*** Update File:") else {
            return Err(format!(
                "apply_patch: line {}: expected `*** Update File: path`, `*** Add File: path`, `*** Delete File: path`, or a unified diff",
                index + 1
            )
            .into());
        };
        let path = path.trim().to_owned();
        if path.is_empty() {
            return Err("apply_patch: `*** Update File:` needs a path".into());
        }
        index += 1;
        let mut blocks = Vec::new();
        while index < lines.len() && !lines[index].starts_with("*** ") {
            let search = lines[index].trim_end();
            if !(search.starts_with("<<<<<<<") || search == "------- SEARCH") {
                return Err(format!(
                    "apply_patch {path}: line {}: expected `<<<<<<< SEARCH`, found `{}`",
                    index + 1,
                    search
                )
                .into());
            }
            index += 1;
            let mut old_lines: Vec<&str> = Vec::new();
            let mut found_divider = false;
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with("=======") || l == "------- REPLACE" {
                    found_divider = true;
                    index += 1;
                    break;
                }
                if l.starts_with(">>>>>>>") || l.starts_with("*** ") {
                    return Err(format!(
                        "apply_patch {path}: search block starting near line {} has no `=======` divider",
                        index + 1
                    )
                    .into());
                }
                old_lines.push(l);
                index += 1;
            }
            if !found_divider {
                return Err(
                    format!("apply_patch {path}: search block has no `=======` divider").into(),
                );
            }
            let mut new_lines: Vec<&str> = Vec::new();
            let mut found_end = false;
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with(">>>>>>>") || l == "+++++++ END" {
                    found_end = true;
                    index += 1;
                    break;
                }
                if l.starts_with("*** ") {
                    break;
                }
                new_lines.push(l);
                index += 1;
            }
            if !found_end {
                return Err(format!(
                    "apply_patch {path}: search block has no `>>>>>>> REPLACE` terminator"
                )
                .into());
            }
            let old = join_block(&old_lines);
            let new = join_block(&new_lines);
            if old.is_empty() {
                return Err(
                    format!("apply_patch {path}: search block has an empty search text").into(),
                );
            }
            blocks.push(SearchBlock {
                old,
                new,
                replace_all: false,
            });
        }
        if blocks.is_empty() {
            return Err(format!(
                "apply_patch {path}: `*** Update File:` has no search/replace blocks"
            )
            .into());
        }
        ops.push(FileOp {
            path: path.clone(),
            old_path: None,
            kind: OpKind::Blocks { path, blocks },
        });
    }
    if ops.is_empty() {
        return Err("apply_patch: no search/replace blocks found".into());
    }
    Ok(ops)
}

pub(super) fn join_block(lines: &[&str]) -> String {
    let mut out = lines.join("\n");
    if !lines.is_empty() {
        out.push('\n');
    }
    out
}

pub(super) fn decode_patch_text(text: &str) -> Result<Vec<FileOp>, ToolError> {
    if text.trim().is_empty() {
        return Err("apply_patch: patch text is empty".into());
    }
    if text.contains("*** Update File:")
        || text.contains("*** Add File:")
        || text.contains("*** Delete File:")
        || text.contains("<<<<<<< SEARCH")
    {
        return parse_search_blocks(text);
    }
    let looks_unified = text.contains("@@")
        || text.lines().any(|l| l.starts_with("--- "))
            && text.lines().any(|l| l.starts_with("+++ "));
    if looks_unified {
        parse_unified_patch(text)
    } else {
        parse_search_blocks(text)
    }
}

pub(super) fn pick_str<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| obj.get(*key).and_then(Value::as_str))
}
