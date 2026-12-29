//! Browser and plugin scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("browser-live", |state| state.scene_browser_live()),
    ("browser-error", |state| state.scene_browser_error()),
    ("browser-history", |state| state.scene_browser_history()),
    ("browser-bookmarks", |state| {
        state.scene_browser_history();
        state.preview.browser_ui.overlay = crate::BrowserOverlay::Bookmarks;
    }),
    ("browser-newtab", |state| state.scene_browser_new_tab()),
    ("light-browser-error", |state| {
        state.set_theme(false);
        state.scene_browser_error();
    }),
    // --- Plugins (format 2) ---
    ("plugin-detail", |state| state.scene_plugin_detail()),
    ("plugin-consent", |state| state.scene_plugin_consent()),
    ("plugin-page", |state| state.scene_plugin_page()),
    ("ko-plugin-detail", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_detail();
    }),
    ("ko-plugin-consent", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_consent();
    }),
    ("light-plugin-page", |state| {
        state.set_theme(false);
        state.scene_plugin_page();
    }),
    ("ko-plugin-page", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_page();
    }),
    ("plugin-gallery", |state| state.scene_plugin_gallery()),
    ("ko-plugin-gallery", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_gallery();
    }),
    ("split-chat-browser", |state| {
        state.scene_split_chat_browser();
    }),
    ("light-browser-newtab", |state| {
        state.set_theme(false);
        state.scene_browser_new_tab();
    }),
    ("browser-reload-menu", |state| {
        state.scene_browser_live();
        state.parts.terminal_browser.browser.reload_menu = true;
    }),
    ("browser-suggestions", |state| {
        state.scene_browser_live();
        state.preview.browser_ui.address = "docs".into();
        state.preview.browser_ui.bookmarks = vec![crate::browser::BrowserBookmark {
            url: "https://docs.lumen.test/".into(),
            title: "Lumen Docs".into(),
        }];
        state.preview.browser_ui.history = vec![
            lumen_integrations::browser::BrowserHistoryEntry {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide".into(),
                visited_unix: 1,
            },
            lumen_integrations::browser::BrowserHistoryEntry {
                url: "http://localhost:3000/docs".into(),
                title: "Local app".into(),
                visited_unix: 0,
            },
        ];
        state
            .parts
            .terminal_browser
            .focus_for_scene("browser.address");
    }),
    ("browser-load-failure", |state| {
        state.scene_browser_load_failure();
    }),
    ("browser-prompt-auth", |state| {
        state.scene_browser_prompt(PagePromptKind::HttpAuth { retry: true });
    }),
    ("browser-prompt-confirm", |state| {
        state.scene_browser_prompt(PagePromptKind::Confirm);
    }),
    ("browser-prompt-file", |state| {
        state.scene_browser_prompt(PagePromptKind::FileChooser { multiple: true });
    }),
];

impl State {
    /// The browser panel showing the page-unavailable state after losing its connection.
    pub(super) fn scene_browser_error(&mut self) {
        self.scene_browser_live();
        self.preview.browser_ui.downloads.clear();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = Some("The DevTools port stopped answering".into());
        self.preview.browser_ui.page.loading = false;
        self.preview.browser_ui.load_progress = 0.0;
        self.preview.browser_ui.status = lumen_integrations::browser::BrowserStatus::Disconnected {
            port: Some(9222),
            reason: "The browser closed the connection".into(),
        };
        self.status =
            StatusMessage::error(crate::browser_status_text(&self.preview.browser_ui.status));
    }

    /// The chat on the left and the browser page in its own pane on the right.
    pub(super) fn scene_split_chat_browser(&mut self) {
        self.scene_browser_live();
        self.split_tab_by_key("tab.browser", SplitAxis::Horizontal);
    }

    /// Browser panel with a prompt over the page.
    pub(super) fn scene_browser_prompt(&mut self, kind: PagePromptKind) {
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.downloads.clear();
        // Every desktop the app ships on has a file dialog; the scene shows that upload card.
        self.preview.browser_ui.file_chooser = true;
        self.preview.browser_ui.prompt = Some(PagePrompt {
            id: 1,
            kind,
            origin: "https://docs.lumen.test".into(),
            message: "Discard the unsaved draft and reload the guide?".into(),
            default_text: String::new(),
        });
    }

    /// Browser panel showing a refused connection to a local dev server.
    pub(super) fn scene_browser_load_failure(&mut self) {
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.downloads.clear();
        self.preview.browser_ui.page.loading = false;
        self.preview.browser_ui.load_failure = Some(LoadFailure {
            url: "http://localhost:3000/".into(),
            error: "net::ERR_CONNECTION_REFUSED".into(),
            kind: LoadFailureKind::Refused,
        });
    }
}
