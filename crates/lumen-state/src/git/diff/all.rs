//! The combined diff of every changed file: one read, split into per-file sections and merged
//! into the rows of one [`super::DiffView`].

use std::path::Path;
use std::time::Duration;

use super::{DiffSource, MAX_DIFF_BYTES, ParsedDiff, parse_diff};
use crate::git::GitError;

/// Untracked files read at most.
const MAX_UNTRACKED: usize = 100;

/// One file of a combined diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    /// The hunks of this file in [`super::DiffView::hunks`].
    pub first_hunk: usize,
    pub hunk_count: usize,
    pub untracked: bool,
    pub binary: bool,
}

fn section_path(section: &str) -> String {
    let first = section.lines().next().unwrap_or("");
    let named = section
        .lines()
        .take_while(|l| !l.starts_with("@@"))
        .find_map(|l| {
            l.strip_prefix("+++ b/")
                .or_else(|| l.strip_prefix("rename to "))
        });
    named
        .or_else(|| first.rfind(" b/").map(|at| &first[at + 3..]))
        .unwrap_or(first)
        .trim_end_matches(['\t', '\r'])
        .to_owned()
}

/// Byte offsets where each file's section starts.
fn section_starts(raw: &str) -> Vec<usize> {
    let mut at = 0;
    let mut out = Vec::new();
    for line in raw.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            out.push(at);
        }
        at += line.len();
    }
    out
}

/// Append every file of `raw` to `into`.
fn merge(into: &mut ParsedDiff, raw: &str, untracked: bool) {
    let starts = section_starts(raw);
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(raw.len());
        let section = &raw[*start..end];
        if into.raw.len() + section.len() > MAX_DIFF_BYTES {
            into.truncated = true;
            return;
        }
        let part = parse_diff(section.to_owned());
        let (base_line, base_raw) = (into.lines.len(), into.raw.len());
        into.files.push(DiffFile {
            path: section_path(section),
            first_hunk: into.hunks.len(),
            hunk_count: part.hunks.len(),
            untracked,
            binary: part.binary,
        });
        into.hunks.extend(part.hunks.into_iter().map(|mut hunk| {
            hunk.first += base_line;
            hunk.raw = hunk.raw.start + base_raw..hunk.raw.end + base_raw;
            hunk
        }));
        into.lines.extend(part.lines);
        into.raw.push_str(section);
    }
}

/// Read the combined diff of `scope`; `Unstaged` means everything not committed yet.
pub(super) fn read_all(
    root: &Path,
    scope: &DiffSource,
    ignore_ws: bool,
    timeout: Duration,
) -> Result<ParsedDiff, GitError> {
    let mut args: Vec<String> = ["-c", "core.quotepath=false"].map(str::to_owned).to_vec();
    match scope {
        DiffSource::Commit(id) => {
            args.extend(
                [
                    "diff-tree",
                    "-p",
                    "--no-commit-id",
                    "--root",
                    "-M",
                    "-m",
                    "--first-parent",
                ]
                .map(str::to_owned),
            );
            args.push(id.clone());
        }
        DiffSource::Staged => args.extend(["diff", "--cached", "-M"].map(str::to_owned)),
        DiffSource::Branch(base) => {
            args.extend(["diff".to_owned(), "-M".to_owned(), format!("{base}...HEAD")]);
        }
        DiffSource::Range { from, to } => {
            args.extend(["diff", "-M"].map(str::to_owned));
            args.extend([from.clone(), to.clone()]);
        }
        _ => args.extend(["diff", "-M", "HEAD"].map(str::to_owned)),
    }
    args.extend(["--no-color", "--no-ext-diff", "-U3"].map(str::to_owned));
    if ignore_ws {
        args.push("-w".to_owned());
    }
    args.push("--".to_owned());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut parsed = ParsedDiff::default();
    merge(
        &mut parsed,
        &crate::git::scm::git_text(root, &refs, timeout)?,
        false,
    );
    if *scope == DiffSource::Unstaged {
        let listed = crate::git::scm::git_text(
            root,
            &["ls-files", "--others", "--exclude-standard", "-z"],
            timeout,
        )?;
        let mut paths = listed.split('\0').filter(|p| !p.is_empty());
        for path in paths.by_ref().take(MAX_UNTRACKED) {
            let raw = super::actions::read_diff(
                root,
                &DiffSource::Untracked,
                path,
                None,
                false,
                false,
                timeout,
            )?;
            merge(&mut parsed, &raw, true);
        }
        parsed.truncated |= paths.next().is_some();
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_keep_their_paths_and_hunk_ranges() {
        let raw = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/i.png b/i.png\nBinary files a/i.png and b/i.png differ\ndiff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-p\n+q\n";
        let mut parsed = ParsedDiff::default();
        merge(&mut parsed, raw, false);
        let paths: Vec<&str> = parsed.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.rs", "i.png", "b"]);
        assert!(parsed.files[1].binary);
        assert_eq!(parsed.files[2].first_hunk, 1);
        assert_eq!(parsed.hunks[1].first, 2);
        assert_eq!(parsed.lines.len(), 4);
    }
}
