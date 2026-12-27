//! Parsing `git diff` output into hunks and numbered lines. Runs on the worker thread that read
//! the diff, so a very large diff never costs the UI thread more than building the visible rows.

use super::{DiffHunk, DiffLine, LineKind, MAX_DIFF_BYTES};

/// A parsed diff of one file.
#[derive(Debug, Default)]
pub(crate) struct ParsedDiff {
    pub(crate) raw: String,
    pub(crate) header: String,
    pub(crate) summary: Vec<String>,
    pub(crate) lines: Vec<DiffLine>,
    pub(crate) hunks: Vec<DiffHunk>,
    pub(crate) binary: bool,
    pub(crate) truncated: bool,
    /// Sections of a combined diff; empty for a single file.
    pub(crate) files: Vec<super::DiffFile>,
    /// Who wrote each changed line, by line index; empty when nothing is known.
    pub(crate) authors: std::collections::HashMap<usize, crate::authorship::LineAuthor>,
}

/// `@@ -a[,b] +c[,d] @@` start numbers of both sides.
fn hunk_starts(header: &str) -> Option<(u32, u32)> {
    let body = header.strip_prefix("@@ ")?;
    let mut parts = body.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let start = |range: &str| range.split(',').next().and_then(|n| n.parse::<u32>().ok());
    Some((start(old)?, start(new)?))
}

/// Parse the output of `git diff` for a single file.
pub(crate) fn parse_diff(mut raw: String) -> ParsedDiff {
    let mut truncated = false;
    if raw.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while !raw.is_char_boundary(cut) {
            cut -= 1;
        }
        // Keep whole lines.
        if let Some(newline) = raw[..cut].rfind('\n') {
            cut = newline + 1;
        }
        raw.truncate(cut);
        truncated = true;
    }
    let mut parsed = ParsedDiff {
        truncated,
        ..ParsedDiff::default()
    };
    let mut offset = 0usize;
    let mut header_end = None;
    let (mut old_no, mut new_no) = (0u32, 0u32);
    for line in raw.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let text = line.strip_suffix('\n').unwrap_or(line);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.starts_with("@@") {
            if let Some(last) = parsed.hunks.last_mut() {
                last.raw.end = start;
            }
            header_end.get_or_insert(start);
            let (o, n) = hunk_starts(text).unwrap_or((1, 1));
            (old_no, new_no) = (o, n);
            parsed.hunks.push(DiffHunk {
                header: text.to_owned(),
                first: parsed.lines.len(),
                len: 0,
                raw: start..raw.len(),
                added: 0,
                removed: 0,
            });
            continue;
        }
        let Some(hunk) = parsed.hunks.last_mut() else {
            note_header_line(&mut parsed, text);
            continue;
        };
        let (kind, body) = match text.as_bytes().first() {
            Some(b'+') => (LineKind::Added, &text[1..]),
            Some(b'-') => (LineKind::Removed, &text[1..]),
            Some(b'\\') => (LineKind::Meta, text),
            Some(b' ') => (LineKind::Context, &text[1..]),
            None => (LineKind::Context, ""),
            // A new file section of a multi-file diff: not part of this file's hunks.
            Some(_) => continue,
        };
        let (old, new) = match kind {
            LineKind::Added => {
                hunk.added += 1;
                new_no += 1;
                (None, Some(new_no - 1))
            }
            LineKind::Removed => {
                hunk.removed += 1;
                old_no += 1;
                (Some(old_no - 1), None)
            }
            LineKind::Context => {
                old_no += 1;
                new_no += 1;
                (Some(old_no - 1), Some(new_no - 1))
            }
            LineKind::Meta => (None, None),
        };
        hunk.len += 1;
        parsed.lines.push(DiffLine {
            kind,
            old,
            new,
            text: body.to_owned(),
        });
    }
    let end = header_end.unwrap_or(raw.len());
    parsed.header = raw[..end].to_owned();
    parsed.raw = raw;
    parsed
}

fn note_header_line(parsed: &mut ParsedDiff, text: &str) {
    if text.starts_with("Binary files") || text.starts_with("GIT binary patch") {
        parsed.binary = true;
    } else if text.starts_with("new file mode") {
        parsed.summary.push("New file".to_owned());
    } else if text.starts_with("deleted file mode") {
        parsed
            .summary
            .push(crate::i18n::tr("korean.msg.deleted_file"));
    } else if let Some(from) = text.strip_prefix("rename from ") {
        parsed.summary.push(crate::i18n::tr_with(
            "korean.msg.renamed_from",
            &[("from", &from)],
        ));
    } else if let Some(from) = text.strip_prefix("copy from ") {
        parsed.summary.push(crate::i18n::tr_with(
            "korean.msg.copied_from",
            &[("from", &from)],
        ));
    } else if text.starts_with("old mode") || text.starts_with("new mode") {
        parsed.summary.push(text.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "diff --git a/f.rs b/f.rs\nindex 111..222 100644\n--- a/f.rs\n+++ b/f.rs\n@@ -1,4 +1,5 @@ fn a()\n keep\n-old one\n-old two\n+new one\n+new two\n+new three\n tail\n@@ -20,2 +21,2 @@ fn b()\n ctx\n-gone\n+here\n\\ No newline at end of file\n";

    #[test]
    fn numbers_lines_on_both_sides() {
        let diff = parse_diff(FIXTURE.to_owned());
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.lines[0].old, Some(1));
        assert_eq!(diff.lines[0].new, Some(1));
        // `-old one` is old line 2 and has no new number.
        assert_eq!((diff.lines[1].old, diff.lines[1].new), (Some(2), None));
        // `+new one` is new line 2.
        assert_eq!((diff.lines[3].old, diff.lines[3].new), (None, Some(2)));
        assert_eq!((diff.hunks[0].added, diff.hunks[0].removed), (3, 2));
        // The second hunk restarts at its own numbers.
        let second = &diff.lines[diff.hunks[1].first];
        assert_eq!((second.old, second.new), (Some(20), Some(21)));
        assert_eq!(diff.lines.last().map(|l| l.kind), Some(LineKind::Meta));
    }

    #[test]
    fn hunk_ranges_slice_back_to_the_patch_text() {
        let diff = parse_diff(FIXTURE.to_owned());
        assert!(diff.header.ends_with("+++ b/f.rs\n"));
        let first = &diff.raw[diff.hunks[0].raw.clone()];
        assert!(first.starts_with("@@ -1,4 +1,5 @@"));
        assert!(first.ends_with(" tail\n"));
        let second = &diff.raw[diff.hunks[1].raw.clone()];
        assert!(second.starts_with("@@ -20,2 +21,2 @@"));
    }

    #[test]
    fn binary_and_rename_headers_become_facts() {
        let binary = parse_diff(
            "diff --git a/x.png b/x.png\nBinary files a/x.png and b/x.png differ\n".to_owned(),
        );
        assert!(binary.binary && binary.hunks.is_empty());
        let renamed = parse_diff(
            "diff --git a/a b/b\nsimilarity index 90%\nrename from a\nrename to b\n".to_owned(),
        );
        assert_eq!(renamed.summary, vec!["Renamed from a".to_owned()]);
    }
}
