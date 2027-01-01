//! In-app editor: edit mode, undo/redo, vim keys, format and save.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::jobs::Job;
use lumen_core::textfield::{TextField, boundary, code};

use crate::State;
use crate::files::path_label;
use crate::status::StatusMessage;

pub(crate) mod bg_autosave;
mod centre;
mod compare;
pub(crate) mod debug;
mod decor;
mod edits;
mod find;
mod format;
mod image_facts;
mod inlay_hints;
mod intel;
mod keys;
mod limits;
mod line_url;
pub(crate) mod lsp_agent;
mod lsp_edit;
mod lsp_menu;
mod lsp_navigation;
mod lsp_servers;
mod md_front;
mod media;
mod minimap;
pub use media::{ImageView, ImageZoom, MAX_IMAGE_ZOOM, MIN_IMAGE_ZOOM};
pub(crate) use minimap::MINIMAP_STRIPS;
pub use table_ui::CellEditView;
mod exit;
pub(crate) mod multi;
mod outline;
mod pointer;
mod problems;
pub(crate) mod recovery;
#[cfg(test)]
mod reopen_tests;
mod save;
mod save_queue;
mod semantic_tokens;
mod split_edit;
mod status;
mod table_edit;
mod table_ui;
mod table_view;
mod tabs;
mod turn_save;
mod vim;

pub use debug::{
    BpRow, Category, ConsoleLine, DebugView, Frame, Phase, Section, ThreadRow, VarRow, WatchRow,
};
pub use decor::{
    EDITOR_BAR_H, EDITOR_FOOTER_H, EditorDecor, EditorFooter, LineSpan, PROBLEM_ROW_H,
    PROBLEM_ROWS, Squiggle,
};
pub use find::{BarAction, BarField, BarKind, BarView, EDITOR_BAR_ERROR_H, EditorBar};
pub use inlay_hints::InlayHintSpan;
pub use intel::{COMPLETION_ROWS, CompletionRow, CompletionView, HoverPopup, ProblemRow};
pub use lsp_menu::{LspMenuRow, LspMenuView, MENU_ROWS, SignaturePopup};
pub(crate) use lsp_servers::plan_serves;
pub use lumen_editor::lsp::markdown::{
    Block as MdBlock, Line as MdLine, LineKind as MdLineKind, Span as MdSpan, Style as MdStyle,
    layout as layout_markdown,
};
use lumen_editor::metrics::{EditorMetrics, editor_plain_lines};
pub use outline::{SymbolPicker, SymbolRow};
pub(crate) use save_queue::SaveWait;
pub use semantic_tokens::{SemanticClass, SemanticSpan};
pub use status::EditorStatusPicker;
#[cfg(all(test, unix))]
pub(crate) use tabs::TAB_TEXT_LIMIT;
pub use tabs::{EditorTabInfo, SplitView};
pub(crate) use tabs::{OpenBufferRecord, SplitRecord, StashedBuffer};

/// Largest file the in-app editor opens or reloads; bigger ones stay read-only in the viewer.
const EDITOR_MAX_BYTES: usize = lumen_editor::limits::EDIT_MAX_BYTES;
/// Notebooks carry their pictures inline, so they are larger than source files.
pub(crate) const NOTEBOOK_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Largest file the editor opens at `path`.
fn editor_limit(path: &str) -> usize {
    if path.to_ascii_lowercase().ends_with(".ipynb") {
        NOTEBOOK_MAX_BYTES
    } else {
        EDITOR_MAX_BYTES
    }
}

/// Formatter / language-server start-up and request timeout.
pub(super) const TOOL_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) type FormatResult = Result<Option<String>, String>;

pub(super) type FormatRunner =
    fn(&lumen_common::sandbox::Tools, &Path, &str, Duration) -> FormatResult;

/// External formatter run off the UI thread on a snapshot of the editor buffer.
pub(super) struct FormatJob {
    pub(super) job: Job<FormatResult>,
    pub(super) path: String,
    /// Absolute path of that buffer; survives a workspace switch.
    pub(super) target: PathBuf,
    /// Buffer the formatter was given; a result only applies while the buffer still equals it.
    pub(super) text: String,
    /// `Some(force)` when the format was started by a save that must follow it.
    pub(super) save_after: Option<bool>,
}

