//! Deterministic workspace search scene for the headless renderer.

use lumen_workspace::search::{
    SearchDone, SearchEngineKind, SearchFileResult, SearchMatch, StructuralMatch,
};

use super::{ActiveMatch, ReplaceCheckpoint, ReplacedFile, SearchPanel, SearchPhase};
use crate::State;
use crate::git::InspectorTab;

fn hit(line: u32, column: u32, length: u32, content: &str) -> SearchMatch {
    SearchMatch {
        line,
        column,
        match_length: length,
        line_content: content.to_owned(),
        display_column: column,
        display_length: length,
        structural: None,
    }
}

fn structural_hit(line: u32, column: u32, content: &str, rewrite: &str) -> SearchMatch {
    let matched: String = content.chars().skip(column as usize - 1).collect();
    let matched = matched.trim_end_matches(';').to_owned();
    let mut found = hit(
        line,
        column,
        u32::try_from(matched.chars().count()).unwrap_or(u32::MAX),
        content,
    );
    found.structural = Some(Box::new(StructuralMatch {
        text: matched,
        rewrite: Some(rewrite.to_owned()),
    }));
    found
}

impl State {
    /// The Search tab in structural mode with a rewrite preview.
    pub(crate) fn scene_search_structural(&mut self) {
        self.set_inspector_tab(InspectorTab::Search);
        let mut panel = SearchPanel::default();
        panel.query.set_text("$A.map($F).unwrap_or(false)");
        panel.structural = true;
        panel.replace_open = true;
        panel.preview = true;
        panel.replacement.set_text("$A.is_some_and($F)");
        panel.replacement.move_doc_end(false);
        panel.results = vec![
            SearchFileResult {
                path: "crates/provider/src/retry.rs".into(),
                matches: vec![structural_hit(
                    42,
                    21,
                    "    let retryable = status.map(is_retryable).unwrap_or(false);",
                    "status.is_some_and(is_retryable)",
                )],
            },
            SearchFileResult {
                path: "crates/provider/src/stream.rs".into(),
                matches: vec![structural_hit(
                    118,
                    8,
                    "    if tail.map(ends_turn).unwrap_or(false)",
                    "tail.is_some_and(ends_turn)",
                )],
            },
        ];
        panel.phase = SearchPhase::Done;
        panel.summary = Some(SearchDone {
            engine: SearchEngineKind::Structural,
            truncated: false,
            error: None,
        });
        self.composer.fields.kb_focus = Some(super::SearchField::Query.key().to_owned());
        self.files.search_panel = panel;
    }

    pub(crate) fn scene_search(&mut self) {
        self.set_inspector_tab(InspectorTab::Search);
        let mut panel = SearchPanel::default();
        panel.query.set_text("retry_(delay|count)");
        panel.use_regex = true;
        panel.replace_open = true;
        panel.filters_open = true;
        panel.include.set_text("crates/**");
        panel.preview = true;
        panel.replacement.set_text("backoff_$1");
        panel.replacement.move_doc_end(false);
        panel.results = vec![
            SearchFileResult {
                path: "crates/provider/src/backoff.rs".into(),
                matches: vec![hit(18, 17, 11, "    let delay = retry_delay(attempt);")],
            },
            SearchFileResult {
                path: "crates/provider/src/retry.rs".into(),
                matches: vec![
                    hit(42, 8, 11, "    if retry_count < MAX {"),
                    hit(67, 23, 11, "        schedule_next(retry_count);"),
                ],
            },
        ];
        panel.collapsed.insert("docs/retry.md".into());
        panel.results.push(SearchFileResult {
            path: "docs/retry.md".into(),
            matches: vec![hit(7, 6, 11, "Tune retry_delay before each attempt.")],
        });
        panel.results.sort_by(|a, b| a.path.cmp(&b.path));
        panel.phase = SearchPhase::Done;
        panel.summary = Some(SearchDone {
            engine: SearchEngineKind::Ripgrep,
            truncated: false,
            error: None,
        });
        panel.active = Some(ActiveMatch {
            path: "crates/provider/src/backoff.rs".into(),
            line: 18,
            column: 17,
        });
        panel.checkpoint = Some(ReplaceCheckpoint {
            files: vec![ReplacedFile {
                written: String::new(),
                path: "crates/provider/src/backoff.rs".into(),
                before: "    let delay = retry_delay(attempt);\n".into(),
            }],
            replacements: 1,
        });
        self.composer.fields.kb_focus = Some(super::SearchField::Replace.key().to_owned());
        self.files.search_panel = panel;
    }
}
