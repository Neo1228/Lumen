//! The folder trust dialog.

use super::*;

/// One row of the workspace trust screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustItem {
    pub kind: TrustKind,
    pub path: String,
    /// The contents, with secrets and home paths hidden.
    pub preview: String,
    /// Compared with the last time the user accepted this screen.
    pub change: TrustChange,
    /// Lumen keeps it off until Trust is pressed.
    pub pending: bool,
    /// The preview is shown.
    pub open: bool,
}

/// The workspace trust card state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustState {
    pub open: bool,
    pub workspace: String,
    pub items: Vec<TrustItem>,
    pub focus: usize,
}

impl TrustState {
    /// True when accepting grants trust, not only records a review.
    #[must_use]
    pub fn needs_grant(&self) -> bool {
        self.items.iter().any(|item| item.pending)
    }
}

/// Exactly what the open trust screen showed: grants and the review record bind to these bytes.
#[derive(Debug, Default)]
pub(super) struct TrustHeld {
    pub(super) hooks: Option<Pending>,
    pub(super) mcp: Option<Pending>,
    pub(super) repo: Option<PendingRepoTrust>,
    pub(super) entries: Vec<Entry>,
}

impl State {
    // ---- workspace trust -----------------------------------------------------------

    /// Show everything the folder can execute or redirect, with what changed since the last review
    /// and what waits for trust.
    pub fn open_trust_workspace_dialog(&mut self) {
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let held = TrustHeld {
            hooks: lumen_workspace::hooks::pending_trust(&self.host.data_dir, &self.ws.cwd),
            mcp: lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd),
            repo: repo_config::pending_trust(&self.host.data_dir, &repo_config::main_root(&root)),
            entries: folder_review::review(&self.host.data_dir, &self.ws.cwd),
        };
        let items = trust_items(&root, &held);
        if items.is_empty() {
            self.status = StatusMessage::info(tr("chat_agents.ux.trust.nothing"));
            return;
        }
        self.close_other_modals();
        self.app.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: self.ws.cwd.display().to_string(),
            items,
            focus: 0,
        };
        self.app.overlay_dialogs.trust_held = held;
    }

    /// Show or hide the contents of row `index`.
    pub fn trust_toggle_item(&mut self, index: usize) {
        if let Some(item) = self.app.overlay_dialogs.trust.items.get_mut(index) {
            item.open = !item.open;
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn trust_dialog_open(&self) -> bool {
        self.app.overlay_dialogs.trust.open
    }

    pub fn trust_state(&self) -> Option<&TrustState> {
        self.app
            .overlay_dialogs
            .trust
            .open
            .then_some(&self.app.overlay_dialogs.trust)
    }

    /// Trust what waits for trust, exactly as shown, and remember the rest as reviewed.
    pub fn trust_accept(&mut self) {
        if !self.app.overlay_dialogs.trust.open {
            return;
        }
        let held = std::mem::take(&mut self.app.overlay_dialogs.trust_held);
        let granting = self.app.overlay_dialogs.trust.needs_grant();
        let mut failure = None;
        if let Some(pending) = held.hooks.as_ref() {
            match lumen_workspace::hooks::trust(&self.host.data_dir, pending) {
                Ok(()) => self.ext.forget_hooks_announcement(),
                Err(err) => failure = Some(err.to_string()),
            }
        }
        if failure.is_none()
            && let Some(pending) = held.mcp.as_ref()
        {
            match lumen_provider::trust_workspace_mcp_in(&self.host.data_dir, pending) {
                Ok(()) => self.ext.forget_mcp_announcement(),
                Err(err) => failure = Some(err.to_string()),
            }
        }
        if failure.is_none()
            && let Some(pending) = held.repo.as_ref()
        {
            failure = repo_config::trust(&self.host.data_dir, pending).err();
        }
        if failure.is_none() {
            failure = folder_review::record(&self.host.data_dir, &self.ws.cwd, &held.entries).err();
        }
        self.trust_cancel();
        if let Some(err) = failure {
            self.status =
                StatusMessage::error(tr_args("overlay.trust.failed", &[("err", Arg::Str(&err))]));
            self.push_system(self.status.text().to_owned());
        } else if granting {
            self.status = StatusMessage::success(tr("overlay.trust.trusted"));
            self.push_system(tr("overlay.trust.trusted"));
        } else {
            self.status = StatusMessage::success(tr("chat_agents.ux.trust.reviewed"));
        }
    }

    pub fn trust_cancel(&mut self) {
        self.app.overlay_dialogs.trust.open = false;
        self.app.overlay_dialogs.trust.items.clear();
        self.app.overlay_dialogs.trust_held = TrustHeld::default();
    }

    pub(super) fn trust_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.trust_cancel(),
            KeyInput::Enter => {
                if self.app.overlay_dialogs.trust.focus == 1 {
                    self.trust_accept();
                } else {
                    self.trust_cancel();
                }
            }
            KeyInput::Tab | KeyInput::BackTab | KeyInput::Left | KeyInput::Right => {
                self.app.overlay_dialogs.trust.focus =
                    1 - self.app.overlay_dialogs.trust.focus.min(1);
            }
            _ => {}
        }
        true
    }
}

