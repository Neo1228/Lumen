//! Workspace search panel: query with regex/case/whole-word
//! toggles, include/exclude globs, replace with preview, streaming results grouped by file,
//! click-to-open, and an undo checkpoint for replacements.
//!
//! Scans run in `lumen_workspace::search` on a worker thread and stream `SearchEvent::Matches`
//! chunks into [`SearchPanel::results`] while `tick` drains the channel. A new query cancels the
//! previous scan; typing edits are debounced so a burst of keys starts one scan, not one thread
//! per key; replacements run through [`lumen_core::jobs::Job`] and land on `tick` too.

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use lumen_core::textfield::{Lines, TextField};
use lumen_workspace::search::{
    DEFAULT_MAX_RESULTS, LinePattern, SearchBackend, SearchDone, SearchEngineKind, SearchEvent,
    SearchFileResult, SearchMatch, SearchOptions, StructuralQuery,
};

use crate::State;
use crate::git::InspectorTab;
use crate::status::StatusMessage;
use crate::types::FocusArea;

mod input;
mod replace;
mod scene;
#[cfg(test)]
mod tests;

pub use self::input::SearchField;
pub use replace::{ReplaceCheckpoint, ReplacedFile};

/// Longest query accepted by the panel field.
pub(crate) const QUERY_LIMIT: usize = 240;
/// Longest include/exclude glob list accepted.
pub(crate) const GLOB_LIMIT: usize = 400;
/// Longest replacement accepted.
pub(crate) const REPLACE_LIMIT: usize = 500;
/// Quiet period after a query edit before the scan starts, so typing bursts run one scan.
pub(crate) const SEARCH_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(150);

/// Progress of the scan shown in the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SearchPhase {
    #[default]
    Idle,
    Running,
    Done,
    Cancelled,
    Error(String),
}

/// One file or match row of the panel list.
#[derive(Clone, Copy, Debug)]
pub enum SearchRow<'a> {
    File {
        path: &'a str,
        count: usize,
        collapsed: bool,
    },
    Match {
        path: &'a str,
        m: &'a SearchMatch,
    },
}

impl SearchRow<'_> {
    #[must_use]
    pub fn height(&self) -> f32 {
        match self {
            Self::File { .. } => 26.0,
            Self::Match { .. } => 22.0,
        }
    }
}

/// Identity of the highlighted match (`path` + 1-based line and column).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMatch {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

pub(crate) struct SearchJob {
    rx: Receiver<SearchEvent>,
    cancel: Arc<AtomicBool>,
    root: PathBuf,
}

impl fmt::Debug for SearchJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchJob")
            .field("root", &self.root)
            .finish()
    }
}

impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// State of the workspace search panel.
pub struct SearchPanel {
    pub(crate) query: TextField,
    pub(crate) include: TextField,
    pub(crate) exclude: TextField,
    pub(crate) replacement: TextField,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    /// The query is a code pattern (`$A.unwrap()`), matched on the syntax tree.
    pub structural: bool,
    pub replace_open: bool,
    /// Include/exclude fields disclosed under the query options.
    pub filters_open: bool,
    pub preview: bool,
    pub(crate) results: Vec<SearchFileResult>,
    pub(crate) collapsed: HashSet<String>,
    pub(crate) active: Option<ActiveMatch>,
    pub(crate) scroll: f32,
    pub(crate) extent: Cell<(f32, f32)>,
    /// Bumped whenever the visible row heights can change; keys the cached content height.
    layout_rev: Cell<u64>,
    height_cache: std::cell::RefCell<Option<(u64, f32)>>,
    pub phase: SearchPhase,
    pub(crate) summary: Option<SearchDone>,
    pub(crate) root: Option<PathBuf>,
    pub(crate) job: Option<SearchJob>,
    /// When a search requested by typing becomes due (`poll_search_panel` starts it).
    pub(crate) scheduled: Option<Instant>,
    /// Scans started on a worker (tests and diagnostics; typing must not add one per key).
    pub(crate) spawns: Cell<u64>,
    pub(crate) replace_job: Option<replace::ReplaceJob>,
    pub(crate) checkpoint: Option<ReplaceCheckpoint>,
    pub(crate) notice: Option<String>,
    /// The `Error` phase is about the query itself, not about reading files.
    bad_pattern: bool,
    /// The compiled query behind the replacement preview, with the options it was made from.
    preview_pattern: std::cell::RefCell<Option<(SearchOptions, Option<LinePattern>)>>,
}

