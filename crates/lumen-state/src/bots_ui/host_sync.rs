//! Keeping the pane in step with the bot host and the files on disk.

use super::*;

/// How often the connectors and schedules are looked at.
pub(super) const POLL: Duration = Duration::from_millis(700);

#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn bot_secrets(data_dir: &std::path::Path, legacy: PathBuf) -> KeychainSecretStore {
    KeychainSecretStore::new(data_dir.to_path_buf(), legacy)
}

/// Tests must never read or write the developer's real credential store.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn bot_secrets(data_dir: &std::path::Path, legacy: PathBuf) -> KeychainSecretStore {
    let store = Arc::new(lumen_common::secrets::SecretStore::file_only(data_dir));
    KeychainSecretStore::with_store(data_dir.to_path_buf(), legacy, store)
}

/// Safe mode starts no connectors and no schedules.
pub(super) const fn background_allowed(wanted: bool, safe_mode: bool) -> bool {
    wanted && !safe_mode
}

impl BotsUi {
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let root = data_dir.join("bots");
        let store = BotStore::new(root.clone());
        // Tokens live in the OS credential store; the older plaintext file moves in on first use.
        let secrets = Arc::new(bot_secrets(data_dir, root.join("secrets.json")));
        let hub = Arc::new(Hub::default());
        let deps = HostDeps {
            store: store.clone(),
            secrets: Arc::<KeychainSecretStore>::clone(&secrets),
            runner: Arc::new(ProviderRunner::discovering()),
            hub: Arc::clone(&hub),
            state_dir: Some(root.join("state")),
            poll_secs: 25,
            imessage_sender: None,
        };
        let prefs_path = root.join("prefs.json");
        // Stamped before the reads: a write in between is read again on the next tick.
        let disk = disk_stamps(data_dir);
        let prefs = read_prefs(&prefs_path).unwrap_or_default();
        let bots = store.load();
        let room_store = RoomStore::new(root.clone());
        let rooms = room_store.load();
        Self {
            store,
            secrets,
            manager: BotManager::new(deps),
            lease: ServiceLease::new(data_dir),
            data_dir: data_dir.to_path_buf(),
            disk,
            restarts: Restarts::default(),
            hub,
            bots,
            prefs,
            selected: None,
            selected_item: None,
            templates: TemplatesUi::default(),
            new_open: false,
            new_avatar: 0,
            import_open: false,
            import_source: 0,
            share_open: false,
            share_active: false,
            share_memory: true,
            share_skills: true,
            share_copied: false,
            collapsed: false,
            empty_dismissed: false,
            search_open: false,
            open_chats: Vec::new(),
            activity: activity::ActivityCache::default(),
            sidebar_scroll: 0.0,
            connector_open: None,
            page: BotPage::default(),
            room_store,
            rooms,
            last_sweep: None,
            scene: false,
            last_poll: None,
            fingerprint: 0,
            notify_marks: std::collections::HashMap::new(),
            prefs_path,
            save_error: None,
        }
    }

    /// Only the process holding the lease runs hosts: every call that starts one comes here.
    pub(super) fn sync(&mut self) {
        let effective = apply_rooms(&self.bots, &self.rooms);
        self.manager
            .sync(&effective, self.prefs.enabled && self.lease.held());
    }

    /// Say whether this process may run connectors and schedules, and start them when it is
    /// the one that gets to.
    pub(crate) fn set_background(&mut self, wanted: bool) {
        let wanted = background_allowed(wanted, lumen_common::safe_mode::active());
        self.lease.set_wanted(wanted);
        if wanted {
            self.take_over();
        } else {
            self.sync();
        }
    }

    /// Become the running process when no other one is. True when that happened now.
    pub(super) fn take_over(&mut self) -> bool {
        let waited = self.lease.elsewhere();
        if !self.lease.acquire() {
            return false;
        }
        // The last holder may have run schedules and saved since this process read them.
        self.disk = Default::default();
        self.refresh_from_disk();
        self.restarts.take(&self.data_dir);
        self.sync();
        waited
    }

    pub(crate) const fn runs_services(&self) -> bool {
        self.lease.held()
    }

    /// Read what other processes changed. True when `automations.json` changed.
    pub(super) fn refresh_from_disk(&mut self) -> bool {
        if self.scene {
            return false;
        }
        let now = disk_stamps(&self.data_dir);
        let [list, prefs, rooms, automations] = std::array::from_fn(|i| now[i] != self.disk[i]);
        self.disk = now;
        if list {
            let mut next = self.store.load();
            keep_run_marks(&self.bots, &mut next);
            self.bots = next;
        }
        if prefs && let Some(saved) = read_prefs(&self.prefs_path) {
            self.prefs = saved;
        }
        if rooms {
            self.rooms = self.room_store.load();
        }
        let restart = if self.lease.held() {
            self.restarts.take(&self.data_dir)
        } else {
            Default::default()
        };
        for id in &restart {
            self.manager.restart(id);
        }
        if list || prefs || rooms || !restart.is_empty() {
            self.sync();
        }
        automations
    }

    /// Restart one bot's host after its tokens changed, here or in the process that runs it.
    pub(super) fn restart_host(&mut self, bot_id: &str) {
        self.manager.restart(bot_id);
        if self.lease.elsewhere()
            && let Err(err) = request_restart(&self.data_dir, bot_id)
        {
            self.save_error = Some(lumen_i18n::error_text::localize(&err.to_string()));
        }
    }

    /// The combined system prompt and folder of the bot whose home chat is `session_id`.
    pub(crate) fn chat_binding_for(&self, session_id: &str) -> Option<(PathBuf, String)> {
        let bot = self
            .bots
            .iter()
            .find(|bot| !bot.home_session.is_empty() && bot.home_session == session_id)?;
        let cwd = lumen_bots::runner::resolve_cwd(&self.store, bot).ok()?;
        let system = lumen_bots::runner::load_system(&self.store, bot, "Lumen chat");
        Some((cwd, system))
    }

    pub(super) fn save_bots(&mut self) {
        if let Err(err) = self.store.save(&self.bots) {
            self.save_error = Some(lumen_i18n::error_text::localize(&err.to_string()));
        }
    }

    pub(super) fn save_prefs(&mut self) {
        if let Some(parent) = self.prefs_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.prefs)
            && let Err(err) = lumen_core::fsutil::write_private(&self.prefs_path, text)
        {
            self.save_error = Some(lumen_i18n::error_text::localize(&err.to_string()));
        }
    }

    pub(super) fn bot_mut(&mut self) -> Option<&mut Bot> {
        let id = self.selected.clone()?;
        self.bots.iter_mut().find(|bot| bot.id == id)
    }

    pub(super) fn selected_bot(&self) -> Option<&Bot> {
        let id = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.id == id)
    }

    /// Service due work that is not host I/O: PR watch polls, verified webhooks and the
    /// workspace cleanup sweep. Returns true when bots were saved.
    pub(super) fn service_due(&mut self, now: u64) -> bool {
        let mut saved = false;
        for bot in &mut self.bots {
            if self.manager.poll_pr_watch(bot, now) {
                saved = true;
            }
        }
        for missed in self.hub.take_missed() {
            let Some(bot) = self.bots.iter().find(|bot| bot.id == missed.bot_id) else {
                continue;
            };
            let note = lumen_i18n::tr_args(
                "surfaces.discord.missed",
                &[
                    ("count", lumen_i18n::Arg::Usize(missed.count)),
                    ("channel", lumen_i18n::Arg::Str(&missed.chat)),
                ],
            );
            let label = missed.connector.title();
            self.manager
                .note_home(bot, lumen_bots::EventKind::Limited, label, &note, now);
        }
        for claim in lumen_bots::webhooks::claim_inbox(self.store.root()) {
            let event = &claim.event;
            let Some(bot) = self
                .bots
                .iter()
                .find(|bot| bot.id == event.bot_id)
                .filter(|bot| {
                    bot.webhooks.iter().any(|hook| {
                        hook.id == event.hook_id && lumen_bots::webhooks::accepts(hook, event)
                    })
                })
                .cloned()
            else {
                // Nothing to run for it, now or later.
                claim.finish();
                continue;
            };
            let label = format!("{} {}", event.provider.title(), event.event);
            if claim.interrupted() {
                // It may have acted already: list it, keep it in the home chat, never rerun.
                let note = lumen_i18n::tr_args(
                    "surfaces.webhook.interrupted",
                    &[("event", lumen_i18n::Arg::Str(&label))],
                );
                self.manager
                    .webhook_interrupted(&bot, claim, &label, &note, now);
                continue;
            }
            self.hub
                .note(&bot.id, lumen_bots::EventKind::Webhook, label);
            self.manager.run_webhook(&bot, claim);
        }
        if self.prefs.enabled
            && self.prefs.cleanup_finished
            && self
                .last_sweep
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(600))
        {
            self.last_sweep = Some(Instant::now());
            let removed = self.manager.cleanup_workspaces(&self.bots, now);
            if !removed.is_empty() {
                saved = true;
            }
        }
        saved
    }
}

