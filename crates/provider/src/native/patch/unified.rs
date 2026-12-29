use super::*;

pub(super) fn strip_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

pub(super) fn parse_path_header(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let raw = raw
        .split('\t')
        .next()
        .unwrap_or(raw)
        .trim()
        .trim_matches('"');
    if raw.is_empty() || raw == "/dev/null" {
        return None;
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    Some(raw.to_owned())
}

pub(super) fn parse_range(part: &str, sign: char) -> Option<(u32, u32)> {
    let body = part.strip_prefix(sign)?;
    let (start, count) = match body.split_once(',') {
        Some((start, count)) => (start, count),
        None => (body, "1"),
    };
    Some((start.parse().ok()?, count.parse().ok()?))
}

pub(super) fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let body = line.strip_prefix("@@ ")?;
    let end = body.find(" @@")?;
    let mut parts = body[..end].split_whitespace();
    let (old_start, old_count) = parse_range(parts.next()?, '-')?;
    let (new_start, new_count) = parse_range(parts.next()?, '+')?;
    Some((old_start, old_count, new_start, new_count))
}

pub(super) fn unified_error(path: &str, message: impl AsRef<str>) -> ToolError {
    format!("apply_patch {path}: {}", message.as_ref()).into()
}

pub(super) fn parse_unified_patch(text: &str) -> Result<Vec<FileOp>, ToolError> {
    let lines: Vec<&str> = text.lines().map(strip_cr).collect();
    let mut ops = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        if line.starts_with("diff --git ") || line.starts_with("index ") {
            index += 1;
            continue;
        }
        let Some(old_raw) = line.strip_prefix("--- ") else {
            if line.trim().is_empty() {
                index += 1;
                continue;
            }
            return Err(format!(
                "apply_patch: expected `--- old` or `+++ new` at line {}, found `{}`; use a unified diff or search/replace blocks",
                index + 1,
                crate::native::defs::escape_controls(line.trim())
            )
            .into());
        };
        let old_path = parse_path_header(old_raw);
        index += 1;
        let Some(new_raw) = lines.get(index).and_then(|l| l.strip_prefix("+++ ")) else {
            return Err(format!(
                "apply_patch: expected `+++ new` after `---` at line {}",
                index + 1
            )
            .into());
        };
        let new_path = parse_path_header(new_raw);
        index += 1;
        let create = old_path.is_none() && new_path.is_some();
        let delete = old_path.is_some() && new_path.is_none();
        let path = new_path.or_else(|| old_path.clone()).ok_or_else(|| {
            ToolError::Message("apply_patch: both --- and +++ are /dev/null".to_string())
        })?;
        let mut hunks = Vec::new();
        while index < lines.len() {
            let line = lines[index];
            if line.starts_with("--- ")
                || line.starts_with("diff --git ")
                || line.starts_with("*** ")
            {
                break;
            }
            let Some((old_start, old_count, new_start, new_count)) = parse_hunk_header(line) else {
                if line.starts_with("@@") {
                    return Err(unified_error(
                        &path,
                        format!("invalid hunk header at line {}: `{line}`", index + 1),
                    ));
                }
                if line.trim().is_empty() {
                    index += 1;
                    continue;
                }
                return Err(unified_error(
                    &path,
                    format!("unexpected line {}: `{}`", index + 1, line),
                ));
            };
            let header = line.to_owned();
            index += 1;
            let mut hunk_lines = Vec::new();
            let (mut seen_old, mut seen_new) = (0u32, 0u32);
            while index < lines.len() {
                let l = lines[index];
                if l.starts_with("@@") || l.starts_with("diff --git ") || l.starts_with("*** ") {
                    break;
                }
                if l.starts_with('\\') {
                    index += 1;
                    continue;
                }
                let (kind, body) = match l.as_bytes().first() {
                    Some(b' ') => (ChangeKindLine::Context, &l[1..]),
                    Some(b'+') => (ChangeKindLine::Added, &l[1..]),
                    Some(b'-') => (ChangeKindLine::Removed, &l[1..]),
                    None => (ChangeKindLine::Context, ""),
                    Some(_) => {
                        return Err(unified_error(
                            &path,
                            format!(
                                "hunk `{header}` has an invalid line at {}: `{}` (lines need a leading space, +, or -)",
                                index + 1,
                                l
                            ),
                        ));
                    }
                };
                match kind {
                    ChangeKindLine::Context => {
                        seen_old += 1;
                        seen_new += 1;
                    }
                    ChangeKindLine::Added => seen_new += 1,
                    ChangeKindLine::Removed => seen_old += 1,
                }
                hunk_lines.push(PreviewLine {
                    kind,
                    old: None,
                    new: None,
                    text: body.to_owned(),
                });
                index += 1;
                if seen_old >= old_count && seen_new >= new_count {
                    // Consume a trailing `\ No newline` marker if present.
                    if lines.get(index).is_some_and(|l| l.starts_with('\\')) {
                        index += 1;
                    }
                    break;
                }
            }
            if seen_old != old_count || seen_new != new_count {
                return Err(unified_error(
                    &path,
                    format!(
                        "hunk `{header}` says -{old_start},{old_count} +{new_start},{new_count} but has {seen_old} old and {seen_new} new lines; fix the hunk counts"
                    ),
                ));
            }
            hunks.push(UnifiedHunk {
                old_start,
                header,
                lines: hunk_lines,
            });
        }
        ops.push(FileOp {
            path,
            old_path,
            kind: OpKind::Unified {
                hunks,
                create,
                delete,
            },
        });
    }
    if ops.is_empty() {
        return Err(
            "apply_patch: no unified diff file sections found; expected `--- a/path` and `+++ b/path`"
                .into(),
        );
    }
    Ok(ops)
}
