//! Notification inbox and attention (hook) jobs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::PageKind;
use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::notify::ToastKind;
use crate::os::{notify_desktop, play_system_sound};
use crate::settings::NotifySound;
use crate::status::StatusMessage;
use crate::types::{CenterTab, InboxEntry, WorkspaceMeta};
use crate::util::shorten;

/// Notification inbox entries kept (newest first).
pub(crate) const INBOX_MAX: usize = 50;

/// Tells the plugins about new worktrees (`on_worktree_created`) without holding up the worker.
#[derive(Clone)]
pub(crate) struct WorktreeNotice {
    runtime: Arc<lumen_workspace::plugins::v2::runtime::PluginRuntime>,
    commands: Vec<String>,
    failures: std::sync::mpsc::Sender<String>,
    running: Arc<AtomicUsize>,
}

impl WorktreeNotice {
    /// The worktree `path` of the repository `root` was made on `branch`.
    pub(crate) fn created(&self, root: &Path, path: &Path, branch: &str) {
        let event = lumen_workspace::hooks::SETUP_EVENT;
        let payload = serde_json::json!({
            "event": event,
            "workspace": path.to_string_lossy(),
            "repository": root.to_string_lossy(),
            "branch": branch,
        });
        let (told, path) = (self.clone(), path.to_path_buf());
        self.running.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(lumen_i18n::inherit(move || {
            let text = payload.to_string();
            for failure in run_plugin_commands(&path, event, &text, &told.commands) {
                let _ = told.failures.send(failure);
            }
            told.runtime.fire_hook(event, &payload);
            told.running.fetch_sub(1, Ordering::SeqCst);
        }));
    }
}

/// Run the hook commands of format-1 plugins; one status line per failed command.
fn run_plugin_commands(cwd: &Path, event: &str, payload: &str, commands: &[String]) -> Vec<String> {
    lumen_workspace::hooks::run_commands(cwd, event, payload, commands)
        .iter()
        .filter(|outcome| !outcome.ok)
        .map(|outcome| {
            lumen_i18n::tr_with(
                "korean.msg.plugin_hook_failed",
                &[("a1", &(shorten(&outcome.command, 36)))],
            )
        })
        .collect()
}

/// Completion side effects (user hooks, plugin hooks, desktop notification).
struct AttentionJob {
    cwd: PathBuf,
    event: &'static str,
    payload: String,
    notify: bool,
    /// Run the user `LUMEN_NOTIFY_CMD` hook (independent of foreground focus).
    notify_command: bool,
    /// Per-event notification sound chosen in Settings (None when sounds are off).
    sound: Option<NotifySound>,
    /// Playback volume in percent and the user's own sound file (empty: the system sound).
    sound_volume: u8,
    sound_custom: String,
    title: String,
    body: String,
    plugin_commands: Vec<String>,
}

impl AttentionJob {
    /// Run everything; returns one status line per failed step.
    pub(super) fn run(self, data_dir: &Path) -> Vec<String> {
        let mut failures = Vec::new();
        if self.notify && crate::notify::host_delivery_allowed() {
            notify_desktop(&self.title, &self.body);
            if let Some(sound) = self.sound {
                play_system_sound(sound, self.sound_volume, &self.sound_custom);
            }
        }
        // Workspace hooks run only after the user trusted that exact file (`lumen_workspace::hooks::trust`).
        for outcome in
            lumen_workspace::hooks::run_event(data_dir, &self.cwd, self.event, &self.payload)
        {
            if !outcome.ok {
                failures.push(lumen_i18n::tr_with(
                    "korean.msg.hook_failed",
                    &[("a1", &(shorten(&outcome.command, 40)))],
                ));
            }
        }
        failures.extend(run_plugin_commands(
            &self.cwd,
            self.event,
            &self.payload,
            &self.plugin_commands,
        ));
        if self.notify_command
            && let Some(outcome) =
                lumen_workspace::hooks::run_notify_command(&self.cwd, &self.payload)
            && !outcome.ok
        {
            failures.push(lumen_i18n::tr_with(
                "korean.msg.notify_hook_failed",
                &[("a1", &(shorten(&outcome.command, 36)))],
            ));
        }
        failures
    }
}

