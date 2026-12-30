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
        let target = lines
            .get(index)
            .and_then(|line| line.strip_prefix("*** Move to:"))
            .map(str::trim);
        if let Some(target) = target {
            if target.is_empty() {
                return Err(format!("apply_patch {path}: `*** Move to:` needs a path").into());
            }
            index += 1;
        }
        let mut blocks = Vec::new();
        while index < lines.len() && !lines[index].starts_with("*** ") {
            let search = lines[index].trim_end();
            // Blank lines that only separate blocks, not a hunk's blank context line.
            if lines[index].is_empty()
                && lines[index..]
                    .iter()
                    .find(|line| !line.is_empty())
                    .is_none_or(|line| {
                        line.starts_with("@@")
                            || line.starts_with("*** ")
                            || is_search_marker(line.trim_end())
                    })
            {
                index += 1;
            } else if is_search_marker(search) {
                blocks.push(parse_marker_block(&lines, &mut index, &path)?);
            } else if is_hunk_line(lines[index]) {
                blocks.push(parse_hunk(&lines, &mut index, &path)?);
            } else {
                return Err(format!(
                    "apply_patch {path}: line {}: expected `@@`, a ` `/`-`/`+` line or `<<<<<<< SEARCH`, found `{}`",
                    index + 1,
                    search
                )
                .into());
            }
        }
        if blocks.is_empty() {
            return Err(format!(
                "apply_patch {path}: `*** Update File:` has no `@@` hunks or search/replace blocks"
            )
            .into());
        }
        ops.push(FileOp {
            path: target.map_or_else(|| path.clone(), str::to_owned),
            old_path: target.map(|_| path.clone()),
            kind: OpKind::Blocks { path, blocks },
        });
    }
    if ops.is_empty() {
        return Err("apply_patch: no search/replace blocks found".into());
    }
    Ok(ops)
}

fn is_search_marker(line: &str) -> bool {
    line.starts_with("<<<<<<<") || line == "------- SEARCH"
}

/// A line that can open or continue a `@@` hunk.
fn is_hunk_line(line: &str) -> bool {
    line.is_empty() || line.starts_with("@@") || line.starts_with([' ', '-', '+'])
}

/// One `<<<<<<< SEARCH` block, from its marker line at `index`.
fn parse_marker_block(
    lines: &[&str],
    at: &mut usize,
    path: &str,
) -> Result<SearchBlock, ToolError> {
    let mut index = *at;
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
        return Err(format!("apply_patch {path}: search block has no `=======` divider").into());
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
        return Err(format!("apply_patch {path}: search block has an empty search text").into());
    }
    *at = index;
    Ok(SearchBlock {
        old,
        new,
        replace_all: false,
        hunk: None,
    })
}

/// The hunk form of Codex-trained models: `@@ [anchor]` lines, then ` `, `-` and `+` lines,
/// optionally closed by `*** End of File`.
fn parse_hunk(lines: &[&str], at: &mut usize, path: &str) -> Result<SearchBlock, ToolError> {
    let start = *at;
    let mut index = start;
    let mut place = HunkPlace::default();
    while let Some(anchor) = lines.get(index).and_then(|line| line.strip_prefix("@@")) {
        // A unified range (`@@ -1,3 +1,3 @@ fn main`) says nothing reliable but its tail.
        let anchor = match parse_hunk_header(lines[index]) {
            Some(_) => anchor.split_once("@@").map_or("", |(_, tail)| tail),
            None => anchor,
        };
        if !anchor.trim().is_empty() {
            place.anchors.push(anchor.trim().to_owned());
        }
        index += 1;
    }
    // Each line with whether it is in the old text, the new text, or both.
    let mut body: Vec<(char, &str)> = Vec::new();
    while let Some(&line) = lines.get(index) {
        if line.starts_with("@@") || line.starts_with("*** ") || is_search_marker(line.trim_end()) {
            break;
        }
        let mut chars = line.chars();
        match chars.next() {
            // Editors and models drop the space of a blank context line.
            None => body.push(('\0', "")),
            Some(sign @ (' ' | '-' | '+')) => body.push((sign, chars.as_str())),
            Some(_) => {
                return Err(format!(
                    "apply_patch {path}: line {}: a hunk line starts with ` `, `-` or `+`, found `{line}`",
                    index + 1
                )
                .into());
            }
        }
        index += 1;
    }
    // Blank lines between this hunk and what follows are not part of it.
    while body.last().is_some_and(|(sign, _)| *sign == '\0') {
        body.pop();
    }
    if lines.get(index).map(|line| line.trim_end()) == Some("*** End of File") {
        place.at_end = true;
        index += 1;
    }
    let side = |skip: char| -> Vec<&str> {
        body.iter()
            .filter(|(sign, _)| *sign != skip)
            .map(|(_, text)| *text)
            .collect()
    };
    let (old, new) = (side('+'), side('-'));
    if body.is_empty() {
        return Err(format!(
            "apply_patch {path}: line {}: the hunk has no ` `, `-` or `+` lines",
            start + 1
        )
        .into());
    }
    if old.is_empty() && !place.anchors.is_empty() {
        return Err(format!(
            "apply_patch {path}: line {}: a hunk that only adds lines needs a context line to show where",
            start + 1
        )
        .into());
    }
    *at = index;
    Ok(SearchBlock {
        old: join_block(&old),
        new: join_block(&new),
        replace_all: false,
        hunk: Some(place),
    })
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