impl fmt::Debug for SearchPanel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchPanel")
            .field("query", &self.query.text())
            .field("results", &self.results.len())
            .field("phase", &self.phase)
            .finish()
    }
}

impl Default for SearchPanel {
    fn default() -> Self {
        Self {
            query: TextField::new(Lines::Single).with_limit(QUERY_LIMIT),
            include: TextField::new(Lines::Single).with_limit(GLOB_LIMIT),
            exclude: TextField::new(Lines::Single).with_limit(GLOB_LIMIT),
            replacement: TextField::new(Lines::Single).with_limit(REPLACE_LIMIT),
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            structural: false,
            replace_open: false,
            filters_open: false,
            preview: false,
            results: Vec::new(),
            collapsed: HashSet::new(),
            active: None,
            scroll: 0.0,
            extent: Cell::new((0.0, 0.0)),
            layout_rev: Cell::new(0),
            height_cache: std::cell::RefCell::new(None),
            phase: SearchPhase::Idle,
            summary: None,
            root: None,
            job: None,
            scheduled: None,
            spawns: Cell::new(0),
            replace_job: None,
            checkpoint: None,
            notice: None,
            bad_pattern: false,
            preview_pattern: std::cell::RefCell::new(None),
        }
    }
}

impl SearchPanel {
    /// Mark the cached row extents stale after results, folding or preview changes.
    pub(crate) fn bump_layout(&self) {
        self.layout_rev.set(self.layout_rev.get().wrapping_add(1));
    }

    /// The query field's text.
    #[must_use]
    pub fn query(&self) -> &str {
        self.query.text()
    }

    /// Whether the query was refused as a pattern; the summary line says why.
    #[must_use]
    pub fn pattern_invalid(&self) -> bool {
        self.bad_pattern && matches!(self.phase, SearchPhase::Error(_))
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.job.is_some() || self.scheduled.is_some()
    }

    /// Worker scans started by this panel (probe and tests: typing must not add one per key).
    #[must_use]
    pub fn scan_count(&self) -> u64 {
        self.spawns.get()
    }

    #[must_use]
    pub fn is_replacing(&self) -> bool {
        self.replace_job.is_some()
    }

    #[must_use]
    pub fn match_count(&self) -> usize {
        self.results.iter().map(|file| file.matches.len()).sum()
    }

    #[must_use]
    pub fn file_count(&self) -> usize {
        self.results.len()
    }

    #[must_use]
    pub fn truncated(&self) -> bool {
        self.summary.as_ref().is_some_and(|done| done.truncated)
    }

    #[must_use]
    pub fn engine(&self) -> Option<SearchEngineKind> {
        self.summary.as_ref().map(|done| done.engine)
    }

    #[must_use]
    pub fn checkpoint_available(&self) -> bool {
        self.checkpoint.is_some()
    }