pub(super) fn read_prefs(path: &std::path::Path) -> Option<BotPrefs> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub(super) fn disk_stamps(data_dir: &std::path::Path) -> [Stamp; 4] {
    [
        stamp(&data_dir.join("bots").join(lumen_bots::store::LIST_FILE)),
        stamp(&data_dir.join("bots/prefs.json")),
        stamp(&data_dir.join("bots").join(lumen_bots::rooms::ROOMS_FILE)),
        stamp(&data_dir.join("automations.json")),
    ]
}

impl State {
    // ---- reading -------------------------------------------------------------------------

    /// Whether this process has a live host for `bot_id`.
    #[cfg(test)]
    pub(crate) fn bots_host_running(&self, bot_id: &str) -> bool {
        self.automation.bots.manager.is_running(bot_id)
    }

    /// Another Lumen process on this data directory runs the bot connectors and schedules.
    pub fn bots_hosted_elsewhere(&self) -> bool {
        self.automation.bots.lease.elsewhere()
    }

    /// Hand a workspace folder to `bot_id`: point the bot's work at it and start a takeover turn
    /// with the owner's goal (or the question when no goal was given).
    pub fn bots_take_over_workspace(
        &mut self,
        bot_id: &str,
        workspace_name: &str,
        path: &str,
        goal: &str,
    ) -> bool {
        let path = path.trim();
        if path.is_empty() || !std::path::Path::new(path).is_dir() {
            self.settings_note(lumen_i18n::tr(
                "korean.meta.choose_an_existing_workspace_folder_to_h",
            ));
            return false;
        }
        if !self.automation.bots.bots.iter().any(|bot| bot.id == bot_id) {
            return false;
        }
        self.bots_edit(|bot| {
            bot.scope = BotScope::Project {
                path: path.to_owned(),
            };
        });
        let Some(updated) = self
            .automation
            .bots
            .bots
            .iter()
            .find(|bot| bot.id == bot_id)
            .cloned()
        else {
            return false;
        };
        let prompt = lumen_bots::handover::kickoff_prompt(&lumen_bots::handover::TakeOver {
            workspace: workspace_name.trim().to_owned(),
            path: path.to_owned(),
            agents: Vec::new(),
            goal: goal.trim().to_owned(),
        });
        self.automation
            .bots
            .manager
            .run_now(&updated, "handover", "Hand over", &prompt);
        self.automation.bots.hub.note(
            &updated.id,
            lumen_bots::EventKind::Command,
            lumen_i18n::tr_with(
                "korean.msg.workspace_handed_over",
                &[("workspace_name", &workspace_name)],
            ),
        );
        true
    }