impl State {
    pub fn active_workspace_meta(&self) -> Option<&WorkspaceMeta> {
        let key = self.ws.cwd.to_string_lossy().into_owned();
        self.ws.workspace_meta.get(&key)
    }

    pub fn open_inbox(&mut self) {
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(PageKind::Inbox);
        self.save();
    }

    pub fn toggle_inbox(&mut self) {
        self.set_focused_group(PRIMARY_GROUP);
        if self.center_tab() == CenterTab::Inbox {
            self.close_page();
        } else {
            self.open_inbox();
        }
    }

    pub fn unread_count(&self) -> usize {
        self.attention
            .inbox
            .iter()
            .filter(|entry| !entry.read)
            .count()
    }

    /// The rail bell's dot: an unread inbox entry, or an agent in some workspace that needs the
    /// user (waiting for an approval) or finished while the user was elsewhere.
    pub fn inbox_attention(&self) -> bool {
        self.unread_count() > 0
            || self
                .workspace_list_view()
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .any(|row| row.needs_you || row.unread)
    }

    pub fn toggle_inbox_unread(&mut self, index: usize) {
        if let Some(entry) = self.attention.inbox.get_mut(index) {
            entry.read = !entry.read;
        }
        self.save();
    }

    pub fn mark_all_inbox_read(&mut self) {
        for entry in &mut self.attention.inbox {
            entry.read = true;
        }
        for session in &mut self.chats.sessions {
            session.unread = false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.inbox_marked_read"));
        self.save();
    }

    pub fn clear_inbox(&mut self) {
        self.attention.inbox.clear();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.inbox_cleared"));
        self.save();
    }

    /// Remove one inbox entry; false when `index` is out of range.
    pub fn clear_inbox_entry(&mut self, index: usize) -> bool {
        if index >= self.attention.inbox.len() {
            return false;
        }
        self.attention.inbox.remove(index);
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.inbox_entry_cleared"));
        self.save();
        true
    }

    pub fn select_inbox_entry(&mut self, index: usize) {
        let Some(entry) = self.attention.inbox.get_mut(index) else {
            return;
        };
        entry.read = true;
        let session_id = entry.session_id.clone();
        if !self.open_notice_target(&session_id) {
            // The target is gone: stay on the Inbox so the active tab and the pane agree.
            self.report_missing_target();
            self.save();
        }
    }

    pub(super) fn is_workspace_muted(&self, path: &Path) -> bool {
        self.attention.is_muted(path)
    }

    pub(super) fn push_inbox(&mut self, title: &str, body: &str, kind: &str, session_id: &str) {
        let id = self
            .attention
            .inbox
            .iter()
            .map(|entry| entry.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.attention.inbox.insert(
            0,
            InboxEntry {
                extra: Default::default(),
                id,
                session_id: session_id.to_owned(),
                title: title.to_owned(),
                body: body.to_owned(),
                kind: kind.to_owned(),
                ts: now_secs(),
                read: false,
            },
        );
        self.attention.inbox.truncate(INBOX_MAX);
    }

    pub(super) fn complete_attention_in(
        &mut self,
        session_id: &str,
        cwd: &Path,
        title: &str,
        body: &str,
        kind: &str,
    ) {
        let active_id = self.active_session().map(|session| session.id.clone());
        self.push_inbox(title, body, kind, session_id);
        if matches!(kind, "turn" | "agent" | "error") {
            let glyph = if kind == "agent" {
                "lumen".to_owned()
            } else {
                self.models.provider.clone()
            };
            self.mark_workspace_unread(cwd, &glyph);
        }
        let viewing =
            active_id.as_deref() == Some(session_id) && self.center_tab() == CenterTab::Chat;
        if !(viewing && kind == "turn") {
            self.push_toast(ToastKind::from_kind(kind), title, body, session_id, None);
        }
        if viewing
            && kind == "turn"
            && let Some(entry) = self.attention.inbox.first_mut()
        {
            // The user watched this turn finish: keep the record, skip the unread dot.
            entry.read = true;
        }
        if !viewing
            && let Some(session) = self
                .chats
                .sessions
                .iter_mut()
                .find(|session| session.id == session_id)
        {
            session.unread = true;
        }
        let payload = serde_json::json!({
            "event": kind,
            "session_id": session_id,
            "title": title,
            "body": body,
            "workspace": cwd.to_string_lossy(),
            "ts": now_secs(),
        });
        let event = if kind == "agent" {
            "on_agent_complete"
        } else {
            "on_turn_complete"
        };
        let decision = self.delivery_decision(kind, cwd, false);
        let delivery_kind = match kind {
            "turn" => "turn",
            "agent" => "agent",
            "approval" => "approval",
            "error" => "error",
            "job" => "job",
            _ => "notification",
        };
        self.record_delivery(delivery_kind, decision);
        self.push_to_phones(delivery_kind, decision, title, body, Some(session_id));
        let notify = decision.desktop;
        let notify_command = self.attention.notifications
            && !self.is_workspace_muted(cwd)
            && self.app.settings_ui.prefs.notifies_kind(kind);
        let sound = self.delivery_sound_choice(kind, decision);
        self.plugin_fire_hook(event, &payload.to_string());
        // Hooks and desktop notifications can take seconds: never run them on the UI thread.
        let job = AttentionJob {
            cwd: cwd.to_path_buf(),
            event,
            payload: payload.to_string(),
            notify,
            notify_command,
            sound,
            sound_volume: self.app.settings_ui.prefs.notification_volume,
            sound_custom: self.app.settings_ui.prefs.notification_custom_file.clone(),
            title: title.to_owned(),
            body: body.to_owned(),
            plugin_commands: lumen_workspace::plugins::hook_commands(&self.ext.plugins, event),
        };
        self.spawn_attention_job(job);
    }

    /// Run the user hooks configured for `event` in `cwd` on a worker. Failures come back through
    /// the status line on tick; `has_pending_io` stays true until the worker ends.
    pub(crate) fn run_event_hooks(&self, cwd: &Path, event: &'static str, payload: String) {
        self.plugin_fire_hook(event, &payload);
        self.spawn_attention_job(AttentionJob {
            cwd: cwd.to_path_buf(),
            event,
            payload,
            notify: false,
            notify_command: false,
            sound: None,
            sound_volume: 0,
            sound_custom: String::new(),
            title: String::new(),
            body: String::new(),
            plugin_commands: lumen_workspace::plugins::hook_commands(&self.ext.plugins, event),
        });
    }

    /// What tells the plugins that a worktree was made; for the worker that makes it.
    pub(crate) fn worktree_notice(&self) -> WorktreeNotice {
        WorktreeNotice {
            runtime: Arc::clone(&self.ext.plugin_host.runtime),
            commands: lumen_workspace::plugins::hook_commands(
                &self.ext.plugins,
                lumen_workspace::hooks::SETUP_EVENT,
            ),
            failures: self.chat.approval.hook_tx.clone(),
            running: Arc::clone(&self.chat.approval.hooks_running),
        }
    }

    fn spawn_attention_job(&self, job: AttentionJob) {
        let tx = self.chat.approval.hook_tx.clone();
        let running = Arc::clone(&self.chat.approval.hooks_running);
        let data_dir = self.host.data_dir.clone();
        running.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(lumen_i18n::inherit(move || {
            for failure in job.run(&data_dir) {
                let _ = tx.send(failure);
            }
            running.fetch_sub(1, Ordering::SeqCst);
        }));
    }
}