pub(super) fn language_id_for_path(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == "dockerfile" || name.starts_with("dockerfile.") {
        return "dockerfile";
    }
    if name == "makefile" || name == "gnumakefile" {
        return "makefile";
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyw" => "python",
        "go" => "go",
        "json" | "jsonc" | "json5" => "json",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "rb" | "rake" | "gemspec" => "ruby",
        "php" => "php",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "sh" | "bash" | "zsh" => "shellscript",
        "yaml" | "yml" => "yaml",
        "sql" => "sql",
        "lua" => "lua",
        "hs" => "haskell",
        "ini" | "cfg" | "conf" | "properties" => "ini",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" | "sass" => "scss",
        "xml" | "svg" => "xml",
        "pl" | "pm" => "perl",
        "r" => "r",
        "ex" | "exs" => "elixir",
        _ => "plaintext",
    }
}

pub(super) fn hex_dump(bytes: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    for (row, chunk) in bytes.chunks(16).enumerate() {
        let mut hex = String::new();
        let mut ascii = String::new();
        for byte in chunk {
            let _ = write!(hex, "{byte:02x} ");
            ascii.push(if byte.is_ascii_graphic() || *byte == b' ' {
                char::from(*byte)
            } else {
                '.'
            });
        }
        lines.push(format!("{:08x}  {hex:<48} |{ascii}|", row * 16));
    }
    if lines.is_empty() {
        lines.push(lumen_i18n::tr("korean.msg.empty_file"));
    }
    lines
}

impl State {
    // ---- buffer editing through the shared text field -----------------------------------------

    /// Run `edit` on the editor buffer with the text lent to the shared [`TextField`]. Keeps the
    /// viewer rows, dirty flag, selection anchor, LSP and scroll in step. `None` without an editor.
    pub(super) fn edit_buffer<R>(&mut self, edit: impl FnOnce(&mut TextField) -> R) -> Option<R> {
        let editor = self.code.editor.as_mut()?;
        let mut field = std::mem::take(&mut self.code.tools.field);
        // The buffer keeps the one history; the field only reports what it changed.
        field.journal_edits();
        field.swap_in(std::mem::take(&mut editor.text), editor.cursor);
        let rev = field.revision();
        let caret = field.caret();
        let anchor = field.anchor();
        let out = edit(&mut field);
        let changed = field.revision() != rev;
        let moved = field.caret() != caret;
        // A caret or selection that moved ends the typing run.
        if !changed && (moved || field.anchor() != anchor) {
            editor.history.break_run();
        }
        for edit in field.take_journal() {
            editor.history.record_field(edit);
        }
        editor.anchor = field.anchor();
        let (text, caret) = field.swap_out();
        editor.text = text;
        editor.cursor = caret;
        if changed {
            editor.dirty = editor.text != editor.original_text;
            self.code.tools.multi.clear();
        }
        self.code.tools.field = field;
        if changed && self.code.editor.as_ref().is_some_and(|editor| editor.dirty) {
            self.promote_preview_active();
        }
        self.sync_editor_view(changed);
        if changed || moved {
            self.ensure_editor_caret_visible();
            self.split_follow_caret();
        }
        Some(out)
    }

    /// Every indentation fold block of the open file (or viewer), outermost and nested, for the
    /// view's gutter markers. Empty in Vim mode, which has its own manual folds.
    pub fn editor_fold_ranges(&self) -> Vec<(usize, usize)> {
        self.editor_fold_ranges_shared().to_vec()
    }

