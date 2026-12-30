//! Attaching authors to the changed lines of a parsed diff. Runs on the worker thread that read
//! the diff and writes nothing.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{
    LineAuthor, MAX_FILE_BYTES, Record, Tracker, canonical, line_hash, line_hashes, locate,
    matched_pairs,
};
use crate::diff::{DiffLine, DiffSource, LineKind, ParsedDiff};
use crate::scm::git_text;

/// How the new side of a diff may be matched to what was observed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    /// Recent content (working tree, index): line alignment with the last observed content.
    Aligned,
    /// Historical content: only content observed exactly, or nothing.
    Exact,
}

struct Reader {
    /// The workspace the records are keyed by.
    workspace: PathBuf,
    dir: PathBuf,
    vanished: OnceCell<Vec<Record>>,
}

impl Reader {
    /// The record of `rel`, else of the path git says it was renamed from, else of a vanished file
    /// with exactly this content (a move nobody announced).
    fn record(&self, rel: &str, old_rel: Option<&str>, content: &[u64]) -> Option<Record> {
        for path in std::iter::once(rel).chain(old_rel) {
            if let Some(record) = Tracker::read(&Tracker::record_path(&self.dir, path))
                .filter(|record| record.path == path)
            {
                return Some(record);
            }
        }
        if content.is_empty() {
            return None;
        }
        self.vanished
            .get_or_init(|| Tracker::vanished(&self.workspace, &self.dir))
            .iter()
            .find(|record| record.versions.iter().any(|v| v.lines == content))
            .cloned()
    }

    fn worktree(&self, rel: &str) -> Option<Vec<u8>> {
        let path = self.workspace.join(rel);
        match fs::metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES as u64 => {
                fs::read(path).ok()
            }
            Ok(_) => None,
            // Deleted: the new side is empty.
            Err(_) => Some(Vec::new()),
        }
    }
}

/// The authors of `content` as far as `record` knows them.
fn authors_of(record: &Record, content: &[u64], matching: Matching) -> Vec<LineAuthor> {
    if let Some(version) = record.versions.iter().rev().find(|v| v.lines == content) {
        return version.authors.clone();
    }
    let mut authors = vec![LineAuthor::Unknown; content.len()];
    if matching == Matching::Aligned {
        let current = record.current();
        for (old, new) in matched_pairs(&current.lines, content).0 {
            authors[new] = current.authors[old];
        }
    }
    authors
}

/// Who removed the removed lines of one file. A line is attributed only when every recorded
/// removal of the same text agrees and there are at least as many as the diff removes.
fn removers(
    record: &Record,
    lines: &[DiffLine],
    removed: &[usize],
    worktree: Option<&[u64]>,
    out: &mut HashMap<usize, LineAuthor>,
) {
    let mut wanted: HashMap<u64, Vec<usize>> = HashMap::new();
    for &index in removed {
        wanted
            .entry(line_hash(&lines[index].text))
            .or_default()
            .push(index);
    }
    let mut gone: Vec<(u64, LineAuthor)> = record.removed.clone();
    // Lines that left the file after it was last observed left by an unseen hand.
    if let Some(now) = worktree {
        let current = &record.current().lines;
        let mut kept = vec![false; current.len()];
        for (old, _) in matched_pairs(current, now).0 {
            kept[old] = true;
        }
        gone.extend(
            current
                .iter()
                .zip(kept)
                .filter(|(_, kept)| !kept)
                .map(|(hash, _)| (*hash, LineAuthor::Unknown)),
        );
    }
    for (hash, at) in wanted {
        let mut matches = gone.iter().filter(|(gone, _)| *gone == hash);
        let Some(&(_, first)) = matches.next() else {
            continue;
        };
        let mut count = 1;
        let agree = matches.all(|(_, author)| {
            count += 1;
            *author == first
        });
        if agree && count >= at.len() && first != LineAuthor::Unknown {
            out.extend(at.into_iter().map(|index| (index, first)));
        }
    }
}