    // ---- polling ---------------------------------------------------------------------------

    /// Run due schedules and notice status changes; true when the screen needs a redraw.
    pub(crate) fn bots_tick(&mut self) -> bool {
        if let Some(reason) = self.automation.bots.save_error.take() {
            self.report_save::<(), _>(Err(reason));
            return true;
        }
        if self
            .automation
            .bots
            .last_poll
            .is_some_and(|at| at.elapsed() < POLL)
        {
            return false;
        }
        self.automation.bots.last_poll = Some(Instant::now());
        if self.automation.bots.take_over() {
            // Automations due before this minute already ran in the process that left.
            self.host.external.automation_cursor_minute = lumen_core::timeutil::now_secs() / 60;
        }
        if self.automation.bots.refresh_from_disk() {
            self.automation.automations = lumen_workspace::automations::load(&self.host.data_dir);
        }
        if self.automation.bots.bots.is_empty() {
            return false;
        }
        self.automation.bots.refresh_logs();
        if !self.automation.bots.scene {
            self.bots_baseline_seen();
        }
        let now = lumen_core::timeutil::now_secs();
        let mut dirty = false;
        let runs = self.automation.bots.prefs.enabled && self.automation.bots.runs_services();
        if runs
            && self
                .automation
                .bots
                .manager
                .tick(&mut self.automation.bots.bots, now)
        {
            dirty = true;
        }
        if runs && self.automation.bots.service_due(now) {
            dirty = true;
        }
        if dirty {
            self.automation.bots.save_bots();
        }
        if !self.automation.bots.scene {
            for (title, body) in self.automation.bots.take_notices() {
                crate::os::notify_desktop(&title, &body);
            }
        }
        self.automation.bots.refresh_fingerprint()
    }
}

