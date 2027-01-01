//! Quick pickers, shortcuts, status bar and inspector scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("quick", |state| {
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("jump", |state| state.open_jump_picker()),
    ("jump-filter-menu", |state| {
        state.open_jump_picker();
        state.toggle_jump_filter_menu();
    }),
    ("light-jump-filter-menu", |state| {
        state.set_theme(false);
        state.open_jump_picker();
        state.toggle_jump_filter_menu();
    }),
    // QA hook: `LUMEN_SCENE_PANE=<slug>[:light][:ko]` opens one settings pane.
    ("pane-env", |state| {
        let spec = lumen_common::proc::login_env::var("LUMEN_SCENE_PANE")
            .unwrap_or_else(|_| "editor:light".to_owned());
        state.apply_pane_scene(&spec);
    }),
    ("shortcuts", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    ("shortcuts-recording", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
        state.scene_shortcut_recording();
    }),
    ("stats", |state| state.scene_stats()),
    ("light-stats", |state| {
        state.set_theme(false);
        state.scene_stats();
    }),
    ("ko-stats", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_stats();
    }),
    ("status-segments", |state| state.scene_status_segments()),
    ("resources-popover", |state| {
        state.scene_status_segments();
        state.toggle_resources_panel();
    }),
    ("accounts-popover", |state| {
        // Accounts named like their services, so the rows read the same in every language.
        for (name, url, model) in [
            (
                "OpenGateway",
                "https://apis.opengateway.ai/v1",
                "deepseek/deepseek-v4.1-flash-eco",
            ),
            (
                "DeepSeek",
                "https://api.deepseek.com/v1",
                "deepseek/deepseek-v4.1-flash-eco",
            ),
        ] {
            let _ = state.accounts_save_profile(None, name, url, "sk-scene-0001", model, "");
        }
        state.accounts_select("opengateway");
        state.toggle_accounts_panel();
    }),
    ("pet", |state| state.scene_pet()),
    ("light-quick", |state| {
        state.set_theme(false);
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("light-shortcuts", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    // ---- end git depth scenes ----
    // Product dialogs: shortcut sheet, what's new, update, trust, confirmations, export,
    // notification setup and large paste.
    ("shortcuts-sheet", |state| state.scene_shortcuts_sheet()),
    ("light-shortcuts-sheet", |state| {
        state.set_theme(false);
        state.scene_shortcuts_sheet();
    }),
    ("new-tab-menu", |state| state.scene_new_tab_menu()),
    ("usage-popover", |state| state.scene_usage_popover()),
    ("inspector-sessions", |state| {
        state.scene_inspector_sessions(24)
    }),
    ("dark-inspector-sessions", |state| {
        state.set_theme(true);
        state.scene_inspector_sessions(24);
    }),
    ("light-inspector-sessions", |state| {
        state.set_theme(false);
        state.scene_inspector_sessions(24);
    }),
    ("ko-inspector-sessions", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_inspector_sessions(24);
    }),
    ("inspector-sessions-empty", |state| {
        state.scene_inspector_sessions(0);
    }),
    ("inspector-tabs-narrow", |state| {
        state.scene_inspector_tabs_narrow();
    }),
    ("inspector-tabs-menu", |state| {
        state.scene_inspector_tabs_narrow();
        state.open_inspector_tabs_menu(&["checks", "search", "notes"]);
    }),
];

impl State {
    /// The inspector's sessions tab listing `count` past agent sessions.
    pub(super) fn scene_inspector_sessions(&mut self, count: usize) {
        const TITLES: [&str; 6] = [
            "Retry the upload when the connection drops",
            "Add a dark theme to the settings page",
            "Why does the release build take twelve minutes?",
            "Rename the worker pool and update every caller in the workspace",
            "Write tests for the date parser",
            "",
        ];
        self.set_inspector_tab(InspectorTab::Agents);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let sessions = (0..count)
            .map(|n| AgentSessionEntry {
                agent: if n % 3 == 1 { "codex" } else { "claude" },
                id: format!("session-{n}"),
                title: TITLES[n % TITLES.len()].to_owned(),
                updated: now.saturating_sub(600 + n as u64 * 7_200),
                tokens: 12_000,
                model: String::new(),
                preview: "Done. The tests pass and the change is ready to review.".to_owned(),
            })
            .collect();
        self.set_agent_sessions_for_scene(sessions);
    }

    /// The sessions tab in the narrowest inspector: the tabs that do not fit are behind a button.
    pub(super) fn scene_inspector_tabs_narrow(&mut self) {
        self.scene_inspector_sessions(24);
        self.layout.inspector_width = 220.0;
    }
}
