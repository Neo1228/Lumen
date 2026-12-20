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
use crate::model::{Bot, ConnectorKind};
use crate::runner::{RunRequest, load_system, resolve_cwd};

/// Conversation name schedule results are logged under.
pub const HOME_CHAT: &str = "home";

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
        }
        changed
    }

    /// Run `prompt` as the bot now (a schedule fired or the owner pressed "Run now"). The answer
    /// is logged in the bot's home chat and announced on its connectors. A run with the same
    /// `key` that is still going is not started twice.
    pub fn run_now(&self, bot: &Bot, key: &str, label: &str, prompt: &str) {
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
            let result = scheduled(&deps, &bot, &label, &prompt);
            match result {
                Ok(text) => {
                    hub.note(
                        &bot.id,
                        EventKind::ScheduleRun,
                        format!("{label}: {}", text.chars().take(80).collect::<String>()),
                    );
                    if announce_to && let Some(announce) = announcer {
                        announce(&format!("{label}\n\n{text}"));
                    }
                }
                Err(problem) => hub.note(&bot.id, EventKind::Error, format!("{label}: {problem}")),
            }
            if let Ok(mut set) = running.lock() {
                set.remove(&slot);
            }
        });
    }
}

fn scheduled(deps: &HostDeps, bot: &Bot, label: &str, prompt: &str) -> Result<String, String> {
    let cwd = resolve_cwd(&deps.store, bot)?;
    let log = home::chat_log_path(&deps.store.home_dir(bot), HOME_CHAT);
    let mut system = load_system(&deps.store, bot, "a scheduled run");
    system.push_str(&format!("\n\nThis is a scheduled run named \"{label}\". Nobody is waiting on a reply; write the result for the owner."));
    let request = RunRequest {
        bot: bot.clone(),
        system,
        history: chatlog::load(&log),
        prompt: prompt.to_owned(),
        cwd,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let text = deps.runner.run(&request, &mut |_| {})?;
    chatlog::append(
        &log,
        &format!("[{label}] {prompt}"),
        &text,
        lumen_core::timeutil::now_secs(),
    );
    Ok(text)
}