    #[must_use]
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The line under the match/field row: `None` when replacement is closed or preview off.
    #[must_use]
    pub fn summary_line(&self) -> String {
        match &self.phase {
            SearchPhase::Idle => {
                if self.query.is_empty() {
                    lumen_i18n::tr("inspector.search.idle")
                } else {
                    lumen_i18n::tr("korean.msg.press_enter_to_search")
                }
            }
            SearchPhase::Running => {
                let matches = self.match_count();
                let files = self.file_count();
                lumen_i18n::tr_with(
                    "korean.msg.searching_in",
                    &[
                        ("matches", &matches),
                        ("match_word", &lumen_i18n::tr_source(match_word(matches))),
                        ("files", &files),
                        ("file_word", &lumen_i18n::tr_source(file_word(files))),
                    ],
                )
            }
            SearchPhase::Cancelled => {
                let matches = self.match_count();
                let files = self.file_count();
                lumen_i18n::tr_with(
                    "korean.msg.cancelled_in",
                    &[
                        ("matches", &matches),
                        ("match_word", &lumen_i18n::tr_source(match_word(matches))),
                        ("files", &files),
                        ("file_word", &lumen_i18n::tr_source(file_word(files))),
                    ],
                )
            }
            SearchPhase::Error(error) => {
                let id = if self.bad_pattern {
                    "editor_files.search.invalid_pattern"
                } else {
                    "inspector.search.failed"
                };
                lumen_i18n::tr_with(id, &[("error", error)])
            }
            SearchPhase::Done => {
                let matches = self.match_count();
                let files = self.file_count();
                if matches == 0 {
                    return lumen_i18n::tr("inspector.search.no_matches");
                }
                let base = lumen_i18n::tr_with(
                    "korean.msg.in",
                    &[
                        ("matches", &matches),
                        ("match_word", &lumen_i18n::tr_source(match_word(matches))),
                        ("files", &files),
                        ("file_word", &lumen_i18n::tr_source(file_word(files))),
                    ],
                );
                if self.truncated() {
                    lumen_i18n::tr_with(
                        "korean.msg.truncated_at_matches_more_exist",
                        &[("base", &base), ("max", &DEFAULT_MAX_RESULTS)],
                    )
                } else {
                    base
                }
            }
        }
    }
}

/// Whether the query of `options` can be searched for; the error says why not.
fn check_pattern(options: &SearchOptions) -> Result<(), String> {
    if options.structural {
        StructuralQuery::new(options).map(|_| ())
    } else {
        LinePattern::new(options).map(|_| ())
    }
}

fn match_word(count: usize) -> &'static str {
    if count == 1 { "match" } else { "matches" }
}

fn file_word(count: usize) -> &'static str {
    if count == 1 { "file" } else { "files" }
}

impl State {
    /// The panel's state for the view.
    #[must_use]
    pub fn search(&self) -> &SearchPanel {
        &self.files.search_panel
    }

    /// Text of a panel field.
    #[must_use]
    pub fn search_field(&self, field: SearchField) -> &TextField {
        match field {
            SearchField::Query => &self.files.search_panel.query,
            SearchField::Include => &self.files.search_panel.include,
            SearchField::Exclude => &self.files.search_panel.exclude,
            SearchField::Replace => &self.files.search_panel.replacement,
        }
    }

    fn search_field_mut(&mut self, field: SearchField) -> &mut TextField {
        match field {
            SearchField::Query => &mut self.files.search_panel.query,
            SearchField::Include => &mut self.files.search_panel.include,
            SearchField::Exclude => &mut self.files.search_panel.exclude,
            SearchField::Replace => &mut self.files.search_panel.replacement,
        }
    }