    /// The same ranges without copying them, sorted by first line.
    pub fn editor_fold_ranges_shared(&self) -> std::sync::Arc<[(usize, usize)]> {
        if self.code.edit_mode && self.code.vim_mode {
            return std::sync::Arc::default();
        }
        // Folding reads every line after an edit.
        let Some(viewer) = self.preview.viewer.as_ref().filter(|_| !self.large_file()) else {
            return std::sync::Arc::default();
        };
        let tab_width = self.code.tools.indent.width(4).max(1);
        let line_count = viewer.lines.len();
        let mut cache = self.code.tools.fold_cache.borrow_mut();
        if let Some((path, rev, lines, width)) = cache.key.as_ref()
            && *path == viewer.path
            && *rev == viewer.rev
            && *lines == line_count
            && *width == tab_width
        {
            return std::sync::Arc::clone(&cache.ranges);
        }
        let language = language_id_for_path(Path::new(&viewer.path));
        let mut ranges = cache.scanner.ranges(language, &viewer.lines, tab_width);
        ranges.sort_unstable();
        cache.ranges = ranges.into();
        cache.key = Some((viewer.path.clone(), viewer.rev, line_count, tab_width));
        std::sync::Arc::clone(&cache.ranges)
    }

    /// Fold or unfold the indentation block starting on `line` (0-based).
    pub fn toggle_fold(&mut self, line: usize) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return;
        };
        let path = viewer.path.clone();
        let tab_width = self.code.tools.indent.width(4).max(1);
        let language = language_id_for_path(Path::new(&viewer.path));
        let _ = (language, tab_width);
        let ranges = self.editor_fold_ranges();
        if ranges.iter().all(|(first, _)| *first != line) {
            return;
        }
        if self.code.tools.fold_path != path {
            self.code.tools.folded_lines.clear();
            self.code.tools.fold_path = path;
        }
        if let Some(pos) = self
            .code
            .tools
            .folded_lines
            .iter()
            .position(|start| *start == line)
        {
            self.code.tools.folded_lines.remove(pos);
        } else {
            self.code.tools.folded_lines.push(line);
            self.code.tools.folded_lines.sort_unstable();
        }
        self.code.tools.bracket_cache.set(None);
    }

    /// Forget everything tied to the buffer that was open. Its undo history lives on the
    /// buffer itself and goes with it.
    pub(super) fn clear_editor_history(&mut self) {
        self.code.tools.field = TextField::default();
        self.code.tools.vim.reset_history();
        self.code.tools.multi.clear();
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
        self.code.tools.bar = None;
        self.code.tools.vim_marks.clear();
        self.code.tools.metrics = std::cell::RefCell::new(EditorMetrics::default());
        self.code.tools.vim_message = None;
        self.code.tools.prompt = None;
        self.code.tools.after_save = None;
        if let Some(editor) = self.code.editor.as_mut() {
            editor.anchor = None;
        }
    }

    /// Index the lines of `text`, the open buffer, unless this revision is indexed.
    pub(super) fn sync_line_index(&self, text: &str) {
        let rev = self.code.tools.text_rev;
        // A caller that holds the index shared has already synced it.
        if self.code.tools.metrics.borrow().editor_rev() == Some(rev) {
            return;
        }
        let mut metrics = self.code.tools.metrics.borrow_mut();
        if metrics.editor_rev() != Some(rev) {
            let max_chars = metrics.max_chars();
            metrics.rebuild_from_text(rev, text, max_chars);
        }
    }

    /// Rebuild the viewer rows from the buffer and refresh status and language server.
    fn sync_editor_view(&mut self, text_changed: bool) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let dirty = editor.dirty;
        let path = editor.path.clone();
        if text_changed {
            self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
            self.code.tools.folded_lines.clear();
            let size = editor.text.len() as u64;
            if let Some(viewer) = self.preview.viewer.as_mut() {
                let text = &editor.text;
                let splice = lumen_editor::metrics::sync_plain_lines(
                    std::sync::Arc::make_mut(&mut viewer.lines),
                    text,
                );
                viewer.size = size;
                if let Some(splice) = splice {
                    self.code.tools.metrics.borrow_mut().apply_editor(
                        self.code.tools.text_rev,
                        text,
                        &viewer.lines,
                        splice,
                    );
                }
                viewer.rev = viewer.rev.wrapping_add(1);
            }
            self.notify_lsp_editor(&path);
        }
        self.status = StatusMessage::from(if dirty {
            lumen_i18n::tr_args(
                "state.msg.editing_path_unsaved",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                )],
            )
        } else {
            lumen_i18n::tr_args(
                "state.msg.editing_path",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                )],
            )
        });
    }

    /// Scroll the inspector so the caret's row is visible (rows wrap like the view's).
    fn ensure_editor_caret_visible(&mut self) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let top = {
            let mut metrics = self.code.tools.metrics.borrow_mut();
            if metrics.editor_rev() != Some(self.code.tools.text_rev) {
                let max_chars = metrics.max_chars();
                metrics.rebuild_from_text(self.code.tools.text_rev, &editor.text, max_chars);
            }
            let max_chars = metrics.max_chars();
            if max_chars == 0 {
                return;
            }
            let caret = boundary::floor(&editor.text, editor.cursor);
            let line_index = metrics.line_of(caret);
            let line_start = metrics.line_start(line_index);
            let line_end = metrics
                .line_start(line_index + 1)
                .saturating_sub(1)
                .max(line_start)
                .min(editor.text.len());
            let col = editor.text[line_start..caret].chars().count();
            let line = editor.text[line_start..line_end]
                .strip_suffix('\r')
                .unwrap_or(&editor.text[line_start..line_end]);
            let caret_row = code::wrap_code_ranges(line, max_chars)
                .iter()
                .position(|&(start, end)| {
                    col >= start && col <= end && (col < end || end == line.chars().count())
                })
                .unwrap_or(0);
            (metrics.row_of_line(line_index) + caret_row) as f32 * self.editor_row_height()
        };
        let row_h = self.editor_row_height();
        // The height the view laid out; a guess from the window until the first frame.
        let view_h = self.viewer_view_height().unwrap_or_else(|| {
            (self.layout.viewport.1
                - lumen_core::layout::APP_HEADER_H
                - self.status_bar_h()
                - 75.0
                - 16.0
                - 6.0
                - self.editor_chrome_height())
            .max(80.0)
        });
        if top < self.preview.viewer_scroll {
            self.preview.viewer_scroll = top;
        } else if top + row_h > self.preview.viewer_scroll + view_h {
            self.preview.viewer_scroll = top + row_h - view_h;
        }
    }

    /// Caret and selection as (line, character column) pairs for the view to paint.
    pub fn editor_marks(&self) -> Option<EditorMarks> {
        if !self.code.edit_mode {
            return None;
        }
        let editor = self.code.editor.as_ref()?;
        let text = &editor.text;
        self.sync_line_index(text);
        let metrics = self.code.tools.metrics.borrow();
        let at = |offset: usize| {
            let offset = boundary::floor(text, offset);
            let line = metrics.line_of(offset);
            let start = metrics.line_start(line);
            (
                line,
                text.get(start..offset)
                    .map_or(0, |piece| piece.chars().count()),
            )
        };
        let caret = at(editor.cursor);
        let (vim_selection, block_caret) = if self.code.vim_mode {
            self.vim_marks_for_view()
        } else {
            (None, false)
        };
        let selection = vim_selection.or_else(|| {
            editor
                .anchor
                .filter(|a| *a != editor.cursor && *a <= text.len())
                .map(|anchor| {
                    let (a, b) = (at(anchor), caret);
                    if a <= b { (a, b) } else { (b, a) }
                })
        });
        let extra = self.editor_extra_carets();
        Some(EditorMarks {
            caret,
            selection,
            brackets: self.bracket_marks(),
            block_caret,
            extra,
        })
    }
}