/// The rows of the trust screen: the folder review, with what waits for trust marked and shown as
/// the exact text a grant would bind to.
pub(super) fn trust_items(root: &std::path::Path, held: &TrustHeld) -> Vec<TrustItem> {
    let home = lumen_common::host::home_dir();
    let safe = |text: &str| lumen_share::redact_text(text.trim(), home.as_deref()).0;
    let mut items: Vec<TrustItem> = held
        .entries
        .iter()
        .map(|entry| TrustItem {
            kind: entry.source,
            path: entry.path.clone(),
            preview: safe(&entry.text),
            change: entry.change,
            pending: false,
            open: false,
        })
        .collect();
    let mut waiting: Vec<(TrustKind, PathBuf, &str, bool)> = Vec::new();
    for (kind, pending) in [(TrustKind::Hooks, &held.hooks), (TrustKind::Mcp, &held.mcp)] {
        if let Some(pending) = pending {
            for (path, text) in &pending.files {
                waiting.push((kind, path.clone(), text, pending.changed));
            }
        }
    }
    if let Some(pending) = &held.repo {
        let path = repo_config::repo_file(&pending.root);
        waiting.push((
            TrustKind::RepoSettings,
            path,
            &pending.text,
            pending.changed,
        ));
    }
    let same_file = |a: &std::path::Path, b: &std::path::Path| {
        matches!(
            (
                lumen_common::paths::canonicalize(a),
                lumen_common::paths::canonicalize(b),
            ),
            (Ok(a), Ok(b)) if a == b
        )
    };
    for (kind, path, text, changed) in waiting {
        let change = if changed {
            TrustChange::Changed
        } else {
            TrustChange::New
        };
        let found = items
            .iter_mut()
            .find(|item| item.kind == kind && same_file(&root.join(&item.path), &path));
        if let Some(item) = found {
            item.preview = safe(text);
            item.pending = true;
            item.open = true;
            if item.change == TrustChange::Unchanged {
                item.change = change;
            }
        } else {
            items.push(TrustItem {
                kind,
                path: safe(&path.to_string_lossy()),
                preview: safe(text),
                change,
                pending: true,
                open: true,
            });
        }
    }
    // Above the file text, where the line limit of the screen cannot cut it off.
    for item in &mut items {
        if item.kind == TrustKind::Hooks {
            let text = held
                .hooks
                .iter()
                .flat_map(|pending| &pending.files)
                .find(|(path, _)| same_file(&root.join(&item.path), path))
                .map(|(_, text)| text.as_str())
                .or_else(|| {
                    held.entries
                        .iter()
                        .find(|entry| entry.source == item.kind && entry.path == item.path)
                        .map(|entry| entry.text.as_str())
                });
            if let Some(note) = text.and_then(crate::hooks_trust::review_note) {
                item.preview = format!("{}\n\n{}", safe(&note), item.preview);
            }
        }
    }
    if !items.iter().any(|item| item.open)
        && let Some(item) = items
            .iter_mut()
            .find(|item| item.change != TrustChange::Unchanged)
    {
        item.open = true;
    }
    items
}
