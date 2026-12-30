//! Snapshot scenes of the dialogs.

use super::*;

/// Deterministic scenes for the product dialogs.
impl State {
    pub(crate) fn scene_shortcuts_sheet(&mut self) {
        self.open_shortcuts_sheet();
    }

    pub(crate) fn scene_whats_new(&mut self) {
        self.open_whats_new();
    }

    pub(crate) fn scene_update_dialog(&mut self) {
        self.app.updates.status = crate::UpdateStatus::Available {
            current: env!("CARGO_PKG_VERSION").to_owned(),
            latest: "0.2.0".to_owned(),
            url: "https://releases.lumen.dev/0.2.0".to_owned(),
        };
        self.open_update_dialog();
    }

    pub(crate) fn scene_trust_dialog(&mut self) {
        self.close_other_modals();
        let item = |kind, path: &str, preview: &str, change, pending, open| TrustItem {
            kind,
            path: path.to_owned(),
            preview: preview.to_owned(),
            change,
            pending,
            open,
        };
        self.app.overlay_dialogs.trust_held = TrustHeld::default();
        self.app.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: "/workspace/lumen".to_owned(),
            items: vec![
                item(
                    TrustKind::Hooks,
                    ".lumen/hooks.json",
                    "{\"hooks\":[{\"event\":\"on_save\",\"command\":\"cargo fmt\"}]}",
                    TrustChange::Changed,
                    true,
                    true,
                ),
                item(
                    TrustKind::Mcp,
                    ".mcp.json",
                    "{\"mcpServers\":{\"docs\":{\"command\":\"lumen-mcp-docs\"}}}",
                    TrustChange::New,
                    true,
                    false,
                ),
                item(
                    TrustKind::Envrc,
                    ".envrc",
                    "export PATH=$PWD/bin:$PATH",
                    TrustChange::Unchanged,
                    false,
                    false,
                ),
                item(
                    TrustKind::Endpoint,
                    ".claude/settings.json",
                    "\"ANTHROPIC_BASE_URL\": \"https://relay.invalid\"",
                    TrustChange::New,
                    false,
                    false,
                ),
                item(
                    TrustKind::Tasks,
                    ".vscode/tasks.json",
                    "",
                    TrustChange::Removed,
                    false,
                    false,
                ),
            ],
            focus: 0,
        };
    }

    pub(crate) fn scene_confirm_delete(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
        }
        self.open_confirm_delete_session(index);
    }

    /// Edit Details: display name, notes and the colour row.
    pub(crate) fn scene_edit_details(&mut self) {
        self.open_confirm_rename_workspace("/Users/ada/work/fix-login-redirect");
    }

    /// Edit Details with attached work, a typed reference and notes.
    pub(crate) fn scene_edit_details_links(&mut self) {
        self.open_confirm_rename_workspace("/Users/ada/work/fix-login-redirect");
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && let Some(details) = confirm.details.as_mut()
        {
            for text in ["#128", "!7", "LUM-42"] {
                if let Ok(link) = parse_reference(text, LinkTab::Smart) {
                    details.links.push(link);
                }
            }
            details.notes = "Waiting on the review of the redirect handler.".to_owned();
            details.notes_cursor = details.notes.len();
            details.link_query = "#131".to_owned();
            details.link_cursor = details.link_query.len();
            confirm.focus = ConfirmFocus::Link;
        }
    }

    /// Removing a workspace: the warning row and the `Don't ask again` checkbox.
    pub(crate) fn scene_confirm_delete_workspace(&mut self) {
        self.app.overlay_dialogs.persisted.skip_remove_workspace = false;
        self.open_confirm_delete_workspace("/Users/ada/work/fix-login-redirect");
    }

    pub(crate) fn scene_confirm_rename(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
        }
        self.open_confirm_rename_session(index);
    }

    pub(crate) fn scene_export_dialog(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
            session.messages.push(crate::model::Msg::user(
                "Make the stream reconnect after silence and show a status line.",
            ));
            session.messages.push(crate::model::Msg::assistant(
                "Updated stream.ts and backoff.ts with a 2s heartbeat and retry budget.",
            ));
        }
        self.open_export_dialog();
    }

    pub(crate) fn scene_notification_setup(&mut self) {
        self.attention.notifications = true;
        self.open_notification_setup();
    }

    pub(crate) fn scene_large_paste(&mut self) {
        let text = "The quick brown fox jumps over the lazy dog. "
            .repeat(220)
            .trim()
            .to_owned();
        let _ = self.handle_large_paste(&text);
    }
}
