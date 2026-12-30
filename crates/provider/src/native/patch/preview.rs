use super::*;

pub(super) fn join_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    out
}

pub(super) type LcsOp = (u8, Option<usize>, Option<usize>);

/// The line operations that turn `old` into `new`. Files too long to compare whole are compared
/// between their first and last differing lines, so a small edit of a long file stays small.
pub(super) fn lcs_ops(old: &[String], new: &[String]) -> Vec<LcsOp> {
    let cells = |a: usize, b: usize| (a + 1).saturating_mul(b + 1);
    if cells(old.len(), new.len()) <= LCS_CELL_LIMIT {
        return lcs_table_ops(old, new);
    }
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_mid, new_mid) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let middle = if cells(old_mid.len(), new_mid.len()) <= LCS_CELL_LIMIT {
        lcs_table_ops(old_mid, new_mid)
    } else {
        (0..old_mid.len())
            .map(|i| (1, Some(i), None))
            .chain((0..new_mid.len()).map(|j| (2, None, Some(j))))
            .collect()
    };
    let shifted = |index: Option<usize>| index.map(|index| index + head);
    let mut ops: Vec<LcsOp> = (0..head).map(|i| (0, Some(i), Some(i))).collect();
    ops.extend(
        middle
            .into_iter()
            .map(|(kind, i, j)| (kind, shifted(i), shifted(j))),
    );
    ops.extend((0..tail).map(|k| (0, Some(old.len() - tail + k), Some(new.len() - tail + k))));
    ops
}

pub(super) fn lcs_table_ops(old: &[String], new: &[String]) -> Vec<LcsOp> {
    let cells = (old.len() + 1) * (new.len() + 1);
    let mut table = vec![0u32; cells];
    let width = new.len() + 1;
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let idx = i * width + j;
            table[idx] = if old[i] == new[j] {
                table[(i + 1) * width + (j + 1)].saturating_add(1)
            } else {
                table[(i + 1) * width + j].max(table[i * width + (j + 1)])
            };
        }
    }
    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            ops.push((0u8, Some(i), Some(j)));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + (j + 1)] {
            ops.push((1u8, Some(i), None));
            i += 1;
        } else {
            ops.push((2u8, None, Some(j)));
            j += 1;
        }
    }
    while i < old.len() {
        ops.push((1u8, Some(i), None));
        i += 1;
    }
    while j < new.len() {
        ops.push((2u8, None, Some(j)));
        j += 1;
    }
    ops
}

