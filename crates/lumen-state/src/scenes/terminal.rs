//! Terminal, ports and remote host scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("split", |state| state.toggle_split_terminal()),
    ("terminal-empty", |state| state.scene_terminal_empty()),
    ("terminal-floating", |state| state.scene_floating_terminal()),
    ("light-terminal-floating", |state| {
        state.set_theme(false);
        state.scene_floating_terminal();
    }),
    ("terminal-quick-menu", |state| {
        state.scene_terminal_quick_menu()
    }),
    ("light-terminal-quick-menu", |state| {
        state.set_theme(false);
        state.scene_terminal_quick_menu();
    }),
    ("light-quick-menu", |state| {
        state.set_theme(false);
        state.scene_quick_menu();
    }),
    ("light-terminal-empty", |state| {
        state.set_theme(false);
        state.scene_terminal_empty();
    }),
    ("nested", |state| state.scene_nested_split()),
    ("nested-light", |state| {
        state.set_theme(false);
        state.scene_nested_split();
    }),
    ("quick-commands", |state| state.scene_quick_manage()),
    ("quick-menu", |state| state.scene_quick_menu()),
    ("ports", |state| state.scene_ports()),
    ("light-quick-commands", |state| {
        state.set_theme(false);
        state.scene_quick_manage();
    }),
    ("light-ports", |state| {
        state.set_theme(false);
        state.scene_ports();
    }),
    ("terminal-chips", |state| state.scene_terminal_chips()),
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
];

impl State {
    /// A terminal tab with no shell session yet: the empty pane with its Restart control.
    pub(crate) fn scene_terminal_empty(&mut self) {
        self.layout.bench.show_in_primary(TabKind::Terminal);
        self.sync_open_tabs();
        self.terms.terminal_error = None;
    }

    /// A terminal split with a second chat docked beneath the second group.
    pub(super) fn scene_nested_split(&mut self) {
        let chat = self.active_session().map(|session| session.id.clone());
        self.new_session();
        let second = self.active_session().map(|session| session.id.clone());
        // Two empty chats would both draw the landing page.
        self.push_system("Ready to review.");
        if let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| Some(&session.id) == chat.as_ref())
        {
            self.select_session(index);
        }
        self.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal);
        if let Some(group) = self
            .dock()
            .leaf_groups()
            .into_iter()
            .find(|group| *group != 0)
        {
            self.open_tab_in_split_at(
                TabKind::Session(second.unwrap_or_default()),
                group,
                DockEdge::Bottom,
            );
        }
    }
}
