//! Replace in the search panel: per-match, per-file and all apply, each previewed from the match
//! line, running off the UI thread, with an in-memory undo checkpoint holding the original text
//! of every file it wrote.

use crate::workspace_search::SearchPanel;
use std::fs;
use std::path::{Component, Path, PathBuf};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::search::{
    LinePattern, MAX_FILE_BYTES, SearchMatch, SearchOptions, StructuralQuery, match_still_reads,
};

use crate::State;
use crate::status::StatusMessage;
use lumen_common::secret_paths::{is_secret_component, is_secret_path};

/// Most files one replace run may change.
const MAX_REPLACE_FILES: usize = 500;
/// Most original bytes one checkpoint keeps in memory.
const MAX_CHECKPOINT_BYTES: usize = 16 * 1024 * 1024;

/// One file's content before a replace run wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacedFile {
    pub path: String,
    pub before: String,
    /// SHA-256 of what Replace wrote; Undo leaves a file that no longer reads so alone.
    pub written: String,
}

/// What apply wrote, kept so Undo can put every file back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceCheckpoint {
    pub files: Vec<ReplacedFile>,
    pub replacements: usize,
}

#[derive(Clone, Debug)]
enum ReplaceTarget {
    Match {
        path: String,
        line: u32,
        column: u32,
        length: u32,
        shown: Box<SearchMatch>,
    },
    File(String),
    Paths(Vec<String>),
}

impl ReplaceTarget {
    fn paths(&self) -> Vec<String> {
        match self {
            Self::Match { path, .. } => vec![path.clone()],
            Self::File(path) => vec![path.clone()],
            Self::Paths(paths) => paths.clone(),
        }
    }
}

#[derive(Debug)]
struct ReplaceOutcome {
    replacements: usize,
    changed: Vec<ReplacedFile>,
    restored: usize,
    errors: Vec<String>,
    stopped: bool,
}

impl ReplaceOutcome {
    fn empty() -> Self {
        Self {
            replacements: 0,
            changed: Vec::new(),
            restored: 0,
            errors: Vec::new(),
            stopped: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplaceKind {
    Apply,
    Undo,
}

pub(crate) struct ReplaceJob {
    job: Job<ReplaceOutcome>,
    kind: ReplaceKind,
}

impl std::fmt::Debug for ReplaceJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplaceJob")
            .field("kind", &self.kind)
            .finish()
    }
}

/// Resolve a relative path to a file under `root`, refusing traversal, secrets and directories.
fn resolve_file(root: &Path, relative: &str) -> Option<PathBuf> {
    let normalized = relative.replace('\\', "/");
    if normalized.is_empty() || is_secret_path(Path::new(&normalized)) {
        return None;
    }
    if Path::new(&normalized).is_absolute() {
        return None;
    }
    if Path::new(&normalized)
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    if normalized
        .rsplit('/')
        .next()
        .is_some_and(is_secret_component)
    {
        return None;
    }
    let full = lumen_common::paths::canonicalize(root.join(&normalized)).ok()?;
    if !full.starts_with(root) || !full.is_file() {
        return None;
    }
    Some(full)
}

/// What one replace run does to a file's text: the text to write and the replacements made.
enum Replacer {
    Text(LinePattern, String),
    /// The rewrite is part of the query.
    Structural(StructuralQuery),
}

impl Replacer {
    fn new(options: &SearchOptions, replacement: String) -> Result<Self, String> {
        if options.structural {
            StructuralQuery::new(options).map(Self::Structural)
        } else {
            LinePattern::new(options).map(|pattern| Self::Text(pattern, replacement))
        }
    }

