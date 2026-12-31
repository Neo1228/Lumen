//! The bot manager: starts and stops one [`BotHost`] per active bot, runs due schedules and
//! "look now" requests, and exposes status for the UI.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::chatlog;
use crate::connector::ConnectorStatus;
use crate::home;
use crate::host::{BotHost, HostDeps};
use crate::hub::{EventKind, Hub};
use crate::memory::MemoryFiles;
use crate::model::{Bot, ConnectorKind};
use crate::runner::{RunRequest, load_system, recording, resolve_cwd};

/// Conversation name schedule results are logged under.
pub(crate) const HOME_CHAT: &str = "home";

struct Active {
    host: BotHost,
    signature: String,
}

/// Owns every running bot.
pub struct BotManager {
    deps: HostDeps,
    hosts: HashMap<String, Active>,
    running_schedules: Arc<Mutex<HashSet<String>>>,
}

impl std::fmt::Debug for BotManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotManager")
            .field("hosts", &self.hosts.len())
            .finish_non_exhaustive()
    }
}

/// What makes a running host stale: any change here restarts it.
fn signature(bot: &Bot) -> String {
    serde_json::to_string(&(
        &bot.agent,
        &bot.scope,
        &bot.instructions,
        &bot.connectors,
        &bot.folder,
        &bot.name,
    ))
    .unwrap_or_default()
}

/// Whether the bot should have a live host: it is not paused and has an enabled connector.
fn wants_host(bot: &Bot) -> bool {
    !bot.paused && bot.connectors.iter().any(|c| c.enabled)
}

