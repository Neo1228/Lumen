use super::*;

/// What the swap guard knows a worker's request of the orchestration page by.
#[must_use]
pub fn permission_subject(run: &str, request: &str) -> u64 {
    approval_text_key(&format!("{run}/{request}"))
}

/// What a card draws of a request's words: all of them, up to [`APPROVAL_DETAIL_BYTES`].
#[must_use]
pub fn approval_shown_text(text: &str) -> &str {
    &text[..text.floor_char_boundary(APPROVAL_DETAIL_BYTES.min(text.len()))]
}

/// Why no card can show all of the request words `detail`, as the id of the reason.
pub(super) fn text_unshowable(detail: &str) -> Option<&'static str> {
    if detail.len() > APPROVAL_DETAIL_BYTES {
        Some("surfaces.approval.too_long")
    } else if CUT_MARKS.iter().any(|mark| detail.ends_with(mark)) {
        Some("surfaces.approval.cut_short")
    } else {
        None
    }
}

/// Most bytes of request words and diffs in one reply to a script.
pub(super) const SCRIPT_REPLY_BYTES: usize = 2 * 1024 * 1024;

/// What names everything `item` asks to have allowed.
pub(super) fn request_digest(item: &PendingApproval) -> String {
    let diff = item.diff().map(approval_preview_text).unwrap_or_default();
    format!(
        "{:016x}",
        approval_text_key(&format!("{}\n{diff}", item.detail))
    )
}

/// The key of a request's words: the same text read once on any surface counts for all.
#[must_use]
pub fn approval_text_key(text: &str) -> u64 {
    lumen_core::textutil::fnv1a64(text.as_bytes())
}

/// `text` as rows of at most `cells` columns, hidden characters shown, each with the character
/// offset it starts at. Nothing is dropped, and a wide character takes two columns, so no row
/// runs past its card.
#[must_use]
pub fn approval_rows(text: &str, cells: usize) -> Vec<(usize, String)> {
    let cells = cells.max(8);
    let shown = lumen_core::visible::reveal(text).replace('\t', "    ");
    let shown = shown.strip_suffix('\n').unwrap_or(&shown);
    let mut rows = Vec::new();
    let mut offset = 0;
    for line in shown.split('\n') {
        let chars: Vec<char> = line.trim_end_matches('\r').chars().collect();
        let mut start = 0;
        loop {
            let mut used = 0;
            let mut end = start;
            while end < chars.len() {
                used += if chars[end].is_ascii() { 1 } else { 2 };
                if used > cells {
                    break;
                }
                end += 1;
            }
            if end < chars.len() {
                // Prefer to break after a space or a separator in the last third of the row.
                let earliest = start + (end - start) * 2 / 3;
                if let Some(at) = (earliest..end).rev().find(|&at| {
                    chars[at].is_whitespace() || matches!(chars[at], ',' | ')' | '}' | ';' | ']')
                }) {
                    end = at + 1;
                }
            }
            rows.push((offset + start, chars[start..end].iter().collect()));
            start = end;
            if start >= chars.len() {
                break;
            }
        }
        offset += line.chars().count() + 1;
    }
    rows
}

/// Whether `text` is too long to count as seen at a glance.
#[must_use]
pub fn approval_text_is_long(text: &str) -> bool {
    approval_rows(text, NARROW_CELLS).len() > ROWS_AT_A_GLANCE
}

/// A file edit's whole preview as diff text.
#[must_use]
pub fn approval_preview_text(preview: &ApprovalPreview) -> String {
    let mut out = String::new();
    for file in &preview.files {
        let kind = match file.kind {
            ChangeKind::Added => '+',
            ChangeKind::Modified => '~',
            ChangeKind::Deleted => '-',
        };
        let _ = writeln!(out, "{kind} {}", approval_file_name(file));
        for row in approval_unseen_rows(file) {
            let _ = writeln!(out, "# {row}");
        }
        for hunk in &file.hunks {
            let _ = writeln!(
                out,
                "@@ -{},{} +{},{} @@",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
            );
            for line in &hunk.lines {
                out.push(match line.kind {
                    ChangeKindLine::Context => ' ',
                    ChangeKindLine::Added => '+',
                    ChangeKindLine::Removed => '-',
                });
                out.push_str(line.text.trim_end_matches(['\n', '\r']));
                out.push('\n');
            }
        }
    }
    out.pop();
    out
}