    /// The field that has keyboard focus, when the panel shows it.
    pub(crate) fn search_field_focused(&self) -> Option<SearchField> {
        if !self.layout.inspector_open || self.inspector_tab() != InspectorTab::Search {
            return None;
        }
        let key = self.composer.fields.kb_focus.as_deref()?;
        SearchField::KEYS
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, field)| *field)
    }

    /// The field the view paints with a caret, when it has focus.
    pub fn search_focused_field(&self) -> Option<SearchField> {
        self.search_field_focused()
    }

    /// True while a panel field takes typed text (Space and Enter go to `on_key`).
    pub fn search_input_active(&self) -> bool {
        self.search_field_focused().is_some()
    }

    /// Focus a panel field (a press on it).
    pub fn search_focus_field(&mut self, field: SearchField) {
        self.reveal_inspector();
        self.composer.fields.kb_focus = Some(field.key().to_owned());
    }

    /// Cmd+Shift+F: open the Search tab of the inspector and focus the query field.
    pub fn toggle_search_panel(&mut self) {
        let seed = self.selection_for_search();
        self.set_inspector_tab(InspectorTab::Search);
        self.files.search_panel.notice = None;
        self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
        if let Some(seed) = seed {
            self.files.search_panel.query.set_text(&seed);
            self.restart_search();
        }
    }

    /// The text selected in the focused editor or terminal, folded to one trimmed line of at
    /// most 2 KiB: what Cmd+Shift+F seeds the query with.
    fn selection_for_search(&self) -> Option<String> {
        let raw = if self.focus() == FocusArea::Viewer {
            self.code.editor.as_ref().and_then(|editor| {
                let anchor = editor.anchor?;
                let (from, to) = (anchor.min(editor.cursor), anchor.max(editor.cursor));
                editor.text.get(from..to).map(str::to_owned)
            })
        } else if self.terminal_input_active() {
            self.terms
                .term
                .session
                .as_ref()
                .and_then(lumen_terminal::terminal::TerminalSession::selected_text)
        } else {
            None
        }?;
        let mut folded = String::new();
        for line in raw.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if !folded.is_empty() {
                folded.push(' ');
            }
            folded.push_str(line);
            if folded.len() >= 2048 {
                break;
            }
        }
        let end = (0..=folded.len().min(2048))
            .rev()
            .find(|&index| folded.is_char_boundary(index))
            .unwrap_or(0);
        folded.truncate(end);
        (!folded.is_empty()).then_some(folded)
    }

    /// File-explorer "Find in Folder": open Search with the folder as the include filter.
    pub fn find_in_folder(&mut self, rel: &str) {
        self.set_inspector_tab(InspectorTab::Search);
        let rel = rel.trim_matches('/');
        let pattern = if rel.is_empty() {
            "**/*".to_owned()
        } else {
            format!("{rel}/**/*")
        };
        self.files.search_panel.include.set_text(&pattern);
        self.files.search_panel.filters_open = true;
        self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
        self.files.search_panel.notice = None;
        if !self.files.search_panel.query.text().trim().is_empty() {
            self.restart_search();
        }
    }

    /// Focus the query field (with optional text) and run the search. Returns false on empty text.
    pub fn search_panel_query(&mut self, query: &str) -> bool {
        self.set_inspector_tab(InspectorTab::Search);
        let query = query.trim();
        if query.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.usage_search_query"));
            return false;
        }
        self.files.search_panel.query.set_text(query);
        self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
        self.note_feature("search");
        self.restart_search();
        true
    }

    /// The options the panel's current fields describe.
    pub fn search_options(&self) -> SearchOptions {
        let mut options = SearchOptions::new(self.files.search_panel.query.text().trim());
        options.case_sensitive = self.files.search_panel.case_sensitive;
        options.whole_word = self.files.search_panel.whole_word;
        options.use_regex = self.files.search_panel.use_regex;
        options.include_pattern = self.files.search_panel.include.text().to_owned();
        options.exclude_pattern = self.files.search_panel.exclude.text().to_owned();
        options.max_results = DEFAULT_MAX_RESULTS;
        options.structural = self.files.search_panel.structural;
        if options.structural && self.files.search_panel.replace_open {
            options.rewrite = Some(self.files.search_panel.replacement.text().to_owned());
        }
        options
    }

    /// Switch between text search and structural (code pattern) search. The rewrite of a
    /// pattern is always shown before it can be applied, so preview comes on with it.
    pub fn search_toggle_structural(&mut self) {
        self.files.search_panel.structural = !self.files.search_panel.structural;
        if self.files.search_panel.structural && self.files.search_panel.replace_open {
            self.files.search_panel.preview = true;
        }
        self.restart_search();
    }

    /// True when an include or exclude glob is set.
    #[must_use]
    pub fn search_has_filters(&self) -> bool {
        !self.files.search_panel.include.text().trim().is_empty()
            || !self.files.search_panel.exclude.text().trim().is_empty()
    }

    /// Toggle one search option (`case`, `word`, `regex`) and re-run when a query exists.
    pub fn search_toggle_case(&mut self) {
        self.files.search_panel.case_sensitive = !self.files.search_panel.case_sensitive;
        self.restart_search();
    }

    pub fn search_toggle_word(&mut self) {
        self.files.search_panel.whole_word = !self.files.search_panel.whole_word;
        self.restart_search();
    }

    pub fn search_toggle_regex(&mut self) {
        self.files.search_panel.use_regex = !self.files.search_panel.use_regex;
        self.restart_search();
    }

    pub fn search_toggle_replace(&mut self) {
        self.files.search_panel.replace_open = !self.files.search_panel.replace_open;
        if !self.files.search_panel.replace_open {
            self.files.search_panel.preview = false;
            if self.search_focused_field() == Some(SearchField::Replace) {
                self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
            }
        } else {
            self.composer.fields.kb_focus = Some(SearchField::Replace.key().to_owned());
        }
        // A structural result row carries its rewrite, so the scan runs again.
        if self.files.search_panel.structural {
            self.files.search_panel.preview = self.files.search_panel.replace_open;
            self.restart_search();
        }
        self.files.search_panel.bump_layout();
    }

    pub fn search_toggle_preview(&mut self) {
        self.files.search_panel.preview = !self.files.search_panel.preview;
        self.files.search_panel.bump_layout();
    }

    /// Show or fold the include/exclude glob fields.
    pub fn search_toggle_filters(&mut self) {
        self.files.search_panel.filters_open = !self.files.search_panel.filters_open;
        if !self.files.search_panel.filters_open
            && matches!(
                self.search_field_focused(),
                Some(SearchField::Include | SearchField::Exclude)
            )
        {
            self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
        }
    }

    /// Run the search for the fields as they are now, cancelling any scan in flight.
    pub fn restart_search(&mut self) {
        self.files.search_panel.scheduled = None;
        self.cancel_search_job();
        let query = self.files.search_panel.query.text().trim().to_owned();
        self.files.search_panel.results.clear();
        self.files.search_panel.collapsed.clear();
        self.files.search_panel.summary = None;
        self.files.search_panel.active = None;
        self.files.search_panel.scroll = 0.0;
        self.files.search_panel.notice = None;
        self.files.search_panel.bump_layout();
        if query.is_empty() {
            self.files.search_panel.phase = SearchPhase::Idle;
            return;
        }
        self.start_search_scan();
    }

    /// Schedule the search for the current fields once typing has been quiet for
    /// [`SEARCH_DEBOUNCE`]. Any scan of the previous query stops now; a further edit pushes the
    /// deadline out, so a burst of keys starts one scan on one thread.
    pub(crate) fn schedule_search_after_edit(&mut self) {
        self.cancel_search_job();
        self.files.search_panel.results.clear();
        self.files.search_panel.collapsed.clear();
        self.files.search_panel.summary = None;
        self.files.search_panel.active = None;
        self.files.search_panel.scroll = 0.0;
        self.files.search_panel.notice = None;
        self.files.search_panel.phase = SearchPhase::Running;
        self.files.search_panel.scheduled = Some(self.store.clock.now() + SEARCH_DEBOUNCE);
        self.files.search_panel.bump_layout();
    }

    /// Start the scan for the current fields on a worker thread.
    fn start_search_scan(&mut self) {
        let options = self.search_options();
        self.files.search_panel.bad_pattern = false;
        if let Err(error) = check_pattern(&options) {
            self.report_invalid_pattern(&error);
            self.files.search_panel.bad_pattern = true;
            self.files.search_panel.phase =
                SearchPhase::Error(lumen_i18n::error_text::localize(&error));
            return;
        }
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_root = root.clone();
        self.files.search_panel.root = Some(root.clone());
        self.files.search_panel.phase = SearchPhase::Running;
        self.files
            .search_panel
            .spawns
            .set(self.files.search_panel.spawns.get() + 1);
        std::thread::spawn(lumen_i18n::inherit(move || {
            let mut emit = |event: SearchEvent| {
                let _ = tx.send(event);
            };
            let _ = lumen_workspace::search::run_search(
                &worker_root,
                &options,
                SearchBackend::Auto,
                &worker_cancel,
                &mut emit,
            );
        }));
        self.files.search_panel.job = Some(SearchJob { rx, cancel, root });
    }

    /// Say in the status line why the query cannot be used.
    fn report_invalid_pattern(&mut self, error: &str) {
        self.status = StatusMessage::error(lumen_i18n::tr_with(
            "editor_files.search.invalid_pattern",
            &[("error", &lumen_i18n::error_text::localize(error))],
        ));
    }

    fn cancel_search_job(&mut self) {
        if let Some(job) = self.files.search_panel.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Stop the running scan, keeping the matches that already streamed in.
    pub fn search_cancel(&mut self) {
        let was_running =
            self.files.search_panel.job.is_some() || self.files.search_panel.scheduled.is_some();
        self.files.search_panel.scheduled = None;
        self.cancel_search_job();
        if was_running {
            self.files.search_panel.phase = SearchPhase::Cancelled;
            let matches = self.files.search_panel.match_count();
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.search_cancelled_matches_arg0",
                &[
                    (
                        "matches",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&matches)),
                    ),
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(match_word(matches)))),
                    ),
                ],
            ));
        }
    }

    /// Clear the query, results and notices. Keeps the toggles, globs, replacement, undo
    /// checkpoint and a replace run in flight, so a running write is never orphaned.
    pub fn search_clear(&mut self) {
        self.files.search_panel.scheduled = None;
        self.cancel_search_job();
        let previous = std::mem::take(&mut self.files.search_panel);
        self.files.search_panel = SearchPanel {
            include: previous.include,
            exclude: previous.exclude,
            replacement: previous.replacement,
            case_sensitive: previous.case_sensitive,
            whole_word: previous.whole_word,
            use_regex: previous.use_regex,
            structural: previous.structural,
            replace_open: previous.replace_open,
            preview: previous.preview,
            checkpoint: previous.checkpoint,
            replace_job: previous.replace_job,
            ..SearchPanel::default()
        };
        self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
    }

    /// Drain the scan channel and any replacement job; `true` when anything changed.
    pub(crate) fn poll_search_panel(&mut self) -> bool {
        let mut changed = self.start_due_search();
        changed |= self.poll_search_results();
        changed |= self.poll_search_replace();
        changed
    }

    /// Start the debounced scan once its quiet period has passed.
    fn start_due_search(&mut self) -> bool {
        let Some(due) = self.files.search_panel.scheduled else {
            return false;
        };
        if self.store.clock.now() < due {
            return false;
        }
        self.files.search_panel.scheduled = None;
        let query = self.files.search_panel.query.text().trim().to_owned();
        if query.is_empty() {
            self.files.search_panel.phase = SearchPhase::Idle;
        } else {
            self.start_search_scan();
        }
        true
    }

    fn poll_search_results(&mut self) -> bool {
        let Some(job) = self.files.search_panel.job.as_ref() else {
            return false;
        };
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match job.rx.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        let job_root = job.root.clone();
        let mut finished: Option<SearchDone> = None;
        let mut changed = false;
        for event in events {
            match event {
                SearchEvent::Matches { path, matches } => {
                    merge_chunk(&mut self.files.search_panel.results, path, matches);
                    self.files.search_panel.bump_layout();
                    changed = true;
                }
                SearchEvent::Done(done) => finished = Some(done),
            }
        }
        if let Some(done) = finished {
            self.files.search_panel.job = None;
            changed |= self.finish_search(done, &job_root);
        } else if disconnected {
            self.files.search_panel.job = None;
            changed |= self.finish_search(
                SearchDone {
                    engine: SearchEngineKind::Walker,
                    truncated: false,
                    error: Some("Search stopped unexpectedly".to_owned()),
                },
                &job_root,
            );
        }
        changed
    }

    fn finish_search(&mut self, done: SearchDone, job_root: &std::path::Path) -> bool {
        let current =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if current != job_root {
            self.files.search_panel.results.clear();
            self.files.search_panel.collapsed.clear();
            self.files.search_panel.summary = None;
            self.files.search_panel.phase = SearchPhase::Idle;
            self.files.search_panel.active = None;
            self.files.search_panel.bump_layout();
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.search_discarded_workspace_changed",
            ));
            return true;
        }
        if let Some(error) = done.error.clone() {
            self.files.search_panel.phase = SearchPhase::Error(error.clone());
            self.files.search_panel.summary = Some(done);
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.search_failed_error",
                &[(
                    "error",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                )],
            ));
        } else {
            // The panel's summary line reports counts; the status line is left to replace/undo
            // results and explicit commands so a finished refresh does not overwrite them.
            self.files.search_panel.phase = SearchPhase::Done;
            self.files.search_panel.summary = Some(done);
        }
        true
    }

    /// The visible rows of the result list: file headers with their matches.
    pub fn search_rows(&self) -> Vec<SearchRow<'_>> {
        let mut rows = Vec::new();
        for file in &self.files.search_panel.results {
            let collapsed = self.files.search_panel.collapsed.contains(&file.path);
            rows.push(SearchRow::File {
                path: &file.path,
                count: file.matches.len(),
                collapsed,
            });
            if !collapsed {
                for m in &file.matches {
                    rows.push(SearchRow::Match {
                        path: &file.path,
                        m,
                    });
                }
            }
        }
        rows
    }

    /// Collapse or expand one file group.
    pub fn search_toggle_file(&mut self, path: &str) {
        if !self.files.search_panel.collapsed.remove(path) {
            self.files.search_panel.collapsed.insert(path.to_owned());
        }
        self.files.search_panel.bump_layout();
    }

    /// Whether a match is the highlighted row.
    pub fn search_is_active(&self, path: &str, line: u32, column: u32) -> bool {
        self.files
            .search_panel
            .active
            .as_ref()
            .is_some_and(|active| {
                active.path == path && active.line == line && active.column == column
            })
    }

    /// Highlight a match and open its file at the line.
    pub fn search_open_match(&mut self, path: &str, line: u32, column: u32) {
        self.files.search_panel.active = Some(ActiveMatch {
            path: path.to_owned(),
            line,
            column,
        });
        self.open_file(&format!("{path}:{line}"));
    }

    /// Open the highlighted match (or the first match when none is highlighted).
    pub fn search_open_active(&mut self) {
        let target = self.files.search_panel.active.clone().or_else(|| {
            self.files.search_panel.results.first().and_then(|file| {
                file.matches.first().map(|m| ActiveMatch {
                    path: file.path.clone(),
                    line: m.line,
                    column: m.column,
                })
            })
        });
        if let Some(active) = target {
            self.search_open_match(&active.path, active.line, active.column);
        }
    }

    /// Move the highlight by `delta` matches in list order (clamped, no wrap past the ends).
    pub fn search_move_active(&mut self, delta: isize) {
        let flat: Vec<ActiveMatch> = self
            .files
            .search_panel
            .results
            .iter()
            .flat_map(|file| {
                file.matches.iter().map(|m| ActiveMatch {
                    path: file.path.clone(),
                    line: m.line,
                    column: m.column,
                })
            })
            .collect();
        if flat.is_empty() {
            return;
        }
        let current = self.files.search_panel.active.as_ref().and_then(|active| {
            flat.iter().position(|item| {
                item.path == active.path && item.line == active.line && item.column == active.column
            })
        });
        let next = match current {
            Some(index) => {
                let index = index as isize + delta;
                index.clamp(0, flat.len() as isize - 1) as usize
            }
            None if delta < 0 => flat.len() - 1,
            None => 0,
        };
        let active = flat[next].clone();
        let line_offset = self
            .files
            .search_panel
            .results
            .iter()
            .take_while(|file| file.path != active.path)
            .map(|file| {
                let collapsed = self.files.search_panel.collapsed.contains(&file.path);
                26.0 + if collapsed {
                    0.0
                } else {
                    file.matches.len() as f32 * 22.0
                }
            })
            .sum::<f32>();
        self.files.search_panel.scroll = (line_offset - 60.0).max(0.0);
        self.files.search_panel.active = Some(active);
    }

    /// Scroll the panel list by a wheel delta.
    pub(crate) fn search_wheel(&mut self, delta: f32) -> bool {
        if !self.layout.inspector_open
            || self.inspector_tab() != InspectorTab::Search
            || self.preview.viewer.is_some()
        {
            return false;
        }
        let (content, view) = self.files.search_panel.extent.get();
        let max = (content - view).max(0.0);
        self.files.search_panel.scroll = (self.files.search_panel.scroll - delta).clamp(0.0, max);
        true
    }

    /// The content and viewport height the panel list reported, for tests and scrolling.
    pub fn report_search_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && view_h > 0.0 {
            self.files.search_panel.extent.set((content_h, view_h));
        }
    }

    /// Total height of the result rows, cached per layout revision so the view does not walk
    /// every match and re-run the replacement preview check on each frame.
    #[must_use]
    pub fn search_content_height(&self) -> f32 {
        let panel = &self.files.search_panel;
        let rev = panel.layout_rev.get();
        if let Some((cached_rev, height)) = *panel.height_cache.borrow()
            && cached_rev == rev
        {
            return height;
        }
        let preview_on = panel.preview && panel.replace_open;
        let mut total = 0.0_f32;
        for file in &panel.results {
            total += 26.0;
            if panel.collapsed.contains(&file.path) {
                continue;
            }
            for m in &file.matches {
                total += 24.0;
                if preview_on && self.search_preview_for(m).is_some() {
                    total += 18.0;
                }
            }
        }
        *panel.height_cache.borrow_mut() = Some((rev, total));
        total
    }
}