/// One extra caret with its optional selection endpoints.
pub(crate) type CaretSpan = ((usize, usize), Option<((usize, usize), (usize, usize))>);

/// Caret and selection of the editor as (line, character column) pairs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorMarks {
    pub caret: (usize, usize),
    /// Ordered selection endpoints.
    pub selection: Option<((usize, usize), (usize, usize))>,
    /// The bracket pair next to the caret as (line, column) of both brackets.
    pub brackets: Option<((usize, usize), (usize, usize))>,
    /// Vim's Normal and Visual modes draw the caret as a block over the character.
    pub block_caret: bool,
    /// Extra multi-cursor carets and selections as (caret, selection) line/column pairs.
    pub extra: Vec<CaretSpan>,
}

/// What a dirty or conflicting editor is waiting for the user to decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditPrompt {
    /// Unsaved edits stand in the way of `PendingAction`.
    Unsaved(PendingAction),
    /// The file changed on disk since it was opened.
    Conflict,
    /// The file has no write permission.
    ReadOnly,
    /// The old text cannot be kept while the file is rewritten.
    NoSafetyCopy,
}

/// What the user was doing when unsaved edits interrupted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingAction {
    /// Open this file (raw path, possibly with a line suffix).
    Open(String),
    /// Go back to the file list.
    CloseViewer,
    /// Leave edit mode (Esc).
    LeaveEdit,
    /// Close the editor buffer at this tab index.
    CloseTab(usize),
}

