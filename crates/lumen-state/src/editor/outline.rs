//! Go to Symbol in File (Cmd+Shift+O) and the viewer's breadcrumb trail. The connected language
//! server supplies document symbols while editing; otherwise the language-aware scan of
//! `lumen_editor::symbols` (the same language names the highlighter uses) is the fallback.

use lumen_core::textfield::boundary;
use lumen_editor::symbols::{
    OutlineSymbol, SymbolKind, SymbolScanner, breadcrumbs as symbol_trail, enclosing_symbol,
};

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// One row of the Go to Symbol picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolRow {
    pub label: String,
    pub detail: String,
    pub glyph: String,
    pub line: usize,
    pub column: usize,
}

/// The open Go to Symbol picker.
#[derive(Clone, Debug)]
pub struct SymbolPicker {
    pub query: String,
    pub index: usize,
    /// Every symbol of the file, in source order.
    pub all: Vec<SymbolRow>,
    /// Filtered rows, matching `query`.
    pub rows: Vec<SymbolRow>,
}

impl SymbolPicker {
    fn new(all: Vec<SymbolRow>) -> Self {
        let rows = all.clone();
        Self {
            query: String::new(),
            index: 0,
            all,
            rows,
        }
    }

    fn refilter(&mut self) {
        let query = self.query.to_lowercase();
        self.rows = self
            .all
            .iter()
            .filter(|row| {
                query.is_empty()
                    || row.label.to_lowercase().contains(&query)
                    || row.detail.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        self.index = 0;
    }
}

use std::sync::Arc;

struct OutlineCache {
    path: String,
    len: usize,
    /// (buffer revision, viewer revision) the symbols were scanned at.
    rev: (u64, u64),
    symbols: Arc<[OutlineSymbol]>,
}

/// Picker state and the cached outline scan of the open buffer.
#[derive(Default)]
pub(crate) struct OutlineUi {
    pub(crate) picker: Option<SymbolPicker>,
    cache: std::cell::RefCell<Option<OutlineCache>>,
    /// Per-line parse kept between edits.
    scanner: std::cell::RefCell<SymbolScanner>,
}

impl OutlineUi {
    /// Scan again at the next look; unchanged lines are still not parsed twice.
    pub(super) fn forget(&self) {
        self.cache.borrow_mut().take();
    }
}

/// Extension used for the outline scan of a path (`rs`, `md`, a file name like `Makefile`).
fn outline_lang(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.eq_ignore_ascii_case("makefile") || name.eq_ignore_ascii_case("gnumakefile") {
        return "makefile".to_owned();
    }
    if name.eq_ignore_ascii_case("dockerfile")
        || name.to_ascii_lowercase().starts_with("dockerfile.")
    {
        return "dockerfile".to_owned();
    }
    path.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn row_from_symbol(symbol: &OutlineSymbol) -> SymbolRow {
    SymbolRow {
        label: symbol.name.clone(),
        detail: if symbol.container.is_empty() {
            format!("{} · line {}", symbol.kind.label(), symbol.line + 1)
        } else {
            lumen_i18n::tr_with(
                "korean.msg.in_line",
                &[
                    ("a1", &symbol.kind.label()),
                    ("a2", &symbol.container),
                    ("a3", &(symbol.line + 1)),
                ],
            )
        },
        glyph: symbol.kind.glyph().to_owned(),
        line: symbol.line,
        column: symbol.column,
    }
}

/// The enclosing symbol pinned to the top of the viewer while its header is scrolled past.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickySymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
}

impl State {
    /// Shared outline symbols of the open buffer (scanner fallback), cached per path and text
    /// revision. Per-frame callers borrow the `Arc` instead of cloning the full symbol list.
    fn outline_symbols_arc(&self) -> Arc<[OutlineSymbol]> {
        // The outline reads every line after an edit.
        let Some(viewer) = self.preview.viewer.as_ref().filter(|_| !self.large_file()) else {
            return Arc::default();
        };
        let path = viewer.path.clone();
        let revision = (self.code.tools.text_rev, viewer.rev);
        let len = viewer.lines.len();
        {
            let cache = self.code.tools.outline.cache.borrow();
            if let Some(cached) = cache.as_ref()
                && cached.path == path
                && cached.rev == revision
                && cached.len == len
            {
                return Arc::clone(&cached.symbols);
            }
        }
        let symbols: Arc<[OutlineSymbol]> = self
            .code
            .tools
            .outline
            .scanner
            .borrow_mut()
            .scan(&outline_lang(&path), &viewer.lines)
            .into();
        *self.code.tools.outline.cache.borrow_mut() = Some(OutlineCache {
            path,
            len,
            rev: revision,
            symbols: Arc::clone(&symbols),
        });
        symbols
    }

    /// Outline symbols of the open buffer (scanner fallback), cached per path and text revision.
    pub fn outline_symbols(&self) -> Vec<OutlineSymbol> {
        self.outline_symbols_arc().to_vec()
    }

    /// The enclosing symbol of the top visible line when its own line is scrolled above the
    /// viewport, for the sticky header. Empty at the top of the file, outside symbols, and for
    /// images or tables.
    #[must_use]
    pub fn viewer_sticky_symbol(&self) -> Option<StickySymbol> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.is_binary || viewer.lines.is_empty() {
            return None;
        }
        let row_h = self.editor_row_height();
        let scroll = self.preview.viewer_scroll.max(0.0);
        if scroll <= 0.0 {
            return None;
        }
        if self.code.tools.metrics.borrow().total_rows() == 0 {
            let max_chars =
                lumen_core::textfield::code::max_chars_for(self.viewer_pane_width().max(1.0));
            self.viewer_total_rows(max_chars, false);
        }
        let top_row = (scroll / row_h).floor() as usize;
        let top_line = self.viewer_line_at_row(top_row).0;
        let symbols = self.outline_symbols_arc();
        let symbol = enclosing_symbol(&symbols, top_line)?;
        if let Some((_, end)) = self
            .editor_fold_ranges_shared()
            .iter()
            .copied()
            .find(|(first, _)| *first == symbol.line)
            && top_line > end
        {
            return None;
        }
        Some(StickySymbol {
            name: symbol.name.clone(),
            kind: symbol.kind,
            line: symbol.line,
        })
    }

    /// Breadcrumb trail of the open buffer: path segments followed by the enclosing symbol chain
    /// at the caret (or the selected/viewed line).
    pub fn breadcrumbs(&self) -> Vec<String> {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return Vec::new();
        };
        let mut trail: Vec<String> = viewer
            .path
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect();
        let lower = viewer.path.to_lowercase();
        if lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx") {
            return trail;
        }
        let line = if self.code.edit_mode {
            self.code
                .editor
                .as_ref()
                .map_or(0, |editor| boundary::line_of(&editor.text, editor.cursor))
        } else if let Some(line) = viewer.selected_line {
            line
        } else {
            let row_h = self.editor_row_height();
            let row = (self.preview.viewer_scroll.max(0.0) / row_h).ceil() as usize;
            self.viewer_line_at_row(row).0
        };
        let symbols = self.outline_symbols_arc();
        for segment in symbol_trail(&symbols, line) {
            if trail.last() != Some(&segment) {
                trail.push(segment);
            }
        }
        trail
    }

    /// Cmd+Shift+O: open Go to Symbol for the active file. While editing with a language server
    /// that lists document symbols, its outline is the source; otherwise (and in the viewer) the
    /// scanned symbols open in the in-file picker.
    pub fn open_go_to_symbol(&mut self) {
        if self.preview.viewer.is_none() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_open_file"));
            return;
        }
        if self.code.edit_mode
            && self.code.tools.lsp.is_some()
            && self
                .code
                .tools
                .lsp_caps
                .as_ref()
                .is_some_and(|caps| caps.document_symbols)
        {
            self.lsp_outline();
            return;
        }
        let symbols = self.outline_symbols();
        if symbols.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_symbols_in_this_file"));
            return;
        }
        let rows: Vec<SymbolRow> = symbols.iter().map(row_from_symbol).collect();
        let count = rows.len();
        self.code.tools.outline.picker = Some(SymbolPicker::new(rows));
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "a11y_i18n.plural.state.msg.go_to_symbol_count_symbols_type_to_filter_enter_jumps",
            &[(
                "count",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
            )],
        ));
        self.mark_dirty();
    }

    /// Close the Go to Symbol picker (`true` when it was open).
    pub fn close_symbol_picker(&mut self) -> bool {
        if self.code.tools.outline.picker.take().is_some() {
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// The open symbol picker, for the view overlay.
    pub fn symbol_picker(&self) -> Option<&SymbolPicker> {
        self.code.tools.outline.picker.as_ref()
    }

    /// Jump to the picked symbol and close the picker.
    pub fn jump_to_symbol(&mut self, row: &SymbolRow) {
        self.code.tools.outline.picker = None;
        self.note_navigation_point();
        if self.code.edit_mode {
            let offset = {
                let Some(editor) = self.code.editor.as_ref() else {
                    return;
                };
                let mut start = 0usize;
                let text = &editor.text;
                for _ in 0..row.line {
                    match text[start..].find('\n') {
                        Some(at) => start += at + 1,
                        None => break,
                    }
                }
                let end = boundary::line_end(text, start);
                boundary::at_column(text, start, row.column).min(end)
            };
            self.set_caret(offset);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.jumped_to_arg0_line_arg1",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.label))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.line + 1))),
                    ),
                ],
            ));
        } else {
            let line = row.line;
            let target = self.viewer_scroll_for_line(line);
            let max = self.max_viewer_scroll();
            let target = target.min(max.max(target));
            if self.reduce_motion_effective() || self.host.scene_snap_scrolls {
                self.preview.viewer_scroll = target;
                self.frame.viewer_glide = None;
            } else {
                self.frame.viewer_glide = Some(crate::ScrollGlide {
                    from: self.preview.viewer_scroll,
                    to: target,
                    start: self.store.clock.now(),
                    duration: 0.2,
                });
            }
            if let Some(viewer) = self.preview.viewer.as_mut() {
                viewer.selected_line = Some(line);
                viewer.rev = viewer.rev.wrapping_add(1);
            }
            self.set_focus(FocusArea::Viewer);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.jumped_to_arg0_line_arg1",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.label))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.line + 1))),
                    ),
                ],
            ));
        }
        self.mark_dirty();
    }

    /// Keys while the Go to Symbol picker is open. True when consumed.
    pub(crate) fn symbol_picker_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        if self.code.tools.outline.picker.as_ref().is_none() {
            return false;
        }
        match key {
            KeyInput::Escape => {
                self.close_symbol_picker();
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.symbol_list_closed"));
            }
            KeyInput::Up => {
                if let Some(picker) = self.code.tools.outline.picker.as_mut()
                    && picker.index > 0
                {
                    picker.index -= 1;
                }
                self.mark_dirty();
            }
            KeyInput::Down => {
                if let Some(picker) = self.code.tools.outline.picker.as_mut()
                    && picker.index + 1 < picker.rows.len()
                {
                    picker.index += 1;
                }
                self.mark_dirty();
            }
            KeyInput::Enter | KeyInput::Newline => {
                let row = self
                    .code
                    .tools
                    .outline
                    .picker
                    .as_ref()
                    .and_then(|picker| picker.rows.get(picker.index).cloned());
                if let Some(row) = row {
                    self.jump_to_symbol(&row);
                }
            }
            KeyInput::Backspace => {
                if let Some(picker) = self.code.tools.outline.picker.as_mut() {
                    picker.query.pop();
                    picker.refilter();
                }
                self.mark_dirty();
            }
            KeyInput::Text(text) => {
                if let Some(picker) = self.code.tools.outline.picker.as_mut() {
                    picker.query.push_str(text);
                    picker.refilter();
                }
                self.mark_dirty();
            }
            _ => {}
        }
        true
    }
}
