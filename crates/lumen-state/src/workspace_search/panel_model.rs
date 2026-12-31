//! The search panel model: phases, rows and the job handle.

use super::*;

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

/// Identity of the highlighted match (`path` + 1-based line and column).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMatch {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

pub(crate) struct SearchJob {
    pub(super) rx: Receiver<SearchEvent>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) root: PathBuf,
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
    pub(super) layout_rev: Cell<u64>,
    pub(super) height_cache: std::cell::RefCell<Option<(u64, f32)>>,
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
    pub(super) bad_pattern: bool,
    /// The compiled query behind the replacement preview, with the options it was made from.
    pub(super) preview_pattern: std::cell::RefCell<Option<(SearchOptions, Option<LinePattern>)>>,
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
    #[cfg(test)]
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