/// `preview` as unified diff text of at most about `limit` bytes, and whether anything of the
/// change is missing from it.
pub(crate) fn diff_text(preview: &ApprovalPreview, limit: usize) -> Option<(String, bool)> {
    let mut out = String::new();
    let mut cut = preview.truncated;
    'files: for file in &preview.files {
        let unseen = approval_unseen_rows(file);
        if !unseen.is_empty() {
            let _ = writeln!(out, "# {}", approval_file_name(file));
            for row in unseen {
                let _ = writeln!(out, "# {row}");
            }
        }
        for hunk in &file.hunks {
            // The file name sits on the hunk line, so several files stay apart.
            let header = format!(
                "@@ -{},{} +{},{} @@ {}\n",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count, file.path
            );
            out.push_str(&header);
            for line in &hunk.lines {
                if out.len() + line.text.len() > limit {
                    cut = true;
                    break 'files;
                }
                out.push(match line.kind {
                    ChangeKindLine::Context => ' ',
                    ChangeKindLine::Added => '+',
                    ChangeKindLine::Removed => '-',
                });
                out.push_str(line.text.trim_end_matches(['\n', '\r']));
                out.push('\n');
            }
        }
    }
    (!out.is_empty()).then_some((out, cut))
}

/// What a card calls `file`: its path, or words for a change no one named a file for.
#[must_use]
pub fn approval_file_name(file: &PreviewFile) -> String {
    if file.path.is_empty() {
        tr("surfaces.approval.unseen_unreported_name")
    } else {
        file.path.clone()
    }
}

/// `bytes` as a short size.
pub(super) fn size_text(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "one decimal of a size")]
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", value / 1024.0)
    } else {
        format!("{:.1} MB", value / 1024.0 / 1024.0)
    }
}

/// What a card and a terminal say of a file whose content is not all drawn: why, its type, and
/// the size and SHA-256 of what is there now and of what would be written. Empty for a file that
/// is shown whole.
#[must_use]
pub fn approval_unseen_rows(file: &PreviewFile) -> Vec<String> {
    let Some(unseen) = &file.unseen else {
        return Vec::new();
    };
    let why = match unseen.why {
        UnseenWhy::Binary => "surfaces.approval.unseen_binary",
        UnseenWhy::TooLarge => "surfaces.approval.unseen_too_large",
        UnseenWhy::Unreadable => "surfaces.approval.unseen_unreadable",
        // Nothing else is known of it.
        UnseenWhy::NotSent => return vec![tr("surfaces.approval.unseen_not_sent")],
    };
    let mut rows = vec![tr(why)];
    if !unseen.media.is_empty() {
        rows.push(tr_args(
            "surfaces.approval.unseen_type",
            &[("media", Arg::Str(&unseen.media))],
        ));
    }
    let side = |id: &'static str, side: &UnseenSide| {
        let hash = if side.sha256.is_empty() {
            tr("surfaces.approval.unseen_no_hash")
        } else {
            side.sha256.clone()
        };
        tr_args(
            id,
            &[
                ("size", Arg::Str(&size_text(side.size))),
                ("hash", Arg::Str(&hash)),
            ],
        )
    };
    if let Some(before) = &unseen.before {
        rows.push(side("surfaces.approval.unseen_before", before));
    }
    match &unseen.after {
        Some(after) => rows.push(side("surfaces.approval.unseen_after", after)),
        None if file.kind != ChangeKind::Deleted => {
            rows.push(tr("surfaces.approval.unseen_new_unknown"));
        }
        None => {}
    }
    rows
}

/// Whether a card folds part of `preview` away, whatever its width.
pub(super) fn preview_is_long(preview: &ApprovalPreview) -> bool {
    let lines: usize = preview
        .files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum();
    lines > APPROVAL_PREVIEW_LINES || preview.files.len() > APPROVAL_PREVIEW_FILES
}