impl BotsUi {
    /// Desktop notifications (title, body) for events and access requests seen since the last
    /// poll; records what was seen.
    pub(super) fn take_notices(&mut self) -> Vec<(String, String)> {
        let mut notices = Vec::new();
        let mut marks = std::collections::HashMap::new();
        for bot in &self.bots {
            let event_count = self.hub.event_count(Some(&bot.id));
            let access_count = self.hub.access_request_count(&bot.id);
            if let Some(&(seen_events, seen_access)) = self.notify_marks.get(&bot.id)
                && bot.notifications
            {
                if access_count > seen_access && bot.notify_needs_permission {
                    notices.push((
                        lumen_i18n::tr_with("korean.msg.needs_permission", &[("a1", &bot.name)]),
                        lumen_i18n::tr("korean.msg.open_lumen_to_review_the_request"),
                    ));
                }
                if event_count > seen_events {
                    let events = self.hub.events(Some(&bot.id));
                    let fresh = events.iter().skip(seen_events);
                    let mut failed = false;
                    let mut finished = false;
                    for event in fresh {
                        match event.kind {
                            lumen_bots::EventKind::Error => failed = true,
                            lumen_bots::EventKind::ScheduleRun
                            | lumen_bots::EventKind::Item
                            | lumen_bots::EventKind::Tidy => finished = true,
                            _ => {}
                        }
                    }
                    if failed && bot.notify_could_not_finish {
                        notices.push((
                            format!("{} couldn't finish", bot.name),
                            lumen_i18n::tr("korean.msg.open_lumen_to_see_what_happened"),
                        ));
                    }
                    if finished && bot.notify_task_complete {
                        notices.push((
                            lumen_i18n::tr_with("korean.msg.finished_a_task", &[("a1", &bot.name)]),
                            lumen_i18n::tr("korean.msg.open_lumen_for_the_result"),
                        ));
                    }
                }
            }
            marks.insert(bot.id.clone(), (event_count, access_count));
        }
        self.notify_marks = marks;
        notices
    }

    /// True when the bots' visible status changed since the last call.
    pub(super) fn refresh_fingerprint(&mut self) -> bool {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for bot in &self.bots {
            bot.id.hash(&mut hasher);
            self.manager.statuses(&bot.id).hash(&mut hasher);
            self.hub.event_count(Some(&bot.id)).hash(&mut hasher);
            self.hub.access_request_count(&bot.id).hash(&mut hasher);
            self.manager.active_conversations(&bot.id).hash(&mut hasher);
            self.activity.logs.get(&bot.id).hash(&mut hasher);
        }
        let fingerprint = hasher.finish();
        let changed = fingerprint != self.fingerprint;
        self.fingerprint = fingerprint;
        changed
    }
}