impl PendingAction {
    /// Short phrase for the banner: what the Save/Discard answers lead to.
    pub fn label(&self) -> String {
        match self {
            Self::Open(path) => format!("open {}", path_label(path)),
            Self::CloseViewer => "go back".to_owned(),
            Self::LeaveEdit => "leave".to_owned(),
            Self::CloseTab(_) => "close the buffer".to_owned(),
        }
    }
}

/// An answer to an [`EditPrompt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptChoice {
    Save,
    Discard,
    Cancel,
    Overwrite,
    Reload,
    /// Open the buffer-against-disk diff; the conflict prompt stays open.
    Compare,
}

/// Editor helpers: vim state, language server, formatter and the text field with its history.
/// Cached bracket pair: ((caret, text revision), pair).
type BracketCache = ((usize, u64), Option<((usize, usize), (usize, usize))>);

/// Fold ranges of the open buffer and the per-line scan they are rebuilt from after an edit.
#[derive(Default)]
pub(crate) struct FoldCache {
    scanner: lumen_editor::fold::FoldScanner,
    /// What `ranges` was built for: (path, viewer revision, line count, tab width).
    key: Option<(String, u64, usize, usize)>,
    ranges: std::sync::Arc<[(usize, usize)]>,
}

impl FoldCache {
    /// Rebuild at the next look; lines the scan already knows are still reused.
    pub(super) fn forget(&mut self) {
        self.key = None;
    }
}

/// A caret position the editor can return to: a workspace-relative path and a byte offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NavPoint {
    pub(crate) path: String,
    pub(crate) offset: usize,
}