    /// `Ok(None)` when there is nothing to replace (the match moved or is gone).
    fn apply(
        &self,
        path: &str,
        text: &str,
        target: &ReplaceTarget,
    ) -> Result<Option<(String, usize)>, String> {
        let one = match target {
            ReplaceTarget::Match {
                path: _,
                line,
                column,
                length,
                shown,
            } => Some((*line, *column, *length, shown)),
            ReplaceTarget::File(_) | ReplaceTarget::Paths(_) => None,
        };
        Ok(match (self, one) {
            (Self::Text(pattern, replacement), Some((line, column, length, shown))) => {
                match_still_reads(text, shown)
                    .then(|| pattern.replace_match(text, line, column, length, replacement))
                    .flatten()
                    .map(|new_text| (new_text, 1))
            }
            (Self::Text(pattern, replacement), None) => {
                Some(pattern.replace_all(text, replacement))
            }
            (Self::Structural(query), Some((.., shown))) => query
                .rewrite_match(path, text, shown)
                .map(|new_text| (new_text, 1)),
            (Self::Structural(query), None) => Some(query.rewrite_all(path, text)?),
        }
        .filter(|(_, count)| *count > 0))
    }
}

fn run_apply(
    root: PathBuf,
    options: SearchOptions,
    target: ReplaceTarget,
    replacement: String,
) -> ReplaceOutcome {
    let root = lumen_common::paths::canonicalize(&root).unwrap_or(root);
    let mut outcome = ReplaceOutcome::empty();
    let replacer = match Replacer::new(&options, replacement) {
        Ok(replacer) => replacer,
        Err(error) => {
            outcome.errors.push(error);
            return outcome;
        }
    };
    let mut checkpoint_bytes = 0usize;
    let paths = target.paths();
    for path in paths {
        if outcome.changed.len() >= MAX_REPLACE_FILES {
            outcome.stopped = true;
            break;
        }
        let Some(full) = resolve_file(&root, &path) else {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.skipped_outside_workspace_secret_or_unre",
                &[("path", &path)],
            ));
            continue;
        };
        let Ok(meta) = fs::metadata(&full) else {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.cannot_inspect",
                &[("path", &path)],
            ));
            continue;
        };
        if meta.len() > MAX_FILE_BYTES {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.skipped_larger_than_5_mb",
                &[("path", &path)],
            ));
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.skipped_not_utf_8_text",
                &[("path", &path)],
            ));
            continue;
        };
        if !outcome.changed.is_empty()
            && checkpoint_bytes.saturating_add(text.len()) > MAX_CHECKPOINT_BYTES
        {
            outcome.stopped = true;
            break;
        }
        let (new_text, count) = match replacer.apply(&path, &text, &target) {
            Ok(Some(replaced)) => replaced,
            Ok(None) => continue,
            Err(error) => {
                outcome.errors.push(format!(
                    "{path}: {}",
                    lumen_i18n::error_text::localize(&error)
                ));
                continue;
            }
        };
        if new_text == text {
            continue;
        }
        if lumen_core::fsutil::write_atomic(&full, new_text.as_bytes()).is_err() {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.cannot_write",
                &[("path", &path)],
            ));
            continue;
        }
        checkpoint_bytes = checkpoint_bytes.saturating_add(text.len());
        outcome.replacements += count;
        outcome.changed.push(ReplacedFile {
            path,
            before: text,
            written: lumen_common::hash::sha256_hex(new_text.as_bytes()),
        });
    }
    outcome
}

fn run_undo(root: PathBuf, files: Vec<ReplacedFile>) -> ReplaceOutcome {
    let root = lumen_common::paths::canonicalize(&root).unwrap_or(root);
    let mut outcome = ReplaceOutcome::empty();
    for file in files {
        let Some(full) = resolve_file(&root, &file.path) else {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.skipped_outside_workspace_secret_or_unre_2",
                &[("a1", &file.path)],
            ));
            continue;
        };
        let now = fs::read(&full).map(|bytes| lumen_common::hash::sha256_hex(&bytes));
        if !now.is_ok_and(|now| now == file.written) {
            outcome.errors.push(lumen_i18n::tr_with(
                "state.msg.replace_undo_kept_later_edits",
                &[("path", &file.path)],
            ));
            continue;
        }
        if lumen_core::fsutil::write_atomic(&full, file.before.as_bytes()).is_err() {
            outcome.errors.push(lumen_i18n::tr_with(
                "korean.msg.cannot_write_2",
                &[("a1", &file.path)],
            ));
            continue;
        }
        outcome.restored += 1;
    }
    outcome
}

