//! Workspace text search and in-viewer find.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::search::{LinePattern, SearchOptions};

use super::*;
use crate::State;
use crate::status::StatusMessage;

/// Most grep matches returned for one query.
const MAX_GREP_RESULTS: usize = 200;
/// Leading bytes checked for NUL to skip binary files.
const BINARY_PROBE_BYTES: usize = 2048;
/// Longest matched line snippet shown, in characters.
const SNIPPET_CHARS: usize = 140;
/// Lines between cancellation checks during the scan.
const CANCEL_CHECK_LINES: usize = 64;

/// What `/grep` looks for in each line.
enum Needle {
    /// A lowercased literal (`-F`).
    Text(String),
    Pattern(LinePattern),
}

impl Needle {
    /// Read `/grep`'s argument: a regular expression, as in the Search panel with its regex
    /// toggle on, or plain text after `-F` / `--literal`. Case is ignored either way.
    fn parse(query: &str) -> Result<Self, String> {
        let literal = ["-F ", "--literal "]
            .iter()
            .find_map(|flag| query.strip_prefix(flag));
        if let Some(text) = literal {
            return Ok(Self::Text(text.trim().to_lowercase()));
        }
        let mut options = SearchOptions::new(query);
        options.use_regex = true;
        LinePattern::new(&options).map(Self::Pattern)
    }

    fn matches(&self, line: &str) -> bool {
        match self {
            Self::Text(needle) => line_matches(line, needle),
            Self::Pattern(pattern) => pattern.is_match(line),
        }
    }
}

/// Line search over the indexed files of `root`.
/// Stops soon after `cancel` is set, so a superseded `/find` stops reading files instead of
/// running its full scan beside the new one.
fn grep_workspace_cancellable(
    root: &Path,
    index: &lumen_workspace::quick::QuickIndex,
    needle: &Needle,
    limit: usize,
    cancel: Option<&AtomicBool>,
) -> Vec<String> {
    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
    let limit = limit.clamp(1, MAX_GREP_RESULTS);
    let files = &index.tracked;
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .clamp(1, 4)
        .min(files.len().max(1));
    if workers <= 1 {
        return grep_file_range(root, files, needle, limit, cancel);
    }
    let chunk = files.len().div_ceil(workers);
    let mut chunks: Vec<Vec<String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|range| {
                scope.spawn(move || {
                    if cancelled() {
                        return Vec::new();
                    }
                    grep_file_range(root, range, needle, limit, cancel)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    let mut results = Vec::new();
    for chunk in &mut chunks {
        for result in chunk.drain(..) {
            if results.len() >= limit {
                return results;
            }
            results.push(result);
        }
    }
    results
}

/// Search one contiguous slice of tracked files, stopping at `limit` matches.
fn grep_file_range(
    root: &Path,
    files: &[String],
    needle: &Needle,
    limit: usize,
    cancel: Option<&AtomicBool>,
) -> Vec<String> {
    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
    let mut results = Vec::new();
    for relative in files {
        if results.len() >= limit || cancelled() {
            break;
        }
        let path = root.join(relative);
        let lower_name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if lower_name == ".env" || lower_name.starts_with(".env.") {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > SEARCH_FILE_MAX_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        if file
            .take(SEARCH_FILE_MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        if bytes.len() as u64 > SEARCH_FILE_MAX_BYTES {
            continue;
        }
        if bytes.iter().take(BINARY_PROBE_BYTES).any(|byte| *byte == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (index, line) in text.lines().enumerate() {
            if results.len() >= limit || (index % CANCEL_CHECK_LINES == 0 && cancelled()) {
                break;
            }
            if needle.matches(line) {
                let snippet = lumen_core::textutil::head(line.trim(), SNIPPET_CHARS);
                results.push(format!("{}:{}: {}", relative, index + 1, snippet));
            }
        }
    }
    results
}

/// Case-insensitive substring check with the same result as `line.to_lowercase().contains(needle)`
/// (with `needle` already lowercase), without allocating a lowercase copy of an ASCII line.
fn line_matches(line: &str, needle: &str) -> bool {
    if line.is_ascii() && needle.is_ascii() {
        let hay = line.as_bytes();
        let want = needle.as_bytes();
        want.is_empty()
            || (hay.len() >= want.len()
                && hay
                    .windows(want.len())
                    .any(|window| window.eq_ignore_ascii_case(want)))
    } else {
        line.to_lowercase().contains(needle)
    }
}

pub(crate) struct GrepJob {
    pub(crate) job: Job<(Vec<String>, Option<lumen_workspace::quick::QuickIndex>)>,
    pub(crate) root: PathBuf,
    pub(crate) query: String,
    /// Set when a newer `/find` (or leaving the job) supersedes this scan.
    pub(crate) cancel: Arc<AtomicBool>,
}

impl Drop for GrepJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl State {
    pub(crate) fn find_in_viewer(&mut self, query: &str) {
        let q = query.trim();
        if q.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.usage_find_query"));
            return;
        }
        let needle = q.to_lowercase();
        let Some(viewer) = self.preview.viewer.as_mut() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.no_open_file"));
            return;
        };
        if viewer.search == q && !viewer.search_matches.is_empty() {
            viewer.search_index = (viewer.search_index + 1) % viewer.search_matches.len();
        } else {
            viewer.search = q.to_owned();
            viewer.search_matches = viewer
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line_matches(line, &needle))
                .map(|(index, _)| index)
                .collect();
            viewer.search_index = 0;
        }
        if let Some(&line) = viewer.search_matches.get(viewer.search_index) {
            let path = viewer.path.clone();
            let total = viewer.search_matches.len();
            self.preview.viewer_scroll = (line as f32 * 20.0).max(0.0);
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.arg0_match_arg1_arg2_at_line_arg3",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    ),
                    (
                        "arg1",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(viewer.search_index + 1),
                        )),
                    ),
                    (
                        "arg2",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&total)),
                    ),
                    (
                        "arg3",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(line + 1))),
                    ),
                ],
            ));
        } else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.no_matches_for_q",
                &[("q", crate::i18n::Arg::Str(&crate::i18n::display_arg(&q)))],
            ));
        }
    }
}

