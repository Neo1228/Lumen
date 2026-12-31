//! Panel commands: fields, options, navigation and scrolling.

use super::*;
use crate::workspace_search::SearchPanel;

impl State {
    /// The panel's state for the view.
    #[must_use]
    pub fn search(&self) -> &SearchPanel {
        &self.files.search_panel
    }

    /// Text of a panel field.
    #[must_use]
    pub fn search_field(&self, field: SearchField) -> &TextField {
        self.files.search_panel.search_field(field)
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
    pub(super) fn selection_for_search(&self) -> Option<String> {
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
    #[cfg(test)]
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
        self.files.search_panel.search_has_filters()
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
        self.files.search_panel.search_toggle_preview()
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

    /// Clear the query, results and notices. Keeps the toggles, globs, replacement, undo
    /// checkpoint and a replace run in flight, so a running write is never orphaned.
    pub fn search_clear(&mut self) {
        self.files.search_panel.scheduled = None;
        self.files.search_panel.cancel_search_job();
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

    /// The visible rows of the result list: file headers with their matches.
    pub fn search_rows(&self) -> Vec<SearchRow<'_>> {
        self.files.search_panel.search_rows()
    }

    /// Collapse or expand one file group.
    pub fn search_toggle_file(&mut self, path: &str) {
        self.files.search_panel.search_toggle_file(path)
    }

    /// Whether a match is the highlighted row.
    pub fn search_is_active(&self, path: &str, line: u32, column: u32) -> bool {
        self.files.search_panel.search_is_active(path, line, column)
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
        self.files
            .search_panel
            .report_search_extent(content_h, view_h)
    }

    /// Total height of the result rows, cached per layout revision so the view does not walk
    /// every match and re-run the replacement preview check on each frame.
    #[must_use]
    pub fn search_content_height(&self) -> f32 {
        self.files.search_panel.search_content_height()
    }
}

impl SearchPanel {
    /// Text of a panel field.
    #[must_use]
    pub fn search_field(&self, field: SearchField) -> &TextField {
        match field {
            SearchField::Query => &self.query,
            SearchField::Include => &self.include,
            SearchField::Exclude => &self.exclude,
            SearchField::Replace => &self.replacement,
        }
    }

    pub(super) fn search_field_mut(&mut self, field: SearchField) -> &mut TextField {
        match field {
            SearchField::Query => &mut self.query,
            SearchField::Include => &mut self.include,
            SearchField::Exclude => &mut self.exclude,
            SearchField::Replace => &mut self.replacement,
        }
    }

    /// The options the panel's current fields describe.
    pub fn search_options(&self) -> SearchOptions {
        let mut options = SearchOptions::new(self.query.text().trim());
        options.case_sensitive = self.case_sensitive;
        options.whole_word = self.whole_word;
        options.use_regex = self.use_regex;
        options.include_pattern = self.include.text().to_owned();
        options.exclude_pattern = self.exclude.text().to_owned();
        options.max_results = DEFAULT_MAX_RESULTS;
        options.structural = self.structural;
        if options.structural && self.replace_open {
            options.rewrite = Some(self.replacement.text().to_owned());
        }
        options
    }

    /// True when an include or exclude glob is set.
    #[must_use]
    pub fn search_has_filters(&self) -> bool {
        !self.include.text().trim().is_empty() || !self.exclude.text().trim().is_empty()
    }

    pub fn search_toggle_preview(&mut self) {
        self.preview = !self.preview;
        self.bump_layout();
    }

    /// The visible rows of the result list: file headers with their matches.
    pub fn search_rows(&self) -> Vec<SearchRow<'_>> {
        let mut rows = Vec::new();
        for file in &self.results {
            let collapsed = self.collapsed.contains(&file.path);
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
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.to_owned());
        }
        self.bump_layout();
    }

    /// Whether a match is the highlighted row.
    pub fn search_is_active(&self, path: &str, line: u32, column: u32) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.path == path && active.line == line && active.column == column
        })
    }

    /// Move the highlight by `delta` matches in list order (clamped, no wrap past the ends).
    pub fn search_move_active(&mut self, delta: isize) {
        let flat: Vec<ActiveMatch> = self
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
        let current = self.active.as_ref().and_then(|active| {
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
            .results
            .iter()
            .take_while(|file| file.path != active.path)
            .map(|file| {
                let collapsed = self.collapsed.contains(&file.path);
                26.0 + if collapsed {
                    0.0
                } else {
                    file.matches.len() as f32 * 22.0
                }
            })
            .sum::<f32>();
        self.scroll = (line_offset - 60.0).max(0.0);
        self.active = Some(active);
    }

    /// The content and viewport height the panel list reported, for tests and scrolling.
    pub fn report_search_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && view_h > 0.0 {
            self.extent.set((content_h, view_h));
        }
    }

    /// Total height of the result rows, cached per layout revision so the view does not walk
    /// every match and re-run the replacement preview check on each frame.
    #[must_use]
    pub fn search_content_height(&self) -> f32 {
        let panel = &self;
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