impl State {
    /// Replace the one match at `path:line:column` (its length comes from the results).
    pub fn search_apply_match(&mut self, path: &str, line: u32, column: u32) {
        let shown = self
            .files
            .search_panel
            .results
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| {
                file.matches
                    .iter()
                    .find(|m| m.line == line && m.column == column)
            })
            .cloned();
        let Some(shown) = shown else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.that_match_is_no_longer_in_the_results",
            ));
            return;
        };
        self.spawn_replace(ReplaceTarget::Match {
            path: path.to_owned(),
            line,
            column,
            length: shown.match_length,
            shown: Box::new(shown),
        });
    }

    /// Replace every match in one result file.
    pub fn search_apply_file(&mut self, path: &str) {
        self.spawn_replace(ReplaceTarget::File(path.to_owned()));
    }

    /// Replace every match in every result file.
    pub fn search_apply_all(&mut self) {
        let paths: Vec<String> = self
            .files
            .search_panel
            .results
            .iter()
            .map(|file| file.path.clone())
            .collect();
        if paths.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_matches_to_replace"));
            return;
        }
        self.spawn_replace(ReplaceTarget::Paths(paths));
    }

    /// Put back every file the last apply wrote. Uses the checkpoint before the replace.
    pub fn search_undo_replace(&mut self) {
        if self.files.search_panel.replace_job.is_some() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.replace_is_already_running"));
            return;
        }
        let Some(checkpoint) = self.files.search_panel.checkpoint.clone() else {
            self.status = StatusMessage::info(crate::status::nothing_to_undo());
            return;
        };
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let files = checkpoint.files;
        self.files.search_panel.replace_job = Some(ReplaceJob {
            job: Job::spawn(lumen_i18n::inherit(move || run_undo(root, files))),
            kind: ReplaceKind::Undo,
        });
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.restoring_files"));
    }

    fn spawn_replace(&mut self, target: ReplaceTarget) {
        if self.files.search_panel.replace_job.is_some() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.replace_is_already_running"));
            return;
        }
        let options = self.files.search_panel.search_options();
        if options.query.trim().is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_replace"));
            return;
        }
        if let Err(error) = Replacer::new(&options, String::new()) {
            self.report_invalid_pattern(&error);
            return;
        }
        let replacement = self.files.search_panel.replacement.text().to_owned();
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let count = match &target {
            ReplaceTarget::Match { .. } => 1,
            ReplaceTarget::File(path) => self
                .files
                .search_panel
                .results
                .iter()
                .find(|file| file.path == *path)
                .map_or(0, |file| file.matches.len()),
            ReplaceTarget::Paths(_) => self.files.search_panel.match_count(),
        };
        let tracker = self.authorship_tracker();
        self.files.search_panel.replace_job = Some(ReplaceJob {
            job: Job::spawn(lumen_i18n::inherit(move || {
                let outcome = run_apply(root.clone(), options, target, replacement);
                if let Some(tracker) = tracker {
                    for file in &outcome.changed {
                        tracker.record_replaced(&root, &file.path, &file.before);
                    }
                }
                outcome
            })),
            kind: ReplaceKind::Apply,
        });
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "a11y_i18n.plural.state.msg.replacing_count_matches",
            &[(
                "count",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
            )],
        ));
    }

    /// Drain the replacement job; `true` when it finished.
    pub(crate) fn poll_search_replace(&mut self) -> bool {
        let Some(job) = self.files.search_panel.replace_job.as_ref() else {
            return false;
        };
        let outcome = match job.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => Some(outcome),
            JobPoll::Lost => None,
        };
        let Some(job) = self.files.search_panel.replace_job.take() else {
            return false;
        };
        let Some(outcome) = outcome else {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.replace_stopped_unexpectedly"));
            return true;
        };
        match job.kind {
            ReplaceKind::Apply => self.finish_apply(outcome),
            ReplaceKind::Undo => self.finish_undo(outcome),
        }
        true
    }

    fn finish_apply(&mut self, outcome: ReplaceOutcome) {
        let changed = outcome.changed.len();
        if !outcome.changed.is_empty() {
            self.files.search_panel.checkpoint = Some(ReplaceCheckpoint {
                files: outcome.changed,
                replacements: outcome.replacements,
            });
        }
        let error = outcome.errors.first();
        let mut text = if outcome.replacements == 0 {
            lumen_i18n::tr("state.msg.no_matches_replaced")
        } else {
            let m = if outcome.replacements == 1 {
                lumen_i18n::tr_args(
                    "state.msg.n_match",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(outcome.replacements))),
                    )],
                )
            } else {
                lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.n_matches",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(outcome.replacements))),
                    )],
                )
            };
            let f = if changed == 1 {
                lumen_i18n::tr_args(
                    "state.msg.n_file",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&changed)),
                    )],
                )
            } else {
                lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.n_files",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&changed)),
                    )],
                )
            };
            lumen_i18n::tr_args(
                "state.msg.replaced_matches_in_files",
                &[
                    (
                        "matches",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&m)),
                    ),
                    ("files", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&f))),
                ],
            )
        };
        if outcome.stopped {
            text.push_str(&lumen_i18n::tr("state.msg.stopped_at_the_checkpoint_limit"));
        }
        if let Some(error) = error {
            if outcome.errors.len() > 1 {
                text.push_str(&lumen_i18n::tr_args(
                    "state.msg.error_n_more",
                    &[
                        (
                            "error",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                        ),
                        (
                            "n",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(outcome.errors.len() - 1),
                            )),
                        ),
                    ],
                ));
            } else {
                text.push_str(&lumen_i18n::tr_args(
                    "state.msg.error",
                    &[(
                        "error",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                    )],
                ));
            }
        }
        self.status = if outcome.errors.is_empty() && outcome.replacements > 0 {
            StatusMessage::success(text)
        } else if outcome.replacements > 0 {
            StatusMessage::info(text)
        } else {
            StatusMessage::error(text)
        };
        if outcome.replacements > 0 {
            self.restart_search();
        }
    }

    fn finish_undo(&mut self, outcome: ReplaceOutcome) {
        if outcome.restored > 0 {
            self.files.search_panel.checkpoint = None;
        }
        let mut text = if outcome.restored == 0 {
            lumen_i18n::tr("state.msg.nothing_restored")
        } else {
            let f = if outcome.restored == 1 {
                lumen_i18n::tr_args(
                    "state.msg.n_file",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(outcome.restored))),
                    )],
                )
            } else {
                lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.n_files",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(outcome.restored))),
                    )],
                )
            };
            lumen_i18n::tr_args(
                "state.msg.restored_files",
                &[("files", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&f)))],
            )
        };
        if let Some(error) = outcome.errors.first() {
            text.push_str(&lumen_i18n::tr_args(
                "state.msg.error",
                &[(
                    "error",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                )],
            ));
        }
        self.status = if outcome.errors.is_empty() && outcome.restored > 0 {
            StatusMessage::success(text)
        } else {
            StatusMessage::error(text)
        };
        if outcome.restored > 0 {
            self.restart_search();
        }
    }

    /// The preview line for a match when preview is on: the displayed line with that match
    /// replaced. `None` when preview is off, replace is closed, or the match no longer matches.
    pub fn search_preview_for(&self, m: &SearchMatch) -> Option<String> {
        self.files.search_panel.search_preview_for(m)
    }
}

