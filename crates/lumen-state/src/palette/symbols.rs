//! Workspace symbol search in the quick picker.

use super::*;

/// `#` workspace symbol search running off the UI thread.
pub(in super::super) struct QuickSymbolJob {
    pub(in super::super) job: Job<
        Result<Vec<lumen_workspace::quick::SymbolHit>, lumen_workspace::quick::SymbolSearchError>,
    >,
    pub(in super::super) root: PathBuf,
    pub(in super::super) query: String,
}

impl State {
    /// True while Quick Open is in `#symbol` mode.
    pub fn quick_symbol_mode(&self) -> bool {
        self.palette.picker_query.trim_start().starts_with('#')
    }

    /// The symbol query without the leading `#`.
    pub(super) fn quick_symbol_query(&self) -> String {
        self.palette
            .picker_query
            .trim_start()
            .strip_prefix('#')
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    /// True while the `#symbol` search is running.
    pub fn quick_symbol_loading(&self) -> bool {
        self.palette.quick_symbol_loading
    }

    /// Error of the last `#symbol` search, if it failed.
    pub fn quick_symbol_error(&self) -> Option<&lumen_workspace::quick::SymbolSearchError> {
        self.palette.quick_symbol_error.as_ref()
    }

    /// Whether the last symbol search failed because ripgrep is not installed.
    pub fn quick_symbol_missing_rg(&self) -> bool {
        matches!(
            self.palette.quick_symbol_error,
            Some(lumen_workspace::quick::SymbolSearchError::MissingRipgrep)
        )
    }

    /// Human-readable error of the last symbol search (empty while none).
    pub fn quick_symbol_error_message(&self) -> Option<String> {
        self.palette
            .quick_symbol_error
            .as_ref()
            .map(|error| match error {
                lumen_workspace::quick::SymbolSearchError::MissingRipgrep => {
                    lumen_i18n::tr("korean.palette.ripgrep_is_not_installed")
                }
                lumen_workspace::quick::SymbolSearchError::Failed(message) => {
                    lumen_i18n::error_text::localize(message)
                }
            })
    }

    /// Result rows of the `#symbol` search.
    pub fn quick_symbol_results(&self) -> &[lumen_workspace::quick::SymbolHit] {
        &self.palette.quick_symbols
    }

    /// Retry the `#symbol` search (the error/install guidance row's Retry action).
    pub fn quick_symbol_retry(&mut self) {
        if !self.quick_symbol_mode() {
            return;
        }
        self.palette.quick_symbol_job = None;
        self.palette.quick_symbol_loading = false;
        self.palette.quick_symbol_error = None;
        self.palette.quick_symbols.clear();
        self.refresh_picker_results();
    }

    pub(super) fn start_quick_symbol_job(&mut self, root: &Path, query: &str) {
        let worker_root = root.to_path_buf();
        let worker_query = query.to_owned();
        self.palette.quick_symbol_loading = true;
        self.palette.quick_symbol_error = None;
        self.palette.quick_symbols.clear();
        self.palette.quick_symbol_job = Some(QuickSymbolJob {
            job: Job::spawn(move || {
                lumen_workspace::quick::search_symbols(&worker_root, &worker_query)
            }),
            root: root.to_path_buf(),
            query: query.to_owned(),
        });
    }
}