pub(crate) struct EditorToolsState {
    /// The press being handled held Cmd (Ctrl elsewhere): a click that goes to the definition.
    pub(crate) cmd_click: bool,
    /// The press being handled held Alt: a click that adds an edit cursor.
    pub(crate) alt_click: bool,
    /// The press being handled held Shift: range selection for multi-select lists.
    pub(crate) shift_click: bool,
    /// Bracket pair next to the caret, cached per (caret, text revision).
    pub(crate) bracket_cache: std::cell::Cell<Option<BracketCache>>,
    pub(crate) long_line: limits::LongLineCache,
    /// `(path, viewer revision, facts)` of the shown image: reading them is not per-frame work.
    pub(crate) image_info: image_facts::ImageInfoCache,
    /// Command of the connected language server.
    pub(crate) lsp_command: Option<String>,
    /// How the connected server counts positions.
    pub(crate) lsp_encoding: lumen_editor::lsp::PositionEncoding,
    /// Find / replace / go-to-line bar while open.
    pub(crate) bar: Option<EditorBar>,
    pub(crate) last_query: String,
    pub(crate) last_replacement: String,
    pub(crate) last_find_options: lumen_editor::search::FindOptions,
    pub(crate) matches: find::SharedMatches,
    /// Counter bumped by every change of the buffer text; keys caches.
    pub(crate) text_rev: u64,
    /// Line starts and wrapped rows of the open buffer / viewer at the current width.
    pub(crate) metrics: std::cell::RefCell<EditorMetrics>,
    pub(crate) indent: lumen_editor::indent::IndentStyle,
    pub(crate) last_edit: Option<std::time::Instant>,
    pub(crate) disk_checked: Option<std::time::Instant>,
    /// Last disk stamp seen for the read-only viewer: `(path, len, mtime)`.
    pub(crate) viewer_disk: Option<(String, u64, Option<std::time::SystemTime>)>,
    pub(crate) vim: lumen_editor::vim::Vim,
    /// Marks (`ma`, `'<`) the engine set; they follow the text between keys.
    pub(crate) vim_marks: lumen_editor::vim::Marks,
    /// What the engine last said (`3 fewer lines`, `E486: ...`).
    pub(crate) vim_message: Option<String>,
    pub(crate) lsp: Option<lumen_editor::lsp::Session>,
    pub(crate) lsp_plan: Option<crate::lsp::LspPlan>,
    pub(crate) lsp_backoff: lumen_editor::lsp::Backoff,
    /// Start the server for a file's language when the editor opens it (the desktop app does;
    /// headless and test states only start one on request).
    pub(crate) lsp_auto: bool,
    /// Test hook: the server to use for any language instead of looking one up on PATH.
    pub(crate) lsp_override: Option<crate::lsp::LspPlan>,
    /// `/lsp stop` was used: no automatic start until `/lsp start`.
    pub(crate) lsp_disabled: bool,
    /// Why there is no server (not installed, crashed ...), shown in the footer.
    pub(crate) lsp_note: Option<String>,
    /// Programs of the project that wait for the user's trust.
    pub(crate) trust: crate::tool_trust::ToolTrust,
    pub(crate) fetch: crate::tool_fetch::ToolFetch,
    pub(crate) lsp_caps: Option<lumen_editor::lsp::ServerCaps>,
    /// Whether the server is still loading its workspace, judged from its answers.
    pub(crate) lsp_load: intel::LspLoad,
    pub(crate) lsp_reopen: Vec<(PathBuf, String, String)>,
    pub(crate) hover: Option<HoverPopup>,
    pub(crate) completion: Option<intel::CompletionState>,
    pub(crate) lsp_format_wait: Option<intel::FormatWait>,
    /// Menu, signature popup, running edit and parked servers of the extra language features.
    pub(crate) lsp_x: lsp_menu::LspExtras,
    pub(crate) problems_open: bool,
    /// Cached open fold ranges.
    pub(crate) fold_cache: std::cell::RefCell<FoldCache>,
    /// Closed indentation folds (0-based line starts) for `fold_path`.
    pub(crate) folded_lines: Vec<usize>,
    /// File the closed folds belong to.
    pub(crate) fold_path: String,
    /// A jump to another file keeps editing there.
    pub(crate) reenter_edit: bool,
    pub(crate) goto_after_open: Option<(u32, u32)>,
    /// Caret byte offset to restore after a navigate back/forward opened another file.
    pub(crate) nav_offset_after_open: Option<usize>,
    /// IME composition text shown at the caret while a Korean/Japanese/Chinese syllable is open.
    pub(crate) preedit: String,
    /// Caret positions left by jumps (definition, symbol, outline), newest last.
    pub(crate) nav_back: Vec<NavPoint>,
    /// Positions Navigate Back stepped over, newest last.
    pub(crate) nav_forward: Vec<NavPoint>,
    pub(crate) field: TextField,
    pub(crate) prompt: Option<EditPrompt>,
    pub(crate) after_save: Option<PendingAction>,
    pub(crate) format_job: Option<FormatJob>,
    /// Path and text the user had typed before a format-on-save rewrote the buffer.
    pub(crate) typed_before_format: Option<(String, String)>,
    /// A large-buffer save running on a worker thread.
    pub(crate) save_job: Option<save_queue::SaveFlight>,
    /// What the quit guard decided about unsaved buffers.
    pub(crate) exit: exit::ExitGuard,
    /// Copies of unsaved buffers and those found from a window that is gone.
    pub(crate) recovery: recovery::Recovery,
    /// The Markdown preview's front-matter card shows its fields.
    pub(crate) md_front_open: bool,
    pub(crate) lsp_job: Option<crate::lsp::LspJob>,
    /// Turns waiting for the servers' view of the files they wrote.
    pub(crate) agent_lsp: lsp_agent::AgentLsp,
    /// Breakpoints, the debug-adapter session and what the Debug panel shows.
    pub(crate) debug: debug::DebugState,
    pub(crate) format_runner: FormatRunner,
    pub(crate) tool_timeout: Duration,
    /// Open editor buffers, their tab order and the split pane.
    pub(crate) tabs: tabs::EditorTabs,
    /// Extra edit cursors and the column selection.
    pub(crate) multi: multi::MultiState,
    /// Go to Symbol picker and the cached outline scan.
    pub(crate) outline: outline::OutlineUi,
    /// Raw / table view state for JSON, CSV and TSV files.
    pub(crate) table: table_view::TableUi,
    /// Open status-segment picker (line ending, encoding or indentation).
    pub(crate) status_picker: Option<EditorStatusPicker>,
    /// PDF, media and Mermaid viewer state.
    pub(crate) ext: crate::viewer_ext::ViewerExt,
}