/// Fill `parsed.authors` for a diff of `path` (or of several files) taken from `root`.
/// Left empty when no changed line has a known author.
pub fn annotate(
    tracker: &Tracker,
    root: &Path,
    source: &DiffSource,
    path: &str,
    old_path: Option<&str>,
    timeout: Duration,
    parsed: &mut ParsedDiff,
) {
    let scope = match source {
        DiffSource::All(scope) => scope.as_ref(),
        other => other,
    };
    if matches!(scope, DiffSource::Compare(_)) || parsed.binary {
        return;
    }
    let root = canonical(root);
    let blob = |object: String| {
        git_text(&root, &["show", &object], timeout)
            .map(String::into_bytes)
            .unwrap_or_default()
    };
    let sections: Vec<(String, Range<usize>)> = if parsed.files.is_empty() {
        vec![(path.to_owned(), 0..parsed.hunks.len())]
    } else {
        parsed
            .files
            .iter()
            .map(|f| (f.path.clone(), f.first_hunk..f.first_hunk + f.hunk_count))
            .collect()
    };
    let mut found = HashMap::new();
    let mut readers: HashMap<PathBuf, Reader> = HashMap::new();
    for (file, hunks) in sections {
        let Some((workspace, rel)) = locate(&root, Path::new(&file)) else {
            continue;
        };
        let dir = tracker.workspace_dir(&workspace);
        if hunks.is_empty() || !dir.is_dir() {
            continue;
        }
        let reader = readers
            .entry(workspace)
            .or_insert_with_key(|workspace| Reader {
                workspace: workspace.clone(),
                dir,
                vanished: OnceCell::new(),
            });
        let lines = parsed.hunks[hunks]
            .iter()
            .flat_map(|h| h.first..h.first + h.len);
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for index in lines {
            match parsed.lines[index].kind {
                LineKind::Added => added.push(index),
                LineKind::Removed => removed.push(index),
                LineKind::Context | LineKind::Meta => {}
            }
        }
        let old_rel = (parsed.files.is_empty()).then_some(old_path).flatten();
        let (content, matching) = match scope {
            DiffSource::Unstaged | DiffSource::Untracked => {
                // "All files" of the unstaged scope means everything not committed.
                (reader.worktree(&rel), Matching::Aligned)
            }
            DiffSource::Staged => (Some(blob(format!(":{file}"))), Matching::Aligned),
            DiffSource::Branch(_) => (Some(blob(format!("HEAD:{file}"))), Matching::Exact),
            DiffSource::Commit(id) => (Some(blob(format!("{id}:{file}"))), Matching::Exact),
            DiffSource::Range { to, .. } => (Some(blob(format!("{to}:{file}"))), Matching::Exact),
            DiffSource::Turn(text) => (Some(text.buffer.clone().into_bytes()), Matching::Exact),
            DiffSource::Compare(_) | DiffSource::All(_) => (None, Matching::Exact),
        };
        let Some(content) = content.as_deref().and_then(line_hashes) else {
            continue;
        };
        let Some(record) = reader.record(&rel, old_rel, &content) else {
            continue;
        };
        let authors = authors_of(&record, &content, matching);
        for index in added {
            let line = &parsed.lines[index];
            let Some(at) = line.new.map(|n| n.saturating_sub(1) as usize) else {
                continue;
            };
            // The file may have moved on since git printed the diff.
            if content.get(at) == Some(&line_hash(&line.text))
                && let Some(author) = authors.get(at)
            {
                found.insert(index, *author);
            }
        }
        // Removals in old commits are not observed, so they are never attributed.
        match scope {
            DiffSource::Unstaged | DiffSource::Untracked | DiffSource::Staged => {
                let now = reader.worktree(&rel).as_deref().and_then(line_hashes);
                removers(&record, &parsed.lines, &removed, now.as_deref(), &mut found);
            }
            DiffSource::Turn(_) => {
                removers(&record, &parsed.lines, &removed, None, &mut found);
            }
            _ => {}
        }
    }
    if found.values().any(|a| *a != LineAuthor::Unknown) {
        for (index, line) in parsed.lines.iter().enumerate() {
            if matches!(line.kind, LineKind::Added | LineKind::Removed) {
                found.entry(index).or_default();
            }
        }
        parsed.authors = found;
    }
}
