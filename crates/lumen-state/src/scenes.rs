//! Deterministic scene builders used by the headless renderer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_core::dock::{DockEdge, SplitAxis};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::agents::{AgentRole, AgentRun, RunState};
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::status::StatusMessage;
use crate::util::shorten;

/// Puts a `State` into one named scene.
type SceneBuilder = fn(&mut State);

/// Named scenes for `lumen --scene <name>`: deterministic states the headless renderer snapshots.
pub const SCENES: &[(&str, SceneBuilder)] = &[
    ("home", |state| state.home()),
    ("chat-find", |state| {
        state.open_chat_find();
        state.handle_key(lumen_input::KeyInput::Text("stream".into()));
    }),
    ("slash-popup", |state| state.scene_slash_popup()),
    ("chat-empty", |state| state.scene_chat_empty()),
    ("chat-rich", |state| state.scene_chat_rich()),
    ("chat-busy", |state| state.scene_chat_busy()),
    ("chat-busy-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_busy();
    }),
    ("chat-approval-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_full();
    }),
    ("chat-busy-light", |state| {
        state.set_theme(false);
        state.scene_chat_busy();
    }),
    ("viewer", |state| {
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.viewer.is_some() {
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
            if state.viewer.is_some() {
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
            if state.viewer.is_some() {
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
    ("editor-split", |state| state.scene_editor_split()),
    ("editor-symbols", |state| state.scene_editor_symbols()),
    ("editor-table", |state| state.scene_editor_table()),
    ("editor-jpeg", |state| state.scene_editor_jpeg()),
    ("editor-webp", |state| state.scene_editor_webp()),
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
    ("agents", |state| state.scene_multi_agent()),
    ("browser-live", |state| state.scene_browser_live()),
    ("browser-error", |state| state.scene_browser_error()),
    ("light-browser-error", |state| {
        state.set_theme(false);
        state.scene_browser_error();
    }),
    ("tour", |state| state.open_tour()),
    ("quick", |state| {
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("forge-tasks", |state| state.scene_forge_tasks()),
    ("forge-pr", |state| state.scene_forge_pr()),
    ("forge-checks", |state| {
        state.scene_forge_tasks();
        state.scene_forge_checks();
    }),
    ("light-forge-tasks", |state| {
        state.set_theme(false);
        state.scene_forge_tasks();
    }),
    ("light-forge-pr", |state| {
        state.set_theme(false);
        state.scene_forge_pr();
    }),
    ("jump", |state| state.open_jump_picker()),
    ("settings", |state| state.show_settings()),
    ("shortcuts", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    ("shortcuts-recording", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
        state.scene_shortcut_recording();
    }),
    ("inbox", |state| state.open_inbox()),
    ("inbox-populated", |state| state.scene_inbox_items()),
    ("stats", |state| state.scene_stats()),
    ("history", |state| state.scene_history()),
    ("artifacts", |state| state.scene_artifacts()),
    ("skills", |state| state.scene_skills()),
    ("settings-accounts", |state| state.scene_settings_accounts()),
    ("toasts", |state| state.scene_toasts()),
    ("light", |state| state.set_theme(false)),
    ("settings-search", |state| {
        state.show_settings();
        state.settings_focus_field(crate::SettingsField::Search);
        state.settings_set_query("mo");
    }),
    ("settings-agent", |state| {
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("settings-dictation", |state| {
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Voice);
    }),
    ("settings-remote", |state| state.scene_settings_remote()),
    ("settings-experimental", |state| {
        state.show_settings_pane(crate::SettingsPane::Experimental);
    }),
    ("settings-pass", |state| state.scene_settings_pass()),
    ("dictation", |state| state.scene_dictation_recording()),
    ("settings-appearance", |state| {
        state.show_settings_pane(crate::SettingsPane::Appearance);
    }),
    ("settings-select", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.settings_toggle_select("language");
    }),
    ("light-settings-select", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Appearance);
        state.settings_toggle_select("colour-theme");
    }),
    ("settings-editor", |state| {
        state.show_settings_pane(crate::SettingsPane::Editor);
    }),
    ("settings-terminal", |state| {
        state.show_settings_pane(crate::SettingsPane::Terminal);
    }),
    ("settings-notifications", |state| {
        state.show_settings_pane(crate::SettingsPane::Notifications);
    }),
    ("settings-mcp", |state| state.scene_settings_mcp()),
    ("settings-mobile", |state| {
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("settings-privacy", |state| {
        state.show_settings_pane(crate::SettingsPane::Privacy);
    }),
    ("settings-git", |state| {
        state.show_settings_pane(crate::SettingsPane::Git);
    }),
    ("settings-tasks", |state| {
        state.show_settings_pane(crate::SettingsPane::Tasks);
    }),
    ("settings-quick-commands", |state| {
        state.show_settings_pane(crate::SettingsPane::QuickCommands);
    }),
    ("settings-browser", |state| {
        state.show_settings_pane(crate::SettingsPane::Browser);
    }),
    ("settings-artifacts", |state| {
        state.show_settings_pane(crate::SettingsPane::Artifacts);
    }),
    ("settings-skills", |state| {
        state.show_settings_pane(crate::SettingsPane::Skills);
    }),
    ("settings-repository", |state| {
        state.show_settings_pane(crate::SettingsPane::Repository);
    }),
    ("settings-korean", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings();
    }),
    ("settings-narrow-nav", |state| {
        state.show_settings();
        state.settings_toggle_nav();
    }),
    ("light-settings", |state| {
        state.set_theme(false);
        state.show_settings();
    }),
    ("split", |state| state.toggle_split_terminal()),
    ("terminal-empty", |state| state.scene_terminal_empty()),
    ("light-terminal-empty", |state| {
        state.set_theme(false);
        state.scene_terminal_empty();
    }),
    ("nested", |state| state.scene_nested_split()),
    ("nested-light", |state| {
        state.set_theme(false);
        state.scene_nested_split();
    }),
    ("approval", |state| state.scene_approval()),
    ("approval-diff", |state| state.scene_approval_diff()),
    ("approval-full", |state| state.scene_approval_full()),
    ("worker", |state| state.scene_worker_sheet()),
    ("context", |state| state.scene_context_menu()),
    ("context-panel", |state| state.scene_context_panel()),
    ("scm", |state| state.scene_scm_panel()),
    ("scm-light", |state| {
        state.set_theme(false);
        state.scene_scm_panel();
    }),
    ("scm-live", |state| state.scene_scm_live(false)),
    ("scm-live-diff", |state| state.scene_scm_live(true)),
    ("scm-menu", |state| state.scene_scm_menu()),
    ("scm-base", |state| state.scene_scm_base_picker()),
    ("scm-confirm", |state| state.scene_scm_confirm()),
    ("scm-tree", |state| state.scene_scm_tree()),
    ("scm-wrap", |state| state.scene_scm_wrap()),
    ("scm-full", |state| state.scene_scm_full()),
    ("scm-conflict", |state| state.scene_scm_conflict()),
    ("scm-diff-split", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-inline", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Inline,
            false,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-note", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            true,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-staged", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Staged,
        );
    }),
    ("workspaces", |state| state.scene_workspaces()),
    ("workspaces-light", |state| {
        state.set_theme(false);
        state.scene_workspaces();
    }),
    ("new-workspace", |state| state.scene_new_workspace()),
    ("workspace-board", |state| state.scene_workspace_board()),
    ("cleanup", |state| state.scene_cleanup()),
    ("cleanup-confirm", |state| state.scene_cleanup_confirm()),
    ("quick-commands", |state| state.scene_quick_manage()),
    ("quick-menu", |state| state.scene_quick_menu()),
    ("ports", |state| state.scene_ports()),
    ("status-segments", |state| state.scene_status_segments()),
    ("pet", |state| state.scene_pet()),
    ("ws-menu", |state| state.scene_ws_menu()),
    ("blame-commit", |state| state.scene_blame_commit()),
    ("tab-drag", |state| state.scene_tab_drag()),
    ("search", |state| state.scene_search()),
    ("onboarding", |state| state.open_onboarding()),
    ("onboarding-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_onboarding();
    }),
    ("notes", |state| state.show_notes()),
    ("notes-split", |state| {
        if state.open_note("plan.md") {
            for _ in 0..200 {
                state.tick();
                if state.edit_mode {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }),
    ("about", |state| {
        state.show_settings_pane(crate::SettingsPane::About)
    }),
    ("light-inbox", |state| {
        state.set_theme(false);
        state.scene_inbox_items();
    }),
    ("light-toasts", |state| {
        state.set_theme(false);
        state.scene_toasts();
    }),
    ("light-quick", |state| {
        state.set_theme(false);
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("light-viewer", |state| {
        state.set_theme(false);
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }),
    ("light-shortcuts", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    ("light-settings-search", |state| {
        state.set_theme(false);
        state.show_settings();
        state.settings_focus_field(crate::SettingsField::Search);
        state.settings_set_query("mo");
    }),
    ("light-settings-agent", |state| {
        state.set_theme(false);
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("light-settings-dictation", |state| {
        state.set_theme(false);
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("light-settings-mcp", |state| {
        state.set_theme(false);
        state.scene_settings_mcp();
    }),
    ("light-settings-mobile", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("light-settings-privacy", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Privacy);
    }),
    ("light-settings-korean", |state| {
        state.set_theme(false);
        state.set_language(crate::Lang::Ko);
        state.show_settings();
    }),
    ("light-worker", |state| {
        state.set_theme(false);
        state.scene_worker_sheet();
    }),
    ("light-context", |state| {
        state.set_theme(false);
        state.scene_context_menu();
    }),
    ("light-approval", |state| {
        state.set_theme(false);
        state.scene_approval();
    }),
    ("light-scm-menu", |state| {
        state.set_theme(false);
        state.scene_scm_menu();
    }),
    ("light-scm-confirm", |state| {
        state.set_theme(false);
        state.scene_scm_confirm();
    }),
    ("light-scm-diff-split", |state| {
        state.set_theme(false);
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("light-new-workspace", |state| {
        state.set_theme(false);
        state.scene_new_workspace();
    }),
    ("light-workspace-board", |state| {
        state.set_theme(false);
        state.scene_workspace_board();
    }),
    ("light-cleanup", |state| {
        state.set_theme(false);
        state.scene_cleanup();
    }),
    ("light-cleanup-confirm", |state| {
        state.set_theme(false);
        state.scene_cleanup_confirm();
    }),
    ("light-quick-commands", |state| {
        state.set_theme(false);
        state.scene_quick_manage();
    }),
    ("light-ports", |state| {
        state.set_theme(false);
        state.scene_ports();
    }),
    ("light-search", |state| {
        state.set_theme(false);
        state.scene_search();
    }),
    ("light-onboarding", |state| {
        state.set_theme(false);
        state.open_onboarding();
    }),
    ("light-notes", |state| {
        state.set_theme(false);
        state.show_notes();
    }),
    ("light-about", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::About);
    }),
    ("app-menu", |state| {
        state.toggle_app_menu_title(crate::AppMenuId::File);
    }),
    ("app-menu-recent", |state| {
        state.scene_app_menu_recent();
    }),
    ("about-dialog", |state| {
        state.open_about_dialog();
    }),
    // Window translucency: the chrome carries alpha and the snapshot keeps it (PNG with alpha).
    ("glass", |state| {
        state.set_window_translucency(true);
        state.home();
    }),
    ("glass-light", |state| {
        state.set_theme(false);
        state.set_window_translucency(true);
        state.home();
    }),
    // Menu bar placement and translucency rows.
    ("settings-menu-bar", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.set_menu_bar_mode(crate::MenuBarMode::InWindow);
    }),
    ("settings-translucency", |state| {
        state.show_settings_pane(crate::SettingsPane::Appearance);
        state.set_window_translucency(true);
    }),
    ("workspaces-search-empty", |state| {
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("light-workspaces-search-empty", |state| {
        state.set_theme(false);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("sidebar-search-hover", |state| {
        state.scene_workspaces();
        state.handle_pointer_move(120.0, 92.0);
        state.set_hover(Some("nav.search".into()));
    }),
    ("workspaces-search-empty-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
];

impl State {
    /// The MCP pane with two servers (one disabled) and the add form open.
    fn scene_settings_mcp(&mut self) {
        use crate::SettingsField as F;
        self.show_settings_pane(crate::SettingsPane::Mcp);
        for (name, target, args) in [
            ("files", "npx", "-y @scope/files-server"),
            ("docs", "https://mcp.invalid/docs", ""),
        ] {
            self.mcp_form_open(None);
            self.settings_set_text(F::McpName, name);
            self.settings_set_text(F::McpTarget, target);
            self.settings_set_text(F::McpArgs, args);
            self.mcp_form_submit();
        }
        self.mcp_set_enabled("docs", false);
        self.mcp_form_open(None);
        self.settings_set_text(F::McpName, "search");
        self.settings_set_text(F::McpTarget, "uvx");
    }
}

impl State {
    /// A 20,000-line file scrolled to line 15,000 (rows wrap, so by wrapped rows): the viewer builds
    /// the visible rows only and the scrollbar thumb sits about three quarters down. The text is synthetic, so the scene needs no file.
    /// Open a workspace file for a scene and wait (bounded) until it lands in a tab.
    fn scene_open_file(&mut self, path: &str) {
        self.open_file(path);
        for _ in 0..200 {
            self.tick();
            if self
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == path)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Two open buffers with a dirty dot on the edited one, README in front.
    fn scene_editor_tabs(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.switch_editor_tab(0);
        self.enter_edit_mode();
        self.handle_key(lumen_input::KeyInput::Text("// ".into()));
        self.switch_editor_tab(1);
    }

    /// Two panes side by side with different buffers.
    fn scene_editor_split(&mut self) {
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
    fn scene_editor_symbols(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.open_go_to_symbol();
        self.handle_key(lumen_input::KeyInput::Text("ap".into()));
    }

    /// JSON shown as a table with its columns and rows.
    fn scene_editor_table(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = vec![
            "[".to_owned(),
            "  {\"name\": \"lumen-core\", \"kind\": \"lib\", \"lines\": 1820},".to_owned(),
            "  {\"name\": \"lumen-editor\", \"kind\": \"lib\", \"lines\": 2410},".to_owned(),
            "  {\"name\": \"lumen-state\", \"kind\": \"lib\", \"lines\": 3150},".to_owned(),
            "  {\"name\": \"lumen\", \"kind\": \"bin\", \"lines\": 980}".to_owned(),
            "]".to_owned(),
        ];
        self.viewer = Some(ViewerState {
            rev: 1,
            path: "crates.json".into(),
            is_binary: false,
            size: 240,
            lines,
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.inspector_open = true;
        self.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        if !self.viewer_table_active() {
            self.toggle_table_view();
        }
    }

    /// A progressive JPEG opened from the repository renders as a decoded image preview.
    fn scene_editor_jpeg(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.jpg");
    }

    /// A lossy WebP with an alpha plane opened from the repository renders as a decoded preview.
    fn scene_editor_webp(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.webp");
    }

    /// A Rust function scrolled past its header: the enclosing symbol stays pinned at the top.
    fn scene_editor_sticky(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let mut lines = vec!["pub fn render_frame() {".to_owned()];
        lines.extend((0..60).map(|i| format!("    let row_{i} = compute_row({i});")));
        lines.push("}".to_owned());
        self.viewer = Some(ViewerState {
            rev: 1,
            path: "frame.rs".into(),
            is_binary: false,
            size: lines.iter().map(String::len).sum::<usize>() as u64,
            lines,
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.inspector_open = true;
        self.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.viewer_scroll = self.viewer_scroll_for_line(30);
    }

    /// Find in the editor with every match selected as a multi-cursor selection.
    fn scene_editor_find_cursors(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.enter_edit_mode();
        self.open_editor_bar(crate::editor::BarKind::Find);
        for ch in "let ".chars() {
            self.handle_key(lumen_input::KeyInput::Text(ch.to_string()));
        }
        self.select_all_matches();
    }

    /// A column (box) selection over a block of lines in edit mode.
    fn scene_editor_box(&mut self) {
        use lumen_core::textfield::boundary;
        self.scene_open_file("crates/lumen-editor/src/fold.rs");
        self.enter_edit_mode();
        let text = self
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
    fn scene_viewer_preview(&mut self) {
        self.scene_open_file("docs/guide/files.md");
        if !self.inspector().viewer_preview {
            self.toggle_viewer_preview();
        }
    }

    fn scene_viewer_large(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = (1..=20_000)
            .map(|n| format!("let line_{n} = {n} * 2; // row {n} of 20000"))
            .collect();
        self.viewer = Some(ViewerState {
            rev: 1,
            path: "large.rs".into(),
            is_binary: false,
            size: 1_000_000,
            lines,
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.inspector_open = true;
        self.viewer_preview = false;
        self.viewer_scroll = self.viewer_scroll_for_line(14_999);
        self.set_focus(FocusArea::Viewer);
    }

    /// A terminal tab with no shell session yet: the empty pane with its Restart control.
    fn scene_terminal_empty(&mut self) {
        self.bench.show_in_primary(TabKind::Terminal);
        self.sync_open_tabs();
        self.terminal_error = None;
    }

    /// The browser panel showing the page-unavailable state after losing its connection.
    fn scene_browser_error(&mut self) {
        self.scene_browser_live();
        self.browser_ui.downloads.clear();
        self.browser_ui.preedit.clear();
        self.browser_ui.notice = Some("The DevTools port stopped answering".into());
        self.browser_ui.page.loading = false;
        self.browser_ui.load_progress = 0.0;
        self.browser_ui.status = lumen_integrations::browser::BrowserStatus::Disconnected {
            port: Some(9222),
            reason: "The browser closed the connection".into(),
        };
        self.status = StatusMessage::error(self.browser_ui.status.describe());
    }

    /// A terminal split with a settings tab docked beneath the second group.
    fn scene_nested_split(&mut self) {
        self.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal);
        if let Some(group) = self
            .dock()
            .leaf_groups()
            .into_iter()
            .find(|group| *group != 0)
        {
            self.open_tab_in_split_at(TabKind::Settings, group, DockEdge::Bottom);
        }
    }

    pub(crate) fn scene_inbox_items(&mut self) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let title = self
            .active_session()
            .map(|session| session.title.clone())
            .unwrap_or_else(|| "Session".into());
        self.push_inbox(
            &format!("Turn complete · {}", shorten(&title, 42)),
            "Finished the request and updated the workspace.",
            "turn",
            &session_id,
        );
        self.push_inbox(
            "Worker #2 Done",
            "Implemented the fix and verified targeted tests.",
            "agent",
            &session_id,
        );
        self.push_inbox(
            "Reviewer #1 Done",
            "Found one regression risk in the reconnect loop.",
            "agent",
            &session_id,
        );
        self.open_inbox();
    }

    pub(crate) fn scene_approval(&mut self) {
        self.scene_multi_agent();
        if let Ok(mut inner) = self.approval.gate.inner.lock() {
            let id = self.approval.gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            inner.pending.push(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "cargo test --offline --workspace -- --nocapture".into(),
                owner: MAIN_TURN_OWNER,
            });
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_approval_diff(&mut self) {
        self.scene_multi_agent();
        use lumen_provider::{
            ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk, PreviewLine,
        };
        let preview = ApprovalPreview {
            files: vec![PreviewFile {
                path: "crates/provider/src/native/fs_tools.rs".into(),
                kind: ChangeKind::Modified,
                base_hash: Some("0f1e2d3c4b5a69788796a5b4c3d2e1f0".into()),
                added: 2,
                removed: 1,
                hunks: vec![PreviewHunk {
                    id: "f0.h0".into(),
                    header: "@@ -412,7 +412,8 @@ fn write_file(".into(),
                    old_start: 412,
                    old_count: 5,
                    new_start: 412,
                    new_count: 6,
                    lines: vec![
                        PreviewLine {
                            kind: ChangeKindLine::Context,
                            old: Some(412),
                            new: Some(412),
                            text: "let target = resolve_tool_path(root, path, allow_outside)?;"
                                .into(),
                        },
                        PreviewLine {
                            kind: ChangeKindLine::Removed,
                            old: Some(413),
                            new: None,
                            text: "let bytes = content.as_bytes();".into(),
                        },
                        PreviewLine {
                            kind: ChangeKindLine::Added,
                            old: None,
                            new: Some(413),
                            text: "let bytes = content.as_bytes();".into(),
                        },
                        PreviewLine {
                            kind: ChangeKindLine::Added,
                            old: None,
                            new: Some(414),
                            text: "let hash = content_hash(bytes);".into(),
                        },
                        PreviewLine {
                            kind: ChangeKindLine::Context,
                            old: Some(414),
                            new: Some(415),
                            text: "match write_atomic(&target, bytes) {".into(),
                        },
                    ],
                }],
            }],
            truncated: false,
        };
        if let Ok(mut inner) = self.approval.gate.inner.lock() {
            let id = self.approval.gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            inner.pending.push(PendingApproval {
                id,
                tool: "apply_patch".into(),
                preview: Some(preview),
                detail: "apply_patch 1 file section(s)".into(),
                owner: MAIN_TURN_OWNER,
            });
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    /// Pretend a turn runs, streaming into `slot` (view tests): a turn with no provider behind it.
    pub fn simulate_turn(&mut self, slot: Option<(usize, usize)>) {
        self.turn.abort();
        let mut run = crate::turn_machine::Run::new(
            None,
            Arc::new(AtomicBool::new(false)),
            self.cwd.clone(),
            (0, 0),
        );
        run.slot = slot;
        let _ = self.turn.begin(run);
    }

    /// End a [`State::simulate_turn`].
    pub fn end_simulated_turn(&mut self) {
        self.turn.abort();
    }

    pub(crate) fn scene_approval_full(&mut self) {
        if let Ok(mut inner) = self.approval.gate.inner.lock() {
            let id = self.approval.gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            inner.pending.push(PendingApproval {
                id,
                tool: "plan_review".into(),
                preview: None,
                detail: "Edit 3 files in apps/lumen/src and run cargo test".into(),
                owner: MAIN_TURN_OWNER,
            });
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_worker_sheet(&mut self) {
        self.scene_multi_agent();
        self.open_worker_sheet(2);
    }

    pub(crate) fn scene_context_menu(&mut self) {
        self.handle_context(700.0, 180.0, Some("session.0".into()));
    }

    /// The Context panel open over a seeded session with tool activity and usage.
    pub(crate) fn scene_context_panel(&mut self) {
        if let Some(session) = self.active_session_mut()
            && !session
                .messages
                .iter()
                .any(|msg| crate::model::is_compact_summary(&msg.text))
        {
            let mut pinned = crate::model::Msg::system(format!(
                "{}\n- User: make the stream reconnect after silence\n- Assistant: updated stream.ts and backoff.ts",
                crate::model::COMPACT_MARKER
            ));
            pinned.tokens = 320;
            pinned.cached_tokens = 256;
            pinned.cost_usd = 0.0012;
            session.messages.insert(0, pinned);
            session.updated = lumen_core::timeutil::now_secs();
        }
        self.open_context_panel();
    }

    pub(crate) fn scene_app_menu_recent(&mut self) {
        if self.recent_workspaces.is_empty() {
            self.recent_workspaces
                .push(self.cwd.to_string_lossy().into_owned());
        }
        if self.recent_files.is_empty() {
            self.recent_files.push("crates/framework/src/lib.rs".into());
        }
        self.toggle_app_menu_title(crate::AppMenuId::File);
        self.app_menu_open_submenu(3);
    }

    pub(crate) fn scene_multi_agent(&mut self) {
        let now = Instant::now();
        self.agents.push(AgentRun {
            id: 1,
            role: AgentRole::Scout,
            title: "Trace reconnect and backoff paths".into(),
            prompt: "Trace reconnect and backoff paths in stream.ts and backoff.ts".into(),
            status: RunState::Done,
            detail: "Completed".into(),
            output: "stream.ts relies on a 10s heartbeat with no silence failure; backoff.ts resets delay on every message. session.updated can arrive before the initial list fetch.".into(),
            tokens: 1840,
            cost_usd: 0.004,
            elapsed_secs: 4,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            finished_secs: Some(4),
        });
        self.agents.push(AgentRun {
            id: 2,
            role: AgentRole::Reviewer,
            title: "Review sidebar store ordering race".into(),
            prompt: "Review sidebar store ordering race".into(),
            status: RunState::Running,
            detail: "read_file apps/lumen/src/state.rs · running".into(),
            output: "Checking session.updated handling against the initial list fetch…".into(),
            tokens: 640,
            cost_usd: 0.001,
            elapsed_secs: 3,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            finished_secs: None,
        });
        self.agent_counter = 2;
        self.selected_agent = Some(2);
        self.status = StatusMessage::info("Reviewing sidebar ordering race…");
    }
}
