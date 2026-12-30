use super::*;

pub(super) fn normalize_blocks(raw: &str) -> Vec<String> {
    raw.lines().map(|line| strip_cr(line).to_owned()).collect()
}

pub(super) fn normalized_line(line: &str, mode: u8) -> String {
    match mode {
        0 => line.to_owned(),
        1 => line.trim_end().to_owned(),
        2 => line.trim().to_owned(),
        _ => line.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

pub(super) fn block_matches_at(lines: &[String], block: &[String], at: usize, mode: u8) -> bool {
    if at + block.len() > lines.len() {
        return false;
    }
    lines
        .iter()
        .skip(at)
        .zip(block.iter())
        .all(|(line, want)| normalized_line(line, mode) == normalized_line(want, mode))
}

/// Find `block` in `lines`; exact matches win, then progressively looser whitespace matching.
/// Within one mode the match nearest `expected` is chosen.
pub(super) fn find_block(
    lines: &[String],
    block: &[String],
    expected: usize,
) -> Option<(usize, u8)> {
    if block.is_empty() {
        return Some((expected.min(lines.len()), 0));
    }
    let max = expected.min(lines.len());
    for mode in 0..=3 {
        let mut best: Option<usize> = None;
        for at in 0..=lines.len().saturating_sub(block.len()) {
            if block_matches_at(lines, block, at, mode) {
                let closer = best.is_none_or(|current| {
                    at.abs_diff(max) < current.abs_diff(max)
                        || (at.abs_diff(max) == current.abs_diff(max) && at < current)
                });
                if closer {
                    best = Some(at);
                    if at == max {
                        break;
                    }
                }
            }
        }
        if let Some(at) = best {
            return Some((at, mode));
        }
    }
    None
}

pub(super) fn count_block_matches(lines: &[String], block: &[String], mode: u8) -> usize {
    if block.is_empty() || block.len() > lines.len() {
        return 0;
    }
    (0..=lines.len() - block.len())
        .filter(|at| block_matches_at(lines, block, *at, mode))
        .count()
}

pub(super) fn nearby(lines: &[String], at: usize) -> String {
    if lines.is_empty() {
        return "(file is empty)".to_owned();
    }
    let start = at.saturating_sub(2).min(lines.len().saturating_sub(1));
    let end = (start + 5).min(lines.len());
    lines[start..end]
        .iter()
        .enumerate()
        .map(|(offset, line)| format!("{:>4}| {}", start + offset + 1, line))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn split_eol(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

/// Run `edit` on `content` with LF line endings, then give every kept line its own ending back.
/// Lines the edit wrote take the file's majority ending.
pub(super) fn keeping_eol(
    content: &str,
    edit: impl FnOnce(&str) -> Result<String, ToolError>,
) -> Result<String, ToolError> {
    if !content.contains("\r\n") {
        return edit(content);
    }
    let edited = edit(&content.replace("\r\n", "\n"))?;
    let before: Vec<(&str, &str)> = content.split_inclusive('\n').map(split_eol).collect();
    let after: Vec<(&str, &str)> = edited.split_inclusive('\n').map(split_eol).collect();
    let terminated = before.iter().filter(|(_, eol)| !eol.is_empty()).count();
    let crlf = before.iter().filter(|(_, eol)| *eol == "\r\n").count();
    let major = if crlf * 2 >= terminated { "\r\n" } else { "\n" };
    let texts = |lines: &[(&str, &str)]| -> Vec<String> {
        lines.iter().map(|(text, _)| (*text).to_owned()).collect()
    };
    let mut kept: Vec<Option<&str>> = vec![None; after.len()];
    if crlf != terminated {
        for (_, old, new) in lcs_ops(&texts(&before), &texts(&after)) {
            if let (Some(old), Some(new)) = (old, new)
                && let (Some((_, eol)), Some(slot)) = (before.get(old), kept.get_mut(new))
                && !eol.is_empty()
            {
                *slot = Some(eol);
            }
        }
    }
    let mut out = String::with_capacity(edited.len() + after.len());
    for ((text, eol), kept) in after.iter().zip(kept) {
        out.push_str(text);
        if !eol.is_empty() {
            out.push_str(kept.unwrap_or(major));
        }
    }
    Ok(out)
}

pub(super) fn leading_ws(line: &str) -> &str {
    line.get(..line.len() - line.trim_start().len())
        .unwrap_or_default()
}

/// `new` moved from the indentation the search text used to the one the matched lines have.
pub(super) fn reindent(new: &[String], old: &[String], found: &[String]) -> Vec<String> {
    let Some((want, have)) = old
        .iter()
        .zip(found)
        .find(|(want, _)| !want.trim().is_empty())
    else {
        return new.to_vec();
    };
    let (from, to) = (leading_ws(want), leading_ws(have));
    new.iter()
        .map(|line| match line.strip_prefix(from) {
            Some(rest) if !line.trim().is_empty() => format!("{to}{rest}"),
            _ => line.clone(),
        })
        .collect()
}

/// Replace the exact occurrences `at` of `old`. A one-line search that starts after a line's
/// indentation gives the further lines of `new` that indentation when they lack it.
pub(super) fn replace_exact(text: &str, old: &str, new: &str, at: &[usize]) -> String {
    let one_line = !old.strip_suffix('\n').unwrap_or(old).contains('\n');
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for &start in at {
        let Some(head) = text.get(cursor..start) else {
            continue;
        };
        out.push_str(head);
        let line_start = text
            .get(..start)
            .and_then(|head| head.rfind('\n'))
            .map_or(0, |end| end + 1);
        let indent = text.get(line_start..start).unwrap_or_default();
        let shift = one_line
            && !indent.is_empty()
            && indent.trim().is_empty()
            && (old.starts_with(char::is_whitespace)
                || new
                    .lines()
                    .skip(1)
                    .any(|line| !line.trim().is_empty() && !line.starts_with(indent)));
        for (index, line) in new.split_inclusive('\n').enumerate() {
            if shift && index > 0 && !line.trim().is_empty() {
                out.push_str(indent);
            }
            out.push_str(line);
        }
        cursor = start + old.len();
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    out
}

pub(super) fn apply_unified_hunks(
    content: &str,
    hunks: &[UnifiedHunk],
    path: &str,
) -> Result<String, ToolError> {
    keeping_eol(content, |text| apply_unified_hunks_lf(text, hunks, path))
}

pub(super) fn apply_search_blocks(
    content: &str,
    blocks: &[SearchBlock],
    path: &str,
) -> Result<String, ToolError> {
    keeping_eol(content, |text| apply_search_blocks_lf(text, blocks, path))
}

pub(super) fn apply_unified_hunks_lf(
    content: &str,
    hunks: &[UnifiedHunk],
    path: &str,
) -> Result<String, ToolError> {
    let trailing_newline = content.ends_with('\n');
    let mut lines: Vec<String> = content.lines().map(|l| strip_cr(l).to_owned()).collect();
    let mut cumulative: i64 = 0;
    for (hunk_index, hunk) in hunks.iter().enumerate() {
        let old_block: Vec<String> = hunk
            .lines
            .iter()
            .filter(|line| line.kind != ChangeKindLine::Added)
            .map(|line| line.text.clone())
            .collect();
        let expected = i64::from(hunk.old_start.saturating_sub(1)) + cumulative;
        let expected = expected.max(0) as usize;
        let at = if old_block.is_empty() {
            expected.min(lines.len())
        } else {
            match find_block(&lines, &old_block, expected) {
                Some((at, _)) => at,
                None => {
                    return Err(unified_error(
                        path,
                        format!(
                            "hunk {} `{}` did not match the file near line {} (tried exact and whitespace-insensitive matching). Re-read the file and regenerate the diff with current context.\nExpected:\n{}\nNearby file lines:\n{}",
                            hunk_index + 1,
                            hunk.header,
                            hunk.old_start,
                            old_block
                                .iter()
                                .enumerate()
                                .map(|(i, l)| format!("{:>4}| {}", i + 1, l))
                                .collect::<Vec<_>>()
                                .join("\n"),
                            nearby(&lines, expected)
                        ),
                    ));
                }
            }
        };
        // Context lines keep the file's own spelling (indentation, trailing space) when fuzzy
        // matching found them under a looser whitespace rule; only removed/added lines change.
        let mut replacement = Vec::new();
        let mut cursor = at;
        for line in &hunk.lines {
            match line.kind {
                ChangeKindLine::Context => {
                    replacement.push(
                        lines
                            .get(cursor)
                            .cloned()
                            .unwrap_or_else(|| line.text.clone()),
                    );
                    cursor += 1;
                }
                ChangeKindLine::Removed => {
                    cursor += 1;
                }
                ChangeKindLine::Added => replacement.push(line.text.clone()),
            }
        }
        let removed = old_block.len();
        let added = replacement.len();
        lines.splice(at..at + removed, replacement);
        cumulative += added as i64 - removed as i64;
    }
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    Ok(out)
}

pub(super) fn apply_search_blocks_lf(
    content: &str,
    blocks: &[SearchBlock],
    path: &str,
) -> Result<String, ToolError> {
    let original_had_newline = content.ends_with('\n');
    let mut text = content.to_owned();
    // Hunks come in file order: each is looked for after the one before.
    let mut cursor = 0;
    for (block_index, block) in blocks.iter().enumerate() {
        if let Some(place) = &block.hunk {
            cursor = apply_hunk(&mut text, block, place, cursor)
                .map_err(|reason| hunk_error(path, block_index, &reason))?;
            continue;
        }
        let old_lines = normalize_blocks(&block.old);
        let new_text = if block.new.is_empty() {
            String::new()
        } else if block.new.ends_with('\n') {
            block.new.clone()
        } else {
            // A block replacement keeps the surrounding line's newline when the search had one.
            let mut out = block.new.clone();
            if original_had_newline || text.ends_with('\n') {
                out.push('\n');
            }
            out
        };
        let new_lines = normalize_blocks(&new_text);
        let trailing = text.ends_with('\n');
        let mut lines: Vec<String> = text.lines().map(|l| strip_cr(l).to_owned()).collect();
        // Text copied exactly, but not as whole lines, wins over whitespace-insensitive lines.
        let old = block.old.replace("\r\n", "\n");
        let whole_lines = find_block(&lines, &old_lines, 0).is_some_and(|(_, mode)| mode == 0);
        if !whole_lines && !old.is_empty() {
            let found: Vec<usize> = text.match_indices(&old).map(|(at, _)| at).collect();
            // Only indentation before a match means the line rules below place it better.
            let inside_line = found.iter().any(|&at| {
                let head = text.get(..at).unwrap_or_default();
                let head = head.rsplit('\n').next().unwrap_or_default();
                let tail = text.get(at + old.len()..).unwrap_or_default();
                !head.trim().is_empty()
                    || !(old.ends_with('\n')
                        || tail
                            .split('\n')
                            .next()
                            .unwrap_or_default()
                            .trim()
                            .is_empty())
            });
            if inside_line {
                if !block.replace_all && found.len() > 1 {
                    return Err(ambiguous(path, block_index, found.len()));
                }
                let mut new = block.new.replace("\r\n", "\n");
                if old.ends_with('\n') && !new.is_empty() && !new.ends_with('\n') {
                    new.push('\n');
                }
                text = replace_exact(&text, &old, &new, &found);
                continue;
            }
        }
        let Some((at, mode)) = find_block(&lines, &old_lines, 0) else {
            let hint = old_lines.first().cloned().unwrap_or_default();
            return Err(unified_error(
                path,
                format!(
                    "search block {} did not match (first line: `{}`). Re-read the file and copy the current text exactly.\nSearch text:\n{}\nFile starts with:\n{}",
                    block_index + 1,
                    crate::native::defs::escape_controls(&hint),
                    block.old.trim_end(),
                    nearby(&lines, 0)
                ),
            ));
        };
        if !block.replace_all {
            let matches = count_block_matches(&lines, &old_lines, mode);
            if matches > 1 {
                return Err(ambiguous(path, block_index, matches));
            }
        }
        if block.replace_all {
            let mut out: Vec<String> = Vec::with_capacity(lines.len());
            let mut cursor = 0usize;
            while cursor < lines.len() {
                if block_matches_at(&lines, &old_lines, cursor, mode) {
                    let found = lines.get(cursor..).unwrap_or_default();
                    if mode >= 2 {
                        out.extend(reindent(&new_lines, &old_lines, found));
                    } else {
                        out.extend(new_lines.iter().cloned());
                    }
                    cursor += old_lines.len();
                } else {
                    if let Some(line) = lines.get(cursor) {
                        out.push(line.clone());
                    }
                    cursor += 1;
                }
            }
            lines = out;
        } else {
            let replacement = if mode >= 2 {
                reindent(&new_lines, &old_lines, lines.get(at..).unwrap_or_default())
            } else {
                new_lines
            };
            lines.splice(at..at + old_lines.len(), replacement);
        }
        text = lines.join("\n");
        if trailing {
            text.push('\n');
        }
    }
    Ok(text)
}

fn hunk_error(path: &str, block_index: usize, reason: &str) -> ToolError {
    unified_error(path, format!("hunk {} {reason}", block_index + 1))
}

/// Where `anchor` is at or after `from` (or, with `or_before`, anywhere): the first line that is
/// it, else the only line containing it. The flag says the whole line matched.
fn find_anchor(
    lines: &[String],
    anchor: &str,
    from: usize,
    or_before: bool,
) -> Result<(usize, bool), String> {
    let named = || crate::native::defs::escape_controls(anchor);
    let block = [anchor.to_owned()];
    let whole = |start: usize| {
        (0..=3).find_map(|mode| {
            (start..lines.len()).find(|&at| block_matches_at(lines, &block, at, mode))
        })
    };
    if let Some(at) = whole(from).or_else(|| or_before.then(|| whole(0)).flatten()) {
        return Ok((at, true));
    }
    let containing = |start: usize| {
        lines
            .iter()
            .enumerate()
            .skip(start)
            .filter(|(_, line)| line.contains(anchor))
            .map(|(at, _)| at)
            .collect::<Vec<_>>()
    };
    let mut found = containing(from);
    if found.is_empty() && or_before {
        found = containing(0);
    }
    match found[..] {
        [at] => Ok((at, false)),
        [] => Err(format!("anchor `{}` is not in the file", named())),
        _ => Err(format!(
            "anchor `{}` matches {} places; copy the whole enclosing line after `@@`",
            named(),
            found.len()
        )),
    }
}

/// Where the old lines of a hunk are, at or after `from`, and the whitespace rule that matched.
fn find_hunk(
    lines: &[String],
    old: &[String],
    place: &HunkPlace,
    from: usize,
    unique: bool,
) -> Result<(usize, u8), String> {
    let last = lines.len().checked_sub(old.len());
    for mode in 0..=3 {
        if place.at_end
            && let Some(at) =
                last.filter(|&at| at >= from && block_matches_at(lines, old, at, mode))
        {
            return Ok((at, mode));
        }
        let matching = |start: usize| {
            (start..=last.unwrap_or_default()).filter(|&at| block_matches_at(lines, old, at, mode))
        };
        // Out of order is still a match, when nothing follows the previous hunk.
        let start = if matching(from).next().is_some() {
            from
        } else {
            0
        };
        let mut found = matching(start);
        if let Some(at) = found.next() {
            let others = found.count();
            // Nothing after the anchor: a match before it must be the only one.
            if others > 0 && (unique || start < from) {
                return Err(format!(
                    "matches {} places; include more context lines or name the enclosing line after `@@`",
                    others + 1
                ));
            }
            return Ok((at, mode));
        }
    }
    Err(format!(
        "did not match. Re-read the file and copy the current lines exactly.\nExpected:\n{}\nNearby file lines:\n{}",
        old.join("\n"),
        nearby(lines, from)
    ))
}

/// Apply one `@@` hunk to `text` and return the line after it.
fn apply_hunk(
    text: &mut String,
    block: &SearchBlock,
    place: &HunkPlace,
    cursor: usize,
) -> Result<usize, String> {
    let trailing = text.ends_with('\n') || text.is_empty();
    let mut lines: Vec<String> = text.lines().map(|l| strip_cr(l).to_owned()).collect();
    let old = normalize_blocks(&block.old);
    let new = normalize_blocks(&block.new);
    let mut from = cursor;
    // Without an anchor that names a whole line, the context alone has to say where.
    let mut unique = place.anchors.is_empty();
    for (depth, anchor) in place.anchors.iter().enumerate() {
        // The hunk may repeat its innermost anchor as context, so the search starts on it.
        let start = if depth == 0 { from } else { from + 1 };
        let (at, whole) = find_anchor(&lines, anchor, start, depth == 0)?;
        from = at;
        unique |= !whole;
    }
    let (at, replacement) = if old.is_empty() {
        (lines.len(), new)
    } else {
        let (at, mode) = find_hunk(&lines, &old, place, from, unique)?;
        let replacement = if mode >= 2 {
            reindent(&new, &old, lines.get(at..).unwrap_or_default())
        } else {
            new
        };
        (at, replacement)
    };
    let next = at + replacement.len();
    lines.splice(at..at + old.len(), replacement);
    *text = lines.join("\n");
    if trailing && !text.is_empty() {
        text.push('\n');
    }
    Ok(next)
}

pub(super) fn ambiguous(path: &str, block_index: usize, matches: usize) -> ToolError {
    unified_error(
        path,
        format!(
            "search block {} matches {matches} places; include more surrounding lines or set replace_all",
            block_index + 1
        ),
    )
}

pub(super) fn write_file_op(
    target: &Path,
    after: Option<&[u8]>,
    create_dirs: bool,
) -> std::io::Result<()> {
    match after {
        Some(bytes) => {
            if create_dirs
                && let Some(parent) = target.parent()
                && !parent.exists()
            {
                fs::create_dir_all(parent)?;
            }
            write_atomic(target, bytes)
        }
        None => match fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        },
    }
}

/// Lines added and removed between two versions of a file (`after` is `None` for a deletion).
#[must_use]
pub fn line_counts(before: &[u8], after: Option<&[u8]>) -> (u32, u32) {
    tally_change(
        &shown_text(before),
        &after.map(shown_text).unwrap_or_default(),
    )
}

/// `bytes` as text for line counting: decoded by their mark, lossy UTF-8 otherwise.
pub(super) fn shown_text(bytes: &[u8]) -> Cow<'_, str> {
    text_encoding::decode(bytes).map_or_else(
        |_| String::from_utf8_lossy(bytes),
        |(text, _)| Cow::Owned(text),
    )
}

pub(in crate::native) fn tally_change(old: &str, new: &str) -> (u32, u32) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut removed = 0u32;
    let mut added = 0u32;
    let ops = lcs_ops(
        &old_lines
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>(),
        &new_lines
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>(),
    );
    for (kind, _, _) in ops {
        match kind {
            1 => removed = removed.saturating_add(1),
            2 => added = added.saturating_add(1),
            _ => {}
        }
    }
    (added, removed)
}

pub(in crate::native) fn apply_patch(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    selection: Option<&[String]>,
) -> PatchResult {
    let plan = match plan_patch(root, args, allow_outside) {
        Ok(plan) => plan,
        Err(err) => {
            return PatchResult {
                outcome: ToolOutcome::Error(err.to_string()),
                changes: Vec::new(),
            };
        }
    };
    let complete = selection.and_then(|_| plan.preview.complete());
    if let Some(ids) = selection {
        let Some(complete) = complete else {
            return PatchResult {
                outcome: ToolOutcome::Error(
                    "apply_patch preview was truncated; approve or deny the whole patch".to_owned(),
                ),
                changes: Vec::new(),
            };
        };
        let known: Vec<&str> = complete
            .files
            .iter()
            .flat_map(|file| file.hunks.iter().map(|hunk| hunk.id.as_str()))
            .collect();
        if let Some(unknown) = ids.iter().find(|id| !known.contains(&id.as_str())) {
            return PatchResult {
                outcome: ToolOutcome::Error(format!(
                    "apply_patch approval references unknown hunk `{unknown}`; re-run the edit"
                )),
                changes: Vec::new(),
            };
        }
    }
    // A rename is approved whole: half of it would copy a file or lose one.
    if let (Some(ids), Some(complete)) = (selection, complete) {
        let renamed = |planned: &PlannedFile| {
            plan.moves
                .iter()
                .any(|(from, to)| planned.state.resolved == *from || planned.state.resolved == *to)
        };
        let hunks: Vec<&PreviewHunk> = plan
            .files
            .iter()
            .zip(&complete.files)
            .filter(|(planned, _)| renamed(planned))
            .flat_map(|(_, shown)| &shown.hunks)
            .collect();
        let chosen = hunks.iter().filter(|hunk| ids.contains(&hunk.id)).count();
        if chosen != 0 && chosen != hunks.len() {
            return PatchResult {
                outcome: ToolOutcome::Error(
                    "apply_patch: approve every hunk of a rename, or none of them".to_owned(),
                ),
                changes: Vec::new(),
            };
        }
    }
    // Compute the final bytes for each file (all files or selected preview hunks).
    type Target<'a> = (
        PathBuf,
        Option<String>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        &'a PlannedFile,
    );
    let mut targets: Vec<Target<'_>> = Vec::new();
    for (index, planned) in plan.files.iter().enumerate() {
        let display = &planned.state.requested;
        if let Some(ids) = selection {
            let shown = complete.and_then(|complete| complete.files.get(index));
            // The preview was built for the content approved; reject a concurrent edit.
            if let Some(preview) = shown
                && let Some(base) = preview.base_hash.as_deref()
            {
                let current_hash =
                    planned.state.original.as_deref().map(|text| {
                        content_hash(&text_encoding::encode(text, planned.state.encoding))
                    });
                if current_hash.as_deref() != Some(base) {
                    return PatchResult {
                        outcome: ToolOutcome::Error(format!(
                            "apply_patch {display}: file changed after the approval preview; re-run the edit"
                        )),
                        changes: Vec::new(),
                    };
                }
            }
            // Verify selected ids belong to this file or another file in the plan.
            match apply_selected_preview(planned, shown, ids) {
                Ok(Some(next)) => {
                    if next == planned.state.original {
                        continue;
                    }
                    let after_bytes = next
                        .as_ref()
                        .map(|text| text_encoding::encode_over(text, planned.state.encoding));
                    let before_bytes = planned.state.before_bytes.clone();
                    if after_bytes == before_bytes {
                        continue;
                    }
                    targets.push((
                        planned.state.resolved.clone(),
                        next,
                        before_bytes,
                        after_bytes,
                        planned,
                    ));
                }
                Ok(None) => continue,
                Err(err) => {
                    return PatchResult {
                        outcome: ToolOutcome::Error(err.to_string()),
                        changes: Vec::new(),
                    };
                }
            }
        } else {
            let after_bytes = planned
                .after
                .as_ref()
                .map(|text| text_encoding::encode_over(text, planned.state.encoding));
            let before_bytes = planned.state.before_bytes.clone();
            if after_bytes == before_bytes {
                continue;
            }
            targets.push((
                planned.state.resolved.clone(),
                planned.after.clone(),
                before_bytes,
                after_bytes,
                planned,
            ));
        }
    }
    if targets.is_empty() {
        return PatchResult {
            outcome: ToolOutcome::Done("apply_patch made no selected changes".to_owned()),
            changes: Vec::new(),
        };
    }
    // A rename writes the new file before it removes the old one, and keeps its permissions.
    targets.sort_by_key(|(path, _, _, after, _)| {
        after.is_none() && plan.moves.iter().any(|(from, _)| from == path)
    });
    let origin = |path: &Path| {
        plan.moves
            .iter()
            .find(|(_, to)| to == path)
            .map(|(from, _)| from.as_path())
    };
    // Apply all writes; on any failure restore what this call already changed.
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let executable: Vec<bool> = targets
        .iter()
        .map(|(path, ..)| is_executable(origin(path).unwrap_or(path)))
        .collect();
    for (path, _, before, after, _) in &targets {
        let mut result = write_file_op(path, after.as_deref(), true);
        if result.is_ok() {
            applied.push((path.clone(), before.clone()));
            if after.is_some()
                && let Some(Ok(source)) = origin(path).map(fs::metadata)
            {
                result = fs::set_permissions(path, source.permissions());
            }
        }
        if let Err(err) = result {
            let mut rollback_failed = 0usize;
            for (done_path, old) in applied.iter().rev() {
                if write_file_op(done_path, old.as_deref(), true).is_err() {
                    rollback_failed += 1;
                }
            }
            let message = if rollback_failed == 0 {
                format!(
                    "apply_patch failed writing {}: {err}; earlier files were rolled back",
                    path.display()
                )
            } else {
                format!(
                    "apply_patch failed writing {}: {err}; rollback could not restore {rollback_failed} file(s)",
                    path.display()
                )
            };
            return PatchResult {
                outcome: ToolOutcome::Error(message),
                changes: Vec::new(),
            };
        }
    }
    let mut changes = Vec::new();
    let mut summary = Vec::new();
    for ((_, next, before, after, planned), executable) in targets.iter().zip(executable) {
        let before_text = before.as_deref().map(shown_text).unwrap_or_default();
        let after_text = next.clone().unwrap_or_default();
        let (added, removed) = tally_change(&before_text, &after_text);
        if let Some(rel) = planned.state.rel.clone() {
            changes.push(FileChange {
                path: rel.clone(),
                before: before.clone().into(),
                after: after.clone().into(),
                added,
                removed,
                executable,
            });
            summary.push(format!("{rel} (+{added} -{removed})"));
        } else {
            summary.push(format!(
                "{} (+{added} -{removed})",
                planned.state.resolved.display()
            ));
        }
    }
    let text = format!(
        "applied patch to {}: {}",
        crate::count_noun(changes.len().max(summary.len()), "file", "files"),
        summary.join(", ")
    );
    let _ = &plan.root;
    PatchResult {
        outcome: ToolOutcome::Done(text),
        changes,
    }
}

/// `edit` accepts the same patch shapes as `apply_patch`, plus a single search/replace pair.
pub(in crate::native) fn plan_edit(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> Result<ApprovalPreview, ToolError> {
    if args.get("patch").is_some()
        || args.get("diff").is_some()
        || args.get("edits").is_some()
        || args.get("blocks").is_some()
    {
        if args.get("blocks").and_then(Value::as_array).is_some() && args.get("path").is_none() {
            return Err("edit with `blocks` requires a `path`".into());
        }
        return patch_preview(root, args, allow_outside);
    }
    let Some(path) = pick_str(args, &["path", "file"]).filter(|p| !p.trim().is_empty()) else {
        return Err("edit requires `path`, `patch`, or `edits`".into());
    };
    if let Some(blocks) = args.get("blocks").and_then(Value::as_array) {
        let mut wrapped = serde_json::Map::new();
        wrapped.insert("path".into(), Value::String(path.to_owned()));
        wrapped.insert("blocks".into(), Value::Array(blocks.clone()));
        return patch_preview(root, &Value::Object(wrapped), allow_outside);
    }
    let Some(old) = pick_str(args, &["old_text", "search", "old_string", "find", "old"]) else {
        return Err("edit with `path` requires `old_text`/`search`/`old_string`".into());
    };
    let Some(new) = pick_str(
        args,
        &["new_text", "replace", "new_string", "replacement", "new"],
    ) else {
        return Err("edit with `path` requires `new_text`/`replace`/`new_string`".into());
    };
    if old.is_empty() {
        return Err("edit search text must not be empty".into());
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let payload = serde_json::json!({
        "path": path,
        "old_text": old,
        "new_text": new,
        "replace_all": replace_all,
    });
    patch_preview(root, &payload, allow_outside)
}

pub(in crate::native) fn apply_edit(
    root: &Path,
    args: &Value,
    allow_outside: bool,
    selection: Option<&[String]>,
) -> PatchResult {
    if args.get("patch").is_some() || args.get("diff").is_some() || args.get("edits").is_some() {
        return apply_patch(root, args, allow_outside, selection);
    }
    if let Some(path) = pick_str(args, &["path", "file"]) {
        if let Some(blocks) = args.get("blocks").and_then(Value::as_array) {
            let payload = serde_json::json!({"path": path, "blocks": blocks});
            return apply_patch(root, &payload, allow_outside, selection);
        }
        let old = pick_str(args, &["old_text", "search", "old_string", "find", "old"]);
        let new = pick_str(
            args,
            &["new_text", "replace", "new_string", "replacement", "new"],
        );
        if let (Some(old), Some(new)) = (old, new) {
            let replace_all = args
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let payload = serde_json::json!({
                "path": path,
                "old_text": old,
                "new_text": new,
                "replace_all": replace_all,
            });
            return apply_patch(root, &payload, allow_outside, selection);
        }
    }
    PatchResult {
        outcome: ToolOutcome::Error(
            "edit requires `path` with `old_text`/`new_text`, `blocks`, or `patch`".to_owned(),
        ),
        changes: Vec::new(),
    }
}