impl BotManager {
    /// A manager with no bots running.
    #[must_use]
    pub fn new(deps: HostDeps) -> Self {
        Self {
            deps,
            hosts: HashMap::new(),
            running_schedules: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// The shared event log and access requests.
    #[must_use]
    pub fn hub(&self) -> Arc<Hub> {
        self.deps.hub.clone()
    }

    /// Bring the running hosts in line with `bots`. `enabled = false` stops everything.
    pub fn sync(&mut self, bots: &[Bot], enabled: bool) {
        self.hosts.retain(|id, active| {
            bots.iter()
                .find(|b| &b.id == id)
                .is_some_and(|bot| enabled && wants_host(bot) && active.signature == signature(bot))
        });
        if !enabled {
            return;
        }
        for bot in bots.iter().filter(|bot| wants_host(bot)) {
            if !self.hosts.contains_key(&bot.id) {
                let host = BotHost::start(bot, &self.deps);
                self.hosts.insert(
                    bot.id.clone(),
                    Active {
                        host,
                        signature: signature(bot),
                    },
                );
            }
        }
    }

    /// Restart one bot's host (after its tokens changed).
    pub fn restart(&mut self, bot_id: &str) {
        self.hosts.remove(bot_id);
    }

    /// Connector statuses of a running bot (empty when it is not running).
    #[must_use]
    pub fn statuses(&self, bot_id: &str) -> Vec<(ConnectorKind, ConnectorStatus)> {
        self.hosts
            .get(bot_id)
            .map(|active| active.host.statuses())
            .unwrap_or_default()
    }

    /// Whether `bot_id` has a live host.
    #[must_use]
    pub fn is_running(&self, bot_id: &str) -> bool {
        self.hosts.contains_key(bot_id)
    }

    /// Conversations with an agent run in progress for `bot_id`, plus its scheduled runs.
    #[must_use]
    pub fn active_runs(&self, bot_id: &str) -> usize {
        let hosted = self
            .hosts
            .get(bot_id)
            .map_or(0, |active| active.host.active_runs());
        let scheduled = self
            .running_schedules
            .lock()
            .map(|set| {
                set.iter()
                    .filter(|key| key.starts_with(&format!("{bot_id}:")))
                    .count()
            })
            .unwrap_or_default();
        hosted + scheduled
    }

    /// Log keys (the file stems under `chats/`) of the conversations being answered now;
    /// scheduled runs report as the home chat.
    #[must_use]
    pub fn active_conversations(&self, bot_id: &str) -> Vec<String> {
        let mut keys: Vec<String> = self
            .hosts
            .get(bot_id)
            .map(|active| active.host.active_keys())
            .unwrap_or_default()
            .iter()
            .filter_map(|key| {
                home::chat_log_path(std::path::Path::new(""), key)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .collect();
        let prefix = format!("{bot_id}:");
        if self
            .running_schedules
            .lock()
            .is_ok_and(|set| set.iter().any(|key| key.starts_with(&prefix)))
        {
            keys.push(HOME_CHAT.to_owned());
        }
        keys.sort();
        keys
    }

    /// Start every enabled schedule that is due at `now` (unix seconds). Returns true when a
    /// schedule's `last_run` changed, so the caller should save the bots.
    pub fn tick(&mut self, bots: &mut [Bot], now: u64) -> bool {
        let mut changed = false;
        for bot in bots.iter_mut().filter(|bot| !bot.paused) {
            let snapshot = bot.clone();
            for schedule in bot.schedules.iter_mut().filter(|s| s.enabled) {
                if schedule.last_run == 0 {
                    schedule.last_run = now;
                    changed = true;
                    continue;
                }
                let due = lumen_workspace::automations::next_run_after(
                    &schedule.schedule,
                    schedule.last_run,
                )
                .is_some_and(|at| at <= now);
                if !due {
                    continue;
                }
                schedule.last_run = now;
                changed = true;
                self.run_now(&snapshot, &schedule.id, &schedule.label, &schedule.prompt);
            }
            let look = &mut bot.look_around;
            if look.enabled {
                if look.last_run == 0 {
                    look.last_run = now;
                    changed = true;
                } else {
                    let due =
                        lumen_workspace::automations::next_run_after(&look.schedule, look.last_run)
                            .is_some_and(|at| at <= now);
                    if due {
                        look.last_run = now;
                        changed = true;
                        let prompt = look.prompt.clone();
                        let label = "Look around".to_owned();
                        self.run_look_around(&snapshot, &label, &prompt, now);
                    }
                }
            }
        }
        changed
    }

    /// Run a proactive look-around now: the answer is saved as a report file in the bot's home
    /// (`reports/`), logged in the home chat and announced.
    pub fn run_look_around(&self, bot: &Bot, label: &str, prompt: &str, now: u64) {
        self.run_scan(bot, "look_around", label, prompt, now, true, None);
    }

    /// Run one pull-request poll for `bot` and report the changes; returns true when `seen` or
    /// `last_poll` changed so the caller should save the bots.
    pub fn poll_pr_watch(&self, bot: &mut Bot, now: u64) -> bool {
        let config = &bot.pr_watch;
        if !config.enabled || config.repos.is_empty() || bot.paused {
            return false;
        }
        if config.last_poll != 0 && now.saturating_sub(config.last_poll) < config.interval() {
            return false;
        }
        let snapshot = bot.clone();
        match crate::prwatch::poll(&snapshot, self.deps.secrets.as_ref(), now) {
            Ok((seen, events)) => {
                bot.pr_watch.seen = seen;
                bot.pr_watch.last_poll = now;
                for event in events {
                    self.deps
                        .hub
                        .note(&bot.id, EventKind::PrWatch, event.line());
                    self.run_now(
                        &snapshot,
                        &format!("pr-{}-{}", event.repo, event.number),
                        "Pull request",
                        &event.prompt(),
                    );
                }
                true
            }
            Err(problem) => {
                bot.pr_watch.last_poll = now;
                self.deps
                    .hub
                    .note(&bot.id, EventKind::Error, format!("PR watch: {problem}"));
                true
            }
        }
    }

    /// Tidy `bot`'s memory on a background thread and log the outcome on the hub.
    pub fn spawn_tidy_memory(&self, bot: &Bot, now: u64) {
        let (deps, bot) = (self.deps.clone(), bot.clone());
        std::thread::spawn(move || match tidy_memory(&deps, &bot, now) {
            Ok(changed) => {
                if changed > 0 {
                    deps.hub.note(
                        &bot.id,
                        EventKind::Tidy,
                        format!("memory tidied: {changed} changed"),
                    );
                }
            }
            Err(problem) => deps
                .hub
                .note(&bot.id, EventKind::Error, format!("Tidy up: {problem}")),
        });
    }

    /// Run `bot` because an accepted webhook arrived. The claim is marked started before the
    /// agent runs and finished when the run ends, so a run that a stop or crash cut short comes
    /// back as interrupted instead of running again.
    pub fn run_webhook(&self, bot: &Bot, claim: crate::webhooks::Claim) {
        let key = format!("wh-{}-{}", claim.event.hook_id, claim.key());
        let prompt = crate::webhooks::prompt(bot, &claim.event);
        let label = format!("{} {}", claim.event.provider.title(), claim.event.event);
        self.run_scan(
            bot,
            &key,
            &label,
            &prompt,
            lumen_core::timeutil::now_secs(),
            false,
            Some(claim),
        );
    }

    /// Record a webhook run that an earlier process started and did not finish (see
    /// [`crate::webhooks::Claim::interrupted`]): `note` is listed in the activity log and kept
    /// in the home chat, and the event is finished without running.
    pub fn webhook_interrupted(
        &self,
        bot: &Bot,
        claim: crate::webhooks::Claim,
        label: &str,
        note: &str,
        now: u64,
    ) {
        self.note_home(bot, EventKind::Webhook, label, note, now);
        claim.finish();
    }

    /// List `note` in the activity log and keep it in the bot's home chat under `label`.
    pub fn note_home(&self, bot: &Bot, kind: EventKind, label: &str, note: &str, now: u64) {
        let log = home::chat_log_path(&self.deps.store.home_dir(bot), HOME_CHAT);
        let user = format!("[{label}]");
        chatlog::record(&self.deps.hub, &bot.id, &log, &user, note, now);
        self.deps.hub.note(&bot.id, kind, note);
    }

    /// Sweep finished worktrees of `bots`; returns the removed ones.
    pub fn cleanup_workspaces(&self, bots: &[Bot], now: u64) -> Vec<crate::cleanup::Cleaned> {
        // A worktree an agent is working in stays, whatever its branch says.
        let quiet: Vec<Bot> = bots
            .iter()
            .filter(|bot| self.active_runs(&bot.id) == 0)
            .cloned()
            .collect();
        let report =
            crate::cleanup::sweep(&quiet, &self.deps.store, now, crate::cleanup::IDLE_DAYS);
        for cleaned in &report.removed {
            self.deps.hub.note(
                &cleaned.bot_id,
                EventKind::Cleanup,
                format!("removed {} ({})", cleaned.path.display(), cleaned.reason),
            );
        }
        report.removed
    }

    /// Run `prompt` as the bot now (a schedule fired or the owner pressed "Run now"). The answer
    /// is logged in the bot's home chat and announced on its connectors. A run with the same
    /// `key` that is still going is not started twice.
    pub fn run_now(&self, bot: &Bot, key: &str, label: &str, prompt: &str) {
        self.run_scan(
            bot,
            key,
            label,
            prompt,
            lumen_core::timeutil::now_secs(),
            false,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn run_scan(
        &self,
        bot: &Bot,
        key: &str,
        label: &str,
        prompt: &str,
        now: u64,
        report: bool,
        claim: Option<crate::webhooks::Claim>,
    ) {
        let slot = format!("{}:{key}", bot.id);
        let fresh = self
            .running_schedules
            .lock()
            .is_ok_and(|mut set| set.insert(slot.clone()));
        if !fresh {
            return;
        }
        let (deps, bot, label, prompt) = (
            self.deps.clone(),
            bot.clone(),
            label.to_owned(),
            prompt.to_owned(),
        );
        let running = self.running_schedules.clone();
        let host_posters = self.hosts.get(&bot.id).map(|_| ());
        let announce_to = host_posters.is_some();
        let hub = deps.hub.clone();
        let announcer = self
            .hosts
            .get(&bot.id)
            .map(|active| active.host.announce_handle());
        std::thread::spawn(move || {
            if let Some(claim) = &claim
                && let Err(err) = claim.start()
            {
                // Not marked, so not run: the claim comes back on a later tick.
                hub.note(&bot.id, EventKind::Error, format!("{label}: {err}"));
                if let Ok(mut set) = running.lock() {
                    set.remove(&slot);
                }
                return;
            }
            let result = scheduled(&deps, &bot, &label, &prompt, now, report);
            match result {
                Ok((text, saved)) => {
                    let kind = if report {
                        EventKind::LookAround
                    } else {
                        EventKind::ScheduleRun
                    };
                    let suffix =
                        saved.map_or_else(String::new, |path| format!(" (report: {path})"));
                    hub.note(
                        &bot.id,
                        kind,
                        format!(
                            "{label}: {}{suffix}",
                            text.chars().take(80).collect::<String>()
                        ),
                    );
                    if announce_to && let Some(announce) = announcer {
                        announce(&format!("{label}\n\n{text}"));
                    }
                }
                Err(problem) => hub.note(&bot.id, EventKind::Error, format!("{label}: {problem}")),
            }
            if let Some(claim) = claim {
                claim.finish();
            }
            if let Ok(mut set) = running.lock() {
                set.remove(&slot);
            }
        });
    }
}

fn tidy_memory(deps: &HostDeps, bot: &Bot, now: u64) -> Result<usize, String> {
    let cwd = resolve_cwd(&deps.store, bot)?;
    let home_dir = deps.store.home_dir(bot);
    let files = MemoryFiles::new(&home_dir);
    let memory = files.load().map_err(|err| err.to_string())?;
    if memory.facts().is_empty() {
        return Ok(0);
    }
    let request = RunRequest {
        bot: bot.clone(),
        system: "You maintain a bot's MEMORY.md. Rewrite the facts so they are short, deduplicated and complete. Reply with bullet lines only.".to_owned(),
        history: Vec::new(),
        prompt: crate::memory::tidy_prompt(&memory),
        cwd,
        cancel: Arc::new(AtomicBool::new(false)),
        mcp_servers: Vec::new(),
        // Nobody is in a chat to answer: tool calls that need approval are denied.
        approval: None,
        record: recording(&deps.store, bot, "memory"),
    };
    let reply = deps.runner.run(&request, &mut |_| {})?;
    let facts = crate::memory::parse_tidy_reply(&reply);
    if facts.is_empty() {
        return Err("the model did not return a fact list".to_owned());
    }
    files
        .replace_with_model(&facts, now)
        .map_err(|err| err.to_string())
}

fn scheduled(
    deps: &HostDeps,
    bot: &Bot,
    label: &str,
    prompt: &str,
    now: u64,
    report: bool,
) -> Result<(String, Option<String>), String> {
    let cwd = resolve_cwd(&deps.store, bot)?;
    let dir = deps.store.home_dir(bot);
    let log = home::chat_log_path(&dir, HOME_CHAT);
    let mut system = load_system(
        &deps.store,
        bot,
        if report {
            "a look-around run"
        } else {
            "a scheduled run"
        },
    );
    if report {
        system.push_str(&format!(
            "\n\nYou are looking around the workspace for the owner (\"{label}\"). \
             Read files, history and notes; do not change tracked files. \
             Write a short report with headings: What I looked at, What changed, What needs attention, Suggested next steps."
        ));
    } else {
        system.push_str(&format!("\n\nThis is a scheduled run named \"{label}\". Nobody is waiting on a reply; write the result for the owner."));
    }
    let request = RunRequest {
        bot: bot.clone(),
        system,
        history: chatlog::load(&log),
        prompt: prompt.to_owned(),
        cwd: cwd.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        mcp_servers: crate::mcp::servers_for(&deps.store, bot, &cwd),
        // Nobody is waiting on a scheduled run, so tool calls that need approval are denied.
        approval: None,
        record: recording(&deps.store, bot, HOME_CHAT),
    };
    let text = deps.runner.run(&request, &mut |_| {})?;
    let mut saved = None;
    if report {
        let reports = dir.join("reports");
        let _ = std::fs::create_dir_all(&reports);
        let path = reports.join(format!("look-around-{now}.md"));
        let body = format!("# {label} ({now})\n\n{text}\n");
        if lumen_core::fsutil::write_private(&path, body).is_ok() {
            saved = Some(format!("reports/look-around-{now}.md"));
        }
    }
    let user = format!("[{label}] {prompt}");
    chatlog::record(&deps.hub, &bot.id, &log, &user, &text, now);
    Ok((text, saved))
}
