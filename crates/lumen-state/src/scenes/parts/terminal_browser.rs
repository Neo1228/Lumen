//! TerminalBrowser: scenes for `lumen --scene <name>`.
//!
//! Only the TerminalBrowser owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use lumen_integrations::browser::{LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind};

use super::super::SceneBuilder;
use crate::State;
use crate::remote_hosts::RemoteTab;
use crate::terminal_browser_parts::{ForwardError, PortsDialog};

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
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
    ("quick-editor", |state| {
        state.scene_terminal_quick_menu();
        state.quick_editor_edit(0);
    }),
    ("quick-delete", |state| {
        state.scene_terminal_quick_menu();
        state.quick_delete_ask(0);
    }),
    ("ports-details", |state| {
        state.scene_ports();
        state.ports_show_details(3000);
    }),
    ("ports-forward", |state| {
        state.scene_ports();
        state.ports_open_forward(Some(3000));
    }),
    ("ports-forward-error", |state| {
        state.scene_ports();
        state.ports_open_forward(Some(3000));
        if let Some(PortsDialog::Forward(form)) = state.parts.terminal_browser.ports.dialog.as_mut()
        {
            form.label = "dev-server".into();
            form.error = Some(ForwardError::PortInUse(3000));
        }
    }),
    ("remote-sidebar", |state| {
        state.scene_remote_hosts();
    }),
    ("dark-remote-sidebar", |state| {
        state.set_theme(true);
        state.scene_remote_hosts();
    }),
    ("dark-remote-ports", |state| {
        state.set_theme(true);
        state.scene_ports();
        state.scene_remote_hosts();
    }),
    ("remote-ports", |state| {
        state.scene_ports();
        state.scene_remote_hosts();
    }),
    ("ko-remote-ports", |state| {
        state.set_language(crate::settings::Lang::Ko);
        state.scene_ports();
        state.scene_remote_hosts();
    }),
    ("remote-chat", |state| {
        state.scene_remote_chat();
    }),
    ("light-ko-remote-chat", |state| {
        state.set_theme(false);
        state.set_language(crate::settings::Lang::Ko);
        state.scene_remote_chat();
    }),
    ("remote-askpass", |state| {
        state.scene_remote_askpass();
    }),
    ("remote-search-files", |state| {
        state.scene_remote_panel(RemoteTab::Files);
    }),
    ("dark-remote-search-text", |state| {
        state.set_theme(true);
        state.scene_remote_panel(RemoteTab::Text);
    }),
    ("remote-changes", |state| {
        state.set_theme(false);
        state.scene_remote_panel(RemoteTab::Changes);
    }),
    ("dark-ko-remote-changes", |state| {
        state.set_theme(true);
        state.set_language(crate::settings::Lang::Ko);
        state.scene_remote_panel(RemoteTab::Changes);
    }),
    ("remote-folders", |state| {
        state.set_theme(false);
        state.scene_remote_panel(RemoteTab::Folders);
    }),
    ("remote-worktrees", |state| {
        state.set_theme(false);
        state.scene_remote_panel(RemoteTab::Worktrees);
    }),
    ("ko-remote-model", |state| {
        state.set_language(crate::settings::Lang::Ko);
        state.scene_remote_panel(RemoteTab::Model);
    }),
    ("dark-remote-setup", |state| {
        state.set_theme(true);
        state.scene_remote_panel(RemoteTab::Setup);
    }),
    ("light-ko-remote-setup", |state| {
        state.set_theme(false);
        state.set_language(crate::settings::Lang::Ko);
        state.scene_remote_panel(RemoteTab::Setup);
    }),
    ("ssh-add-host", |state| {
        state.scene_ports();
        state.ws.nav.overlay = crate::NavOverlay::Ssh;
        state.ssh_add_open();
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
    /// Browser panel with a prompt over the page.
    fn scene_browser_prompt(&mut self, kind: PagePromptKind) {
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
    fn scene_browser_load_failure(&mut self) {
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