impl State {
    /// Search workspace text on a worker thread; the result lands as a system message.
    pub(crate) fn start_grep(&mut self, query: &str, limit: usize) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        let needle = match Needle::parse(query) {
            Ok(needle) => needle,
            Err(error) => {
                self.status = StatusMessage::error(crate::i18n::tr_with(
                    "editor_files.search.invalid_pattern",
                    &[("error", &crate::error_text::localize(&error))],
                ));
                return;
            }
        };
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let display = query.to_owned();
        if self
            .files
            .grep_job
            .as_ref()
            .is_some_and(|pending| pending.root == root && pending.query == display)
        {
            return; // the same search is already in flight
        }
        if let Some(previous) = self.files.grep_job.take() {
            previous.cancel.store(true, Ordering::Relaxed);
        }
        let cached = (self.palette.quick_root.as_deref() == Some(root.as_path()))
            .then(|| self.palette.quick_index.clone());
        let worker_root = root.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        self.status = StatusMessage::info(crate::i18n::tr("inspector.search.searching"));
        self.files.grep_job = Some(GrepJob {
            job: Job::spawn(move || {
                if worker_cancel.load(Ordering::Relaxed) {
                    return (Vec::new(), None);
                }
                let (index, built) = match cached {
                    Some(index) => (index, None),
                    None => {
                        let index = lumen_workspace::quick::build_index(&worker_root);
                        (index.clone(), Some(index))
                    }
                };
                (
                    grep_workspace_cancellable(
                        &worker_root,
                        &index,
                        &needle,
                        limit,
                        Some(&worker_cancel),
                    ),
                    built,
                )
            }),
            root,
            query: display,
            cancel,
        });
    }

    pub(crate) fn poll_grep_job(&mut self) -> bool {
        let Some(pending) = self.files.grep_job.as_ref() else {
            return false;
        };
        let outcome = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => Some(outcome),
            JobPoll::Lost => None,
        };
        let Some(mut done) = self.files.grep_job.take() else {
            return false;
        };
        let done_root = std::mem::take(&mut done.root);
        let current_root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if current_root != done_root {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.search_discarded_workspace_changed",
            ));
            return true;
        }
        let Some((results, built)) = outcome else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.search_stopped_unexpectedly"));
            return true;
        };
        if let Some(index) = built {
            self.palette.quick_index = index;
            self.palette.quick_root = Some(done_root);
        }
        if results.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.no_matches_for_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(done.query))),
                )],
            ));
        } else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.arg0_for_arg1",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(lumen_provider::count_noun(results.len(), "match", "matches")),
                        )),
                    ),
                    (
                        "arg1",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(done.query))),
                    ),
                ],
            ));
            self.push_system(results.join("\n"));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::line_matches;

    #[test]
    fn fast_line_match_agrees_with_lowercase_contains() {
        let needles = ["", "a", "needle", "é", "ß", "k", "σ", "日本"];
        let lines = [
            "",
            "plain ascii line",
            "A NEEDLE in caps",
            "naïve café naïve",
            "STRASSE straße",
            "Kelvin \u{212A} sign",
            "ΟΔΟΣ οδός",
            "日本語 テスト",
            "İstanbul",
        ];
        for needle in needles {
            let lowered = needle.to_lowercase();
            for line in lines {
                assert_eq!(
                    line_matches(line, &lowered),
                    line.to_lowercase().contains(&lowered),
                    "line={line:?} needle={needle:?}"
                );
            }
        }
    }
}
