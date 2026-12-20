//! TerminalBrowser: scenes for `lumen --scene <name>`.
//!
//! Only the TerminalBrowser owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use lumen_integrations::browser::{LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind};

use super::super::SceneBuilder;
use crate::State;
use crate::terminal_browser_parts::{ForwardError, PortsDialog};

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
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
    ("ssh-add-host", |state| {
        state.scene_ports();
        state.nav.overlay = crate::NavOverlay::Ssh;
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
        self.browser_ui.preedit.clear();
        self.browser_ui.notice = None;
        self.browser_ui.downloads.clear();
        self.browser_ui.prompt = Some(PagePrompt {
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
        self.browser_ui.preedit.clear();
        self.browser_ui.notice = None;
        self.browser_ui.downloads.clear();
        self.browser_ui.page.loading = false;
        self.browser_ui.load_failure = Some(LoadFailure {
            url: "http://localhost:3000/".into(),
            error: "net::ERR_CONNECTION_REFUSED".into(),
            kind: LoadFailureKind::Refused,
        });
    }
}