/// The row's line with a structural match rewritten. A match or rewrite that runs over several
/// lines shows its first one and an ellipsis.
fn structural_preview(m: &SearchMatch) -> Option<String> {
    let structural = m.structural.as_deref()?;
    let rewrite = structural.rewrite.as_deref()?;
    let column = m.display_column.saturating_sub(1) as usize;
    let before: String = m.line_content.chars().take(column).collect();
    let after: String = m
        .line_content
        .chars()
        .skip(column + m.display_length as usize)
        .collect();
    let mut lines = rewrite.lines();
    let first = lines.next().unwrap_or_default();
    Some(
        if lines.next().is_some() || structural.text.contains('\n') {
            format!("{before}{first} …")
        } else {
            format!("{before}{first}{after}")
        },
    )
}

impl SearchPanel {
    /// The preview line for a match when preview is on: the displayed line with that match
    /// replaced. `None` when preview is off, replace is closed, or the match no longer matches.
    pub fn search_preview_for(&self, m: &SearchMatch) -> Option<String> {
        if !self.preview || !self.replace_open {
            return None;
        }
        let options = self.search_options();
        if options.query.trim().is_empty() {
            return None;
        }
        if options.structural {
            return structural_preview(m);
        }
        let replacement = self.replacement.text();
        // Every listed row asks, so the pattern is compiled once per set of options.
        let mut cache = self.preview_pattern.borrow_mut();
        if cache.as_ref().is_none_or(|(known, _)| *known != options) {
            let pattern = LinePattern::new(&options).ok();
            *cache = Some((options, pattern));
        }
        cache.as_ref()?.1.as_ref()?.replace_match(
            &m.line_content,
            1,
            m.display_column,
            m.display_length,
            replacement,
        )
    }
}