pub(super) fn build_hunk(
    id: &str,
    ops: &[(u8, Option<usize>, Option<usize>)],
    old: &[String],
    new: &[String],
) -> PreviewHunk {
    let old_start = ops
        .iter()
        .find_map(|(_, o, _)| *o)
        .map(|o| o as u32 + 1)
        .unwrap_or(1);
    let new_start = ops
        .iter()
        .find_map(|(_, _, n)| *n)
        .map(|n| n as u32 + 1)
        .unwrap_or(1);
    let old_count = ops.iter().filter(|(_, o, _)| o.is_some()).count() as u32;
    let new_count = ops.iter().filter(|(_, _, n)| n.is_some()).count() as u32;
    let mut lines = Vec::with_capacity(ops.len());
    for (kind, oi, ni) in ops {
        let (kind, text) = match kind {
            0 => (
                ChangeKindLine::Context,
                old.get(oi.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
            1 => (
                ChangeKindLine::Removed,
                old.get(oi.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
            _ => (
                ChangeKindLine::Added,
                new.get(ni.unwrap_or(0)).cloned().unwrap_or_default(),
            ),
        };
        lines.push(PreviewLine {
            kind,
            old: oi.map(|i| i as u32 + 1),
            new: ni.map(|i| i as u32 + 1),
            text,
        });
    }
    PreviewHunk {
        id: id.to_owned(),
        header: format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@"),
        old_start,
        old_count,
        new_start,
        new_count,
        lines,
    }
}

/// The line diff of one file's text before and after (`None` = the file does not exist), as the
/// hunks an approval card shows. Long diffs are cut and flagged `truncated`.
#[must_use]
pub fn text_diff_preview(path: &str, before: Option<&str>, after: Option<&str>) -> ApprovalPreview {
    single_file_preview(path, before, after, Encoding::Utf8)
}

pub(crate) fn single_file_preview(
    path: &str,
    before: Option<&str>,
    after: Option<&str>,
    encoding: Encoding,
) -> ApprovalPreview {
    let kind = match (before.is_some(), after.is_some()) {
        (false, true) => ChangeKind::Added,
        (true, false) => ChangeKind::Deleted,
        _ => ChangeKind::Modified,
    };
    let before_bytes = before.map(|text| text_encoding::encode(text, encoding));
    let mut file = build_preview_file(0, path, kind, before, after, &before_bytes);
    let total_lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    let mut truncated = false;
    if total_lines > PREVIEW_MAX_LINES {
        let mut kept = 0usize;
        file.hunks.retain(|hunk| {
            let keep = kept + hunk.lines.len() <= PREVIEW_MAX_LINES;
            if keep {
                kept += hunk.lines.len();
            }
            keep
        });
        if file.hunks.is_empty() {
            let mut first = build_preview_file(0, path, kind, before, after, &before_bytes);
            if let Some(hunk) = first.hunks.first_mut() {
                hunk.lines.truncate(PREVIEW_MAX_LINES);
            }
            first.hunks.truncate(1);
            file = first;
        }
        truncated = true;
    }
    let full = if truncated {
        full_diff(vec![Side {
            path: path.to_owned(),
            kind,
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
            before_bytes,
            unseen: None,
        }])
    } else {
        FullDiff::default()
    };
    ApprovalPreview {
        files: vec![file],
        truncated,
        full,
    }
}

/// One file of a change, as [`build_preview_file`] reads it.
pub(crate) struct Side {
    pub(super) path: String,
    pub(super) kind: ChangeKind,
    pub(super) before: Option<String>,
    pub(super) after: Option<String>,
    pub(super) before_bytes: Option<Vec<u8>>,
    pub(super) unseen: Option<Box<Unseen>>,
}

impl Side {
    /// The change of `path` from `before` to `after`. What is text is diffed; what cannot be
    /// drawn is described instead.
    pub(crate) fn of(path: &str, before: Content, after: Content) -> Self {
        let kind = match (&before, &after) {
            (Content::Absent, Content::Absent) => ChangeKind::Modified,
            (Content::Absent, _) => ChangeKind::Added,
            (_, Content::Absent) => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        // The new content's reason is the one that matters when both sides have one.
        let opaque = [&after, &before].into_iter().find_map(|side| match side {
            Content::Opaque { why, media, .. } => Some((*why, *media)),
            _ => None,
        });
        let unseen = opaque.map(|(why, media)| {
            Box::new(Unseen {
                why,
                media: media.to_owned(),
                before: before.facts(),
                after: after.facts(),
            })
        });
        let owned = |side: Content| match side {
            Content::Text(text) | Content::Encoded(text, _) => Some(text),
            _ => None,
        };
        let encoding = before.encoding();
        let (before, after) = (owned(before), owned(after));
        Self {
            path: path.to_owned(),
            kind,
            before_bytes: before
                .as_ref()
                .map(|text| text_encoding::encode(text, encoding)),
            before,
            after,
            unseen,
        }
    }

    /// An edit of which only the replaced fragment is known: the fragment's diff, under the
    /// description of the file it goes into when that file cannot be drawn.
    pub(crate) fn fragment(path: &str, old: &str, new: &str, base: &Content) -> Self {
        let mut side = Self::of(
            path,
            Content::Text(old.to_owned()),
            Content::Text(new.to_owned()),
        );
        side.kind = ChangeKind::Modified;
        if let Content::Opaque { why, media, facts } = base {
            side.unseen = Some(Box::new(Unseen {
                why: *why,
                media: (*media).to_owned(),
                before: facts.clone(),
                after: None,
            }));
        }
        side
    }

    pub(super) fn file(&self, index: usize) -> PreviewFile {
        let mut file = build_preview_file(
            index,
            &self.path,
            self.kind,
            self.before.as_deref(),
            self.after.as_deref(),
            &self.before_bytes,
        );
        // A side that is not drawn would read as an empty one: no hunk stands for it.
        if self.unseen.is_some() && self.before.is_none() && self.after.is_none() {
            file.hunks.clear();
        }
        file.unseen.clone_from(&self.unseen);
        file
    }
}

/// Every file and hunk of `sides`, built on first use. A file keeps its place, so hunk ids are
/// the ones the cut preview used.
pub(super) fn full_diff(sides: Vec<Side>) -> FullDiff {
    FullDiff::new(move || {
        Some(ApprovalPreview {
            files: sides
                .iter()
                .enumerate()
                .map(|(index, side)| side.file(index))
                .collect(),
            truncated: false,
            full: FullDiff::default(),
        })
    })
}

/// [`sides_preview`] of text files, one `(path, before, after)` each (`None` = absent).
#[cfg(test)]
pub(crate) fn multi_file_preview(
    files: &[(String, Option<String>, Option<String>)],
) -> ApprovalPreview {
    let side = |text: &Option<String>| text.clone().map_or(Content::Absent, Content::Text);
    sides_preview(
        files
            .iter()
            .map(|(path, before, after)| Side::of(path, side(before), side(after)))
            .collect(),
    )
}

/// The preview of several files at once. Hunk ids are `f<file>.h<n>`, so a decision can pick
/// hunks across files.
#[must_use]
pub(crate) fn sides_preview(sides: Vec<Side>) -> ApprovalPreview {
    let mut out = Vec::new();
    let mut truncated = sides.len() > PREVIEW_MAX_FILES;
    for (index, side) in sides.iter().take(PREVIEW_MAX_FILES).enumerate() {
        let file = side.file(index);
        let lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
        truncated |= lines > PREVIEW_MAX_LINES;
        out.push(file);
    }
    let full = if truncated {
        full_diff(sides)
    } else {
        FullDiff::default()
    };
    ApprovalPreview {
        files: out,
        truncated,
        full,
    }
}

pub(in crate::native) fn build_preview_file(
    file_index: usize,
    path: &str,
    kind: ChangeKind,
    before: Option<&str>,
    after: Option<&str>,
    before_bytes: &Option<Vec<u8>>,
) -> PreviewFile {
    let old_text = before.unwrap_or("");
    let new_text = after.unwrap_or("");
    let old: Vec<String> = old_text.lines().map(|l| strip_cr(l).to_owned()).collect();
    let new: Vec<String> = new_text.lines().map(|l| strip_cr(l).to_owned()).collect();
    let mut hunks = Vec::new();
    let ops = lcs_ops(&old, &new);
    let mut index = 0usize;
    while index < ops.len() {
        if ops[index].0 == 0 {
            index += 1;
            continue;
        }
        let mut start = index.saturating_sub(PREVIEW_CONTEXT);
        let mut end = index + 1;
        while end < ops.len() {
            if ops[end].0 != 0 {
                end += 1;
                continue;
            }
            let next_change = (end..ops.len()).find(|i| ops[*i].0 != 0);
            match next_change {
                Some(next) if next <= end + PREVIEW_CONTEXT * 2 => {
                    end = next + 1;
                }
                _ => break,
            }
        }
        end = (end + PREVIEW_CONTEXT).min(ops.len());
        if start > 0 {
            start = start.min(index);
        }
        let slice = &ops[start..end];
        let id = format!("f{file_index}.h{}", hunks.len());
        hunks.push(build_hunk(&id, slice, &old, &new));
        index = end;
    }
    // A create/delete with no context stays one hunk; a pure add/delete file always has a hunk.
    if hunks.is_empty() && (kind == ChangeKind::Added || kind == ChangeKind::Deleted) {
        hunks.push(PreviewHunk {
            id: format!("f{file_index}.h0"),
            header: format!("@@ -1,{} +1,{} @@", old.len(), new.len()),
            old_start: 1,
            old_count: old.len() as u32,
            new_start: 1,
            new_count: new.len() as u32,
            lines: Vec::new(),
        });
    }
    let added = hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == ChangeKindLine::Added)
        .count() as u32;
    let removed = hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == ChangeKindLine::Removed)
        .count() as u32;
    PreviewFile {
        path: path.to_owned(),
        kind,
        base_hash: before_bytes.as_deref().map(content_hash),
        added,
        removed,
        hunks,
        unseen: None,
    }
}

pub(super) fn apply_selected_preview(
    planned: &PlannedFile,
    preview: Option<&PreviewFile>,
    selected: &[String],
) -> Result<Option<Option<String>>, ToolError> {
    let Some(preview) = preview else {
        return Err("apply_patch: this file has no preview hunks to select".into());
    };
    let selected_ids: Vec<&str> = preview
        .hunks
        .iter()
        .filter(|hunk| selected.iter().any(|id| id == &hunk.id))
        .map(|hunk| hunk.id.as_str())
        .collect();
    if selected_ids.is_empty() {
        return Ok(Some(planned.state.original.clone()));
    }
    let path = &planned.state.requested;
    match preview.kind {
        ChangeKind::Added => {
            let after = planned.after.as_deref().unwrap_or_default();
            let mut lines: Vec<String> = Vec::new();
            for hunk in &preview.hunks {
                if !selected_ids.contains(&hunk.id.as_str()) {
                    continue;
                }
                for line in &hunk.lines {
                    if line.kind != ChangeKindLine::Removed {
                        lines.push(line.text.clone());
                    }
                }
            }
            let content =
                keeping_eol(after, |after| Ok(join_lines(&lines, after.ends_with('\n'))))?;
            Ok(Some(Some(content)))
        }
        ChangeKind::Deleted => {
            let all_selected = preview
                .hunks
                .iter()
                .all(|hunk| selected_ids.contains(&hunk.id.as_str()));
            if !all_selected {
                return Err(format!(
                    "apply_patch {path}: deleting a file requires approving every hunk of the file"
                )
                .into());
            }
            Ok(Some(None))
        }
        ChangeKind::Modified => {
            let Some(original) = planned.state.original.as_deref() else {
                return Err(format!("apply_patch {path}: original file content is missing").into());
            };
            let hunks: Vec<UnifiedHunk> = preview
                .hunks
                .iter()
                .filter(|hunk| selected_ids.contains(&hunk.id.as_str()))
                .map(|hunk| UnifiedHunk {
                    old_start: hunk.old_start,
                    header: hunk.header.clone(),
                    lines: hunk.lines.clone(),
                })
                .collect();
            let updated = apply_unified_hunks(original, &hunks, path)?;
            Ok(Some(Some(updated)))
        }
    }
}
