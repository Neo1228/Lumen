//! Viewer, editor, search and notes scenes.

use super::*;

const FRONT_MATTER_DOC: &str = "---\ntitle: Release notes\nauthor: Docs team\ntags: [release, changelog]\ndraft: false\n---\n# Release notes\n\nThe editor split now takes the caret in either pane, and large files save without freezing the window.\n\n- BMP and ICO images open in the viewer\n- Semicolon separated CSV files open as tables\n";

const FOOTER_DOC: &str = "let total = 2 + 2;\n";

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("automations-editor", |state| {
        state.scene_automations_editor()
    }),
    ("light-automations-editor", |state| {
        state.set_theme(false);
        state.scene_automations_editor();
    }),
    ("automations-editor-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_automations_editor();
    }),
    ("tab-drag", |state| state.scene_tab_drag()),
    ("search", |state| state.scene_search()),
    ("search-structural", |state| state.scene_search_structural()),
    ("search-structural-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_search_structural();
    }),
    ("notes", |state| state.show_notes()),
    ("notes-split", |state| {
        // The fixture note lives under the data directory: a scene never writes into the
        // checkout it happens to run in.
        let root = state.host.data_dir.join("workspace");
        if fs::create_dir_all(&root).is_ok() {
            state.set_workspace(&root);
        }
        let dir = state.notes_dir();
        let inside =
            lumen_common::paths::canonicalize(&root).is_ok_and(|root| dir.starts_with(root));
        if inside && fs::create_dir_all(&dir).is_ok() {
            // A note that cannot be written leaves the scene on the home screen, which the
            // distinct-scenes test reports.
            let _ = fs::write(dir.join("plan.md"), "# Plan\n\n- [ ] Ship the release\n");
        }
        // Which language servers a machine has installed, and how far the file tree scan got,
        // must not show in the frame.
        state.code.tools.lsp_disabled = true;
        if state.open_note("plan.md") {
            for _ in 0..200 {
                state.tick();
                if state.code.edit_mode {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Opening the note shows its file in the tree; the scene is about the editor.
        state.layout.inspector_open = false;
    }),
    ("light-viewer", |state| {
        state.set_theme(false);
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }),
    ("light-search", |state| {
        state.set_theme(false);
        state.scene_search();
    }),
    ("light-notes", |state| {
        state.set_theme(false);
        state.show_notes();
    }),
    ("light-workspaces-search-empty", |state| {
        state.set_theme(false);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("viewer", |state| {
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }),
    ("viewer-large", |state| state.scene_viewer_large()),
    ("viewer-edit", |state| {
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        state.enter_edit_mode();
    }),
    ("editor-folds", |state| {
        state.set_vim_mode(true);
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        state.enter_edit_mode();
        for ch in ":1,5fold".chars() {
            state.handle_key(lumen_input::KeyInput::Text(ch.to_string()));
        }
        state.handle_key(lumen_input::KeyInput::Enter);
    }),
    ("editor-tabs", |state| state.scene_editor_tabs()),
    ("editor-tabs-pinned", |state| {
        state.scene_editor_tabs_pinned()
    }),
    ("light-editor-tabs-pinned", |state| {
        state.set_theme(false);
        state.scene_editor_tabs_pinned();
    }),
    ("editor-tabs-switcher", |state| {
        state.scene_editor_tabs_switcher()
    }),
    ("light-editor-tabs-switcher", |state| {
        state.set_theme(false);
        state.scene_editor_tabs_switcher();
    }),
    ("editor-split", |state| state.scene_editor_split()),
    ("editor-symbols", |state| state.scene_editor_symbols()),
    ("editor-table", |state| state.scene_editor_table()),
    ("editor-jpeg", |state| state.scene_editor_jpeg()),
    ("editor-webp", |state| state.scene_editor_webp()),
    ("viewer-image-anim", |state| state.scene_viewer_image_anim()),
    ("viewer-image-apng", |state| state.scene_viewer_image_apng()),
    ("editor-sticky", |state| state.scene_editor_sticky()),
    ("editor-find-cursors", |state| {
        state.scene_editor_find_cursors()
    }),
    ("editor-box", |state| state.scene_editor_box()),
    ("viewer-preview", |state| state.scene_viewer_preview()),
    ("light-viewer-preview", |state| {
        state.set_theme(false);
        state.scene_viewer_preview();
    }),
    ("centre-tabs", |state| state.scene_centre_tabs()),
    ("light-centre-tabs", |state| {
        state.set_theme(false);
        state.scene_centre_tabs();
    }),
    ("centre-tabs-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_centre_tabs();
    }),
    ("centre-markdown", |state| state.scene_centre_markdown()),
    ("viewer-side-panel", |state| state.scene_viewer_side_panel()),
    ("viewer-notebook", |state| state.scene_viewer_notebook()),
    ("ko-viewer-notebook", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_notebook();
    }),
    ("light-viewer-notebook", |state| {
        state.set_theme(false);
        state.scene_viewer_notebook();
    }),
    ("viewer-pdf", |state| state.scene_viewer_pdf(false, true)),
    ("viewer-pdf-plain", |state| {
        state.scene_viewer_pdf(false, false)
    }),
    ("viewer-pdf-locked", |state| {
        state.scene_viewer_pdf(true, false);
    }),
    ("viewer-document-held", |state| state.scene_viewer_held()),
    ("dark-viewer-pdf", |state| {
        state.set_theme(true);
        state.scene_viewer_pdf(false, true);
    }),
    ("light-viewer-pdf", |state| {
        state.set_theme(false);
        state.scene_viewer_pdf(false, true);
    }),
    ("viewer-media-audio", |state| {
        state.scene_viewer_media(false)
    }),
    ("viewer-media-video", |state| state.scene_viewer_media(true)),
    ("viewer-csv", |state| state.scene_viewer_csv(false)),
    ("viewer-csv-editing", |state| state.scene_viewer_csv(true)),
    ("light-viewer-csv", |state| {
        state.set_theme(false);
        state.scene_viewer_csv(false);
    }),
    ("dark-viewer-svg", |state| {
        state.set_theme(true);
        state.scene_open_file("assets/lumen-mark.svg");
    }),
    ("viewer-svg", |state| {
        state.scene_open_file("assets/lumen-mark.svg");
    }),
    ("viewer-mermaid", |state| state.scene_viewer_mermaid()),
    ("editor-minimap", |state| {
        state.scene_editor_minimap_blame(false)
    }),
    ("editor-conflict", |state| state.scene_editor_conflict()),
    ("editor-tool-notice", |state| {
        state.scene_editor_tool_notice();
    }),
    ("editor-tool-question", |state| {
        state.scene_editor_tool_question();
    }),
    ("light-editor-conflict", |state| {
        state.set_theme(false);
        state.scene_editor_conflict();
    }),
    ("editor-compare", |state| state.scene_editor_compare()),
    ("agent-preset-editor", |state| {
        state.scene_agent_preset_editor();
    }),
    ("ko-agent-preset-editor", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_preset_editor();
    }),
    ("files-root-error", |state| state.scene_files_root_error()),
    ("viewer-front-matter", |state| {
        state.scene_viewer_front_matter()
    }),
    ("light-viewer-front-matter", |state| {
        state.set_theme(false);
        state.scene_viewer_front_matter()
    }),
    ("files-root-error-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_files_root_error()
    }),
    ("viewer-front-matter-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_front_matter()
    }),
    ("light-viewer-front-matter-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(false);
        state.scene_viewer_front_matter()
    }),
    ("editor-conflict-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_editor_conflict()
    }),
    ("viewer-preview-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_preview()
    }),
    ("editor-footer", |state| state.scene_editor_footer()),
    ("editor-footer-picker-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_editor_footer();
        state.toggle_editor_status_picker(crate::editor::EditorStatusPicker::Indent);
    }),
    ("search-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_search()
    }),
    ("quick-editor", |state| {
        state.scene_terminal_quick_menu();
        state.quick_editor_edit(0);
    }),
    ("quick-delete", |state| {
        state.scene_terminal_quick_menu();
        state.quick_delete_ask(0);
    }),
];