impl EditorToolsState {
    pub(crate) fn new() -> Self {
        Self {
            cmd_click: false,
            alt_click: false,
            shift_click: false,
            bracket_cache: std::cell::Cell::new(None),
            long_line: limits::LongLineCache::default(),
            image_info: image_facts::ImageInfoCache::default(),
            lsp_command: None,
            lsp_encoding: lumen_editor::lsp::PositionEncoding::default(),
            bar: None,
            last_query: String::new(),
            last_replacement: String::new(),
            last_find_options: lumen_editor::search::FindOptions::default(),
            matches: find::SharedMatches::default(),
            text_rev: 0,
            metrics: std::cell::RefCell::new(EditorMetrics::default()),
            indent: lumen_editor::indent::IndentStyle::Spaces(4),
            last_edit: None,
            disk_checked: None,
            viewer_disk: None,
            vim: lumen_editor::vim::Vim::new(),
            vim_marks: lumen_editor::vim::Marks::new(),
            vim_message: None,
            lsp: None,
            lsp_plan: None,
            lsp_backoff: lumen_editor::lsp::Backoff::default(),
            lsp_auto: false,
            lsp_override: None,
            agent_lsp: lsp_agent::AgentLsp::default(),
            lsp_disabled: false,
            lsp_note: None,
            trust: Default::default(),
            fetch: Default::default(),
            lsp_caps: None,
            lsp_load: intel::LspLoad::default(),
            lsp_reopen: Vec::new(),
            hover: None,
            completion: None,
            lsp_format_wait: None,
            lsp_x: lsp_menu::LspExtras::default(),
            problems_open: false,
            fold_cache: std::cell::RefCell::default(),
            folded_lines: Vec::new(),
            fold_path: String::new(),
            reenter_edit: false,
            exit: exit::ExitGuard::default(),
            recovery: recovery::Recovery::default(),
            goto_after_open: None,
            nav_offset_after_open: None,
            preedit: String::new(),
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            field: TextField::default(),
            prompt: None,
            after_save: None,
            format_job: None,
            typed_before_format: None,
            save_job: None,
            md_front_open: true,
            lsp_job: None,
            debug: debug::DebugState::default(),
            format_runner: lumen_editor::editor_tools::format_text,
            tool_timeout: TOOL_TIMEOUT,
            tabs: tabs::EditorTabs::default(),
            multi: multi::MultiState::default(),
            outline: outline::OutlineUi::default(),
            table: table_view::TableUi::default(),
            status_picker: None,
            ext: crate::viewer_ext::ViewerExt::default(),
        }
    }
}

/// How a test points the editor at a server binary (any language).
#[cfg(test)]
pub(crate) struct LspPlanForTests {
    pub(crate) binary: PathBuf,
    pub(crate) args: Vec<String>,
}

#[cfg(test)]
impl EditorToolsState {
    pub(crate) fn set_lsp_override(&mut self, plan: LspPlanForTests) {
        self.lsp_override = Some(crate::lsp::LspPlan {
            binary: plan.binary,
            args: plan.args,
            language: String::new(),
            label: "python3".into(),
        });
    }
}

#[cfg(test)]
impl State {
    /// Run a text-field edit on the buffer (moves the caret in tests).
    pub(crate) fn edit_buffer_for_test(&mut self, edit: impl FnOnce(&mut TextField)) {
        self.edit_buffer(edit);
    }
}
