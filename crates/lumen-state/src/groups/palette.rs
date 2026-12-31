//! Pickers, Quick Open and Jump, with their indexes and jobs.

use std::path::Path;
use std::path::PathBuf;

use crate::palette;
use crate::palette::QuickJob;
use crate::palette::ranker::Ranker;
use crate::palette_sources::JumpFilter;
use crate::types::JumpEntry;
use crate::types::PickerKind;

/// Pickers, Quick Open and Jump, with their indexes and jobs.
pub(crate) struct Palette {
    pub(crate) picker: PickerKind,
    pub(crate) picker_index: usize,
    pub(crate) quick_job: Option<QuickJob>,
    pub(crate) index_runner: fn(&Path) -> lumen_workspace::quick::QuickIndex,
    pub(crate) picker_query: String,
    /// Recently run palette command ids (newest first), for usage ordering.
    pub(crate) palette_recent: Vec<String>,
    pub(crate) quick_results: Vec<String>,
    /// `#` workspace symbol results for Quick Open.
    pub(crate) quick_symbols: Vec<lumen_workspace::quick::SymbolHit>,
    pub(crate) quick_symbol_loading: bool,
    pub(crate) quick_symbol_error: Option<lumen_workspace::quick::SymbolSearchError>,
    pub(crate) quick_symbol_job: Option<palette::QuickSymbolJob>,
    pub(crate) jump_results: Vec<JumpEntry>,
    pub(crate) jump_filter: JumpFilter,
    /// The Jump palette's Filter menu is open.
    pub(crate) jump_filter_open: bool,
    pub(crate) quick_index: std::sync::Arc<lumen_workspace::quick::QuickIndex>,
    /// The workspace root as the file system names it, for the folder it was asked for.
    pub(crate) root_cache: std::cell::RefCell<(PathBuf, PathBuf)>,
    pub(crate) quick_rank: Ranker,
    pub(crate) mention_rank: Ranker,
    pub(crate) omnibox_rank: Ranker,
    pub(crate) quick_root: Option<PathBuf>,
    pub(crate) quick_refresh_attempted: bool,
}

impl Palette {
    pub(crate) fn new() -> Self {
        Self {
            picker: PickerKind::None,
            picker_index: 0,
            quick_job: None,
            index_runner: lumen_workspace::quick::build_index,
            picker_query: String::new(),
            palette_recent: Vec::new(),
            quick_results: Vec::new(),
            quick_symbols: Vec::new(),
            quick_symbol_loading: false,
            quick_symbol_error: None,
            quick_symbol_job: None,
            jump_results: Vec::new(),
            jump_filter: JumpFilter::All,
            jump_filter_open: false,
            quick_index: std::sync::Arc::default(),
            root_cache: std::cell::RefCell::default(),
            quick_rank: Ranker::default(),
            mention_rank: Ranker::default(),
            omnibox_rank: Ranker::default(),
            quick_root: None,
            quick_refresh_attempted: false,
        }
    }

    /// Close the open picker and drop its query.
    pub(crate) fn close(&mut self) {
        self.picker = PickerKind::None;
        self.picker_query.clear();
    }

    /// Look for the Quick Open root again the next time it is needed.
    pub(crate) fn forget_quick_root(&mut self) {
        self.quick_root = None;
        self.quick_refresh_attempted = false;
    }
}