fn merge_chunk(results: &mut Vec<SearchFileResult>, path: String, mut matches: Vec<SearchMatch>) {
    if matches.is_empty() {
        return;
    }
    matches.sort_by_key(|m| (m.line, m.column, m.match_length));
    match results.binary_search_by(|file| file.path.as_str().cmp(path.as_str())) {
        Ok(index) => {
            if let Some(file) = results.get_mut(index) {
                let existing = std::mem::take(&mut file.matches);
                let mut merged = Vec::with_capacity(existing.len() + matches.len());
                let (mut left, mut right) = (
                    existing.into_iter().peekable(),
                    matches.into_iter().peekable(),
                );
                loop {
                    match (left.peek(), right.peek()) {
                        (Some(a), Some(b)) => {
                            let ka = (a.line, a.column, a.match_length);
                            let kb = (b.line, b.column, b.match_length);
                            if ka <= kb {
                                if let Some(item) = left.next() {
                                    merged.push(item);
                                }
                            } else if let Some(item) = right.next() {
                                merged.push(item);
                            }
                        }
                        (Some(_), None) => {
                            if let Some(item) = left.next() {
                                merged.push(item);
                            }
                        }
                        (None, Some(_)) => {
                            if let Some(item) = right.next() {
                                merged.push(item);
                            }
                        }
                        (None, None) => break,
                    }
                }
                file.matches = merged;
            }
        }
        Err(index) => {
            results.insert(index, SearchFileResult { path, matches });
        }
    }
}