impl State {
    /// A 20,000-line file scrolled to line 15,000 (rows wrap, so by wrapped rows): the viewer builds
    /// the visible rows only and the scrollbar thumb sits about three quarters down. The text is synthetic, so the scene needs no file.
    /// A viewer a scene filled directly gets its buffer tab and the centre pane, like an opened file.
    pub(crate) fn scene_adopt_viewer(&mut self) {
        self.finish_opened_tab();
        if let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        {
            self.show_editor_centre(&path);
        }
    }

    /// The element the running scene shows held down, for `AppSpec::scene_pressed`.
    pub fn scene_pressed(&self) -> Option<String> {
        self.host.scene_pressed.map(str::to_owned)
    }

    /// Why the last scene could not be built, for `AppSpec::scene_failure`.
    pub fn scene_failure(&self) -> Option<String> {
        self.host.scene_failure.clone()
    }

    /// Open a workspace file for a scene and wait (bounded) until it lands in a tab.
    pub(crate) fn scene_open_file(&mut self, path: &str) {
        self.open_file(path);
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == path)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.host.scene_failure = Some(format!("the file {path} never opened in this workspace"));
    }

    /// One strip holding every kind of centre tab: a chat, a terminal, a pinned file, an edited
    /// file, a permanent file and an italic preview tab in front, with the explorer beside it.
    pub(super) fn scene_centre_tabs(&mut self) {
        self.layout
            .bench
            .open_in_primary_after(TabKind::Terminal, Some(&self.tabs().active.clone()));
        self.scene_open_file("crates/framework/src/lib.rs");
        self.pin_editor_tab(0);
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.open_file_preview("README.md");
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "README.md")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Edit a buffer behind the front tab (a dirty buffer blocks opening another file).
        if let Some(index) = self.editor_tab_for_path("docs/guide/files.md") {
            self.switch_editor_tab(index);
            self.enter_edit_mode();
            self.handle_key(lumen_input::KeyInput::Text("// ".into()));
        }
        self.select_tab_kind(TabKind::Editor("README.md".into()));
        self.sync_centre_tabs();
    }

    /// A Markdown page in its reading view next to its source tab.
    pub(super) fn scene_centre_markdown(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_viewer_preview();
    }

    /// The old placement: with "Open files in side panel" on the inspector hosts the viewer.
    pub(super) fn scene_viewer_side_panel(&mut self) {
        self.set_open_files_in_side_panel(true);
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
    }

    /// Two open buffers with a dirty dot on the edited one, README in front.
    pub(super) fn scene_editor_tabs(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.switch_editor_tab(0);
        self.enter_edit_mode();
        self.handle_key(lumen_input::KeyInput::Text("// ".into()));
        self.switch_editor_tab(1);
    }

    /// Pinned tabs on the left, a permanent buffer and an italic preview tab in front.
    pub(super) fn scene_editor_tabs_pinned(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.pin_editor_tab(0);
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.switch_editor_tab(1);
        self.open_file_preview("README.md");
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "README.md")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The Ctrl+Tab switcher overlay over three open editor tabs.
    pub(super) fn scene_editor_tabs_switcher(&mut self) {
        // The overlay times out 1.6s after its last step: pin the clock so a slow render sees it.
        self.store.clock.freeze();
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.switch_editor_tab(0);
        self.set_focus(crate::types::FocusArea::Viewer);
        self.cycle_editor_tab(1);
    }

    /// Two panes side by side with different buffers.
    pub(super) fn scene_editor_split(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.switch_editor_tab(0);
        self.toggle_split_editor();
        self.split_show_path("docs/guide/files.md");
        self.focus_split_pane();
        for _ in 0..4 {
            self.split_key_scroll(&lumen_input::KeyInput::Down);
        }
    }

    /// The Go to Symbol overlay over a real source file.
    pub(super) fn scene_editor_symbols(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.open_go_to_symbol();
        self.handle_key(lumen_input::KeyInput::Text("ap".into()));
    }

    /// JSON shown as a table with its columns and rows.
    pub(super) fn scene_editor_table(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = vec![
            "[".to_owned(),
            "  {\"name\": \"lumen-core\", \"kind\": \"lib\", \"lines\": 1820},".to_owned(),
            "  {\"name\": \"lumen-editor\", \"kind\": \"lib\", \"lines\": 2410},".to_owned(),
            "  {\"name\": \"lumen-state\", \"kind\": \"lib\", \"lines\": 3150},".to_owned(),
            "  {\"name\": \"lumen\", \"kind\": \"bin\", \"lines\": 980}".to_owned(),
            "]".to_owned(),
        ];
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "crates.json".into(),
            is_binary: false,
            size: 240,
            lines: Arc::new(lines.into()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
        if !self.viewer_table_active() {
            self.toggle_table_view();
        }
    }

    /// A progressive JPEG opened from the repository renders as a decoded image preview.
    pub(super) fn scene_editor_jpeg(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.jpg");
    }

    /// A lossy WebP with an alpha plane opened from the repository renders as a decoded preview.
    pub(super) fn scene_editor_webp(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.webp");
    }

    /// An animated GIF opened in the viewer: checkerboard, transport row and one fixed frame.
    pub(super) fn scene_viewer_image_anim(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/tiles.gif");
        self.image_frame_step(2);
    }

    /// An animated PNG opened at 100% zoom in the viewer: frame two of the three-frame loop.
    pub(super) fn scene_viewer_image_apng(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/tiles.png");
        self.image_frame_step(1);
        self.image_zoom_actual();
    }

    /// A Rust function scrolled past its header: the enclosing symbol stays pinned at the top.
    pub(super) fn scene_editor_sticky(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let mut lines = vec!["pub fn render_frame() {".to_owned()];
        lines.extend((0..60).map(|i| format!("    let row_{i} = compute_row({i});")));
        lines.push("}".to_owned());
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "frame.rs".into(),
            is_binary: false,
            size: lines.iter().map(String::len).sum::<usize>() as u64,
            lines: Arc::new(lines.into()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
        self.preview.viewer_scroll = self.viewer_scroll_for_line(30);
    }

    /// Find in the editor with every match selected as a multi-cursor selection.
    pub(super) fn scene_editor_find_cursors(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.enter_edit_mode();
        self.open_editor_bar(crate::editor::BarKind::Find);
        for ch in "let ".chars() {
            self.handle_key(lumen_input::KeyInput::Text(ch.to_string()));
        }
        self.select_all_matches();
    }

    /// A column (box) selection over a block of lines in edit mode.
    pub(super) fn scene_editor_box(&mut self) {
        use lumen_core::textfield::boundary;
        self.scene_open_file("crates/lumen-editor/src/fold.rs");
        self.enter_edit_mode();
        let text = self
            .code
            .editor
            .as_ref()
            .map(|editor| editor.text.clone())
            .unwrap_or_default();
        let offset = |line: usize, column: usize| -> usize {
            let mut at = 0usize;
            for _ in 0..line {
                at = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
            }
            let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
            boundary::at_column(&text, at, column.min(text[at..end].chars().count()))
        };
        let (first, last) = ((4usize, 4usize), (16usize, 26usize));
        self.multi_start_box_selection(offset(first.0, first.1));
        self.multi_extend_box_selection(offset(last.0, last.1));
    }

    /// The Markdown reading view of a real guide page.
    pub(super) fn scene_viewer_preview(&mut self) {
        self.scene_open_file("docs/guide/files.md");
        if !self.inspector().viewer_preview {
            self.toggle_viewer_preview();
        }
    }

    pub(super) fn scene_viewer_large(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = (1..=20_000)
            .map(|n| format!("let line_{n} = {n} * 2; // row {n} of 20000"))
            .collect::<Vec<_>>();
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "large.rs".into(),
            is_binary: false,
            size: 1_000_000,
            lines: Arc::new(lines.into()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.scene_adopt_viewer();
        self.preview.viewer_scroll = self.viewer_scroll_for_line(14_999);
        self.set_focus(FocusArea::Viewer);
    }

    /// The workspace root could not be listed: a centred status with a Retry button.
    pub(super) fn scene_files_root_error(&mut self) {
        // A change seen in the real folder would start a scan whose result replaces the error, so
        // nothing watches it. The scans already under way land first; a busy machine takes seconds.
        self.files.tree.watcher = None;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
            self.tick();
            let tree = &self.files.tree;
            if tree.pending_scans == 0 && tree.dir_children.contains_key("") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.files.tree.dir_children.remove("");
        self.files.tree.scan_side.record(
            "",
            0,
            Some(
                "EACCES: permission denied, scandir '/Users/marguerite.lindqvist/Work/observatory/telescope-scheduling-and-calibration/instruments/spectrograph/exposure-plans/archive'",
            ),
            &[],
        );
        self.layout.inspector_open = true;
        self.bump_file_tree();
        self.file_rows_changed();
    }

    /// A Markdown page with a YAML front-matter block, shown as a preview.
    pub(super) fn scene_viewer_front_matter(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "docs/release-notes.md".into(),
            is_binary: false,
            size: FRONT_MATTER_DOC.len() as u64,
            lines: Arc::new(FRONT_MATTER_DOC.lines().map(str::to_owned).collect()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = true;
        self.scene_adopt_viewer();
        self.set_focus(FocusArea::Viewer);
    }

    /// A buffer in edit mode, so the status footer is on screen. The file lives in the data
    /// folder, so the scene does not depend on the folder the app was started in.
    pub(super) fn scene_editor_footer(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let dir = self.host.data_dir.join("scene-footer");
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("main.rs"), FOOTER_DOC);
        // Which language servers the machine has installed must not show in the frame.
        self.code.tools.lsp_disabled = true;
        let Ok(editor) = lumen_editor::editor::load(&dir, "main.rs", 1 << 20) else {
            self.host.scene_failure = Some("the footer scene file did not load".to_owned());
            return;
        };
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "main.rs".into(),
            is_binary: false,
            size: FOOTER_DOC.len() as u64,
            lines: Arc::new(FOOTER_DOC.lines().map(str::to_owned).collect()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.code.editor = Some(editor);
        self.code.edit_mode = true;
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.scene_adopt_viewer();
        self.set_focus(FocusArea::Viewer);
    }
}