#[cfg(test)]
mod undo_tests {
    use super::*;

    #[test]
    fn replacing_one_match_leaves_a_line_that_no_longer_reads_as_listed() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-replace", "stale");
        fs::write(dir.join("a.txt"), "keep old\n").expect("write");
        let shown = SearchMatch {
            line: 1,
            column: 6,
            match_length: 3,
            line_content: "drop old".to_owned(),
            display_column: 6,
            display_length: 3,
            structural: None,
        };
        let done = run_apply(
            dir.to_path_buf(),
            SearchOptions::new("old"),
            ReplaceTarget::Match {
                path: "a.txt".to_owned(),
                line: 1,
                column: 6,
                length: 3,
                shown: Box::new(shown),
            },
            "new".to_owned(),
        );
        assert_eq!(done.replacements, 0);
    }

    #[test]
    fn a_structural_rewrite_applies_across_lines_and_can_be_undone() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-replace", "structural");
        let source = "fn f() {\n    a\n        .map(g)\n        .unwrap_or(false);\n}\n";
        fs::write(dir.join("a.rs"), source).expect("write");
        fs::write(dir.join("a.md"), source).expect("write");
        let mut options = SearchOptions::new("$A.map($F).unwrap_or(false)");
        options.structural = true;
        options.rewrite = Some("$A.is_some_and($F)".to_owned());
        let done = run_apply(
            dir.to_path_buf(),
            options,
            ReplaceTarget::Paths(vec!["a.rs".to_owned(), "a.md".to_owned()]),
            String::new(),
        );
        assert_eq!((done.replacements, done.errors.len()), (1, 0));
        assert_eq!(
            fs::read_to_string(dir.join("a.rs")).expect("read"),
            "fn f() {\n    a.is_some_and(g);\n}\n"
        );
        assert_eq!(run_undo(dir.to_path_buf(), done.changed).restored, 1);
        assert_eq!(fs::read_to_string(dir.join("a.rs")).expect("read"), source);
    }

    #[test]
    fn undo_leaves_a_file_edited_after_the_replace() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-replace", "undo");
        fs::write(dir.join("a.txt"), "old\nkeep\n").expect("write");
        let done = run_apply(
            dir.to_path_buf(),
            SearchOptions::new("old"),
            ReplaceTarget::File("a.txt".to_owned()),
            "new".to_owned(),
        );
        assert_eq!(done.replacements, 1);
        fs::write(dir.join("a.txt"), "new\nkeep\nLATER\n").expect("edit");
        let undone = run_undo(dir.to_path_buf(), done.changed);
        assert_eq!((undone.restored, undone.errors.len()), (0, 1));
        assert_eq!(
            fs::read_to_string(dir.join("a.txt")).expect("read"),
            "new\nkeep\nLATER\n"
        );
    }
}
