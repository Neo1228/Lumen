//! One running bot: its connectors, a dispatcher that applies the routing rules, and one agent
//! run per conversation (follow-ups queue behind the run in progress, `/stop` cancels it).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::backlog::{self, Waiting};
use crate::chatlog;
use crate::claims::ClaimCheck;
use crate::connector::{
    ConnectorEnv, ConnectorHandle, ConnectorStatus, Delivery, Inbound, Poster, StatusCell,
    Streamer, split_message,
};
use crate::engine::{Command, Decision, Gate};
use crate::home;
use crate::hub::{AccessRequest, EventKind, Hub, Missed};
use crate::model::{Bot, ConnectorConfig, ConnectorKind};
use crate::owner_approval::{APPROVAL_TIMEOUT, PendingApprovals, Reply};
use crate::runner::{
    AgentRunner, BotApproval, RunRequest, forget_restore_points, load_system, recording,
    resolve_cwd,
};
use crate::secrets::SecretStore;
use crate::store::BotStore;

/// Messages that may wait behind a run in one conversation.
pub(crate) const MAX_QUEUE: usize = 3;
/// Streamed text is sent in blocks once this many characters wait at a paragraph break.
const STREAM_FLUSH: usize = 1200;

/// What a host needs from its surroundings.
#[derive(Clone)]
pub struct HostDeps {
    pub store: BotStore,
    pub secrets: Arc<dyn SecretStore>,
    pub runner: Arc<dyn AgentRunner>,
    pub hub: Arc<Hub>,
    pub state_dir: Option<PathBuf>,
    pub poll_secs: u64,
    /// The helper that sends iMessages; `None` uses `/usr/bin/osascript`.
    pub imessage_sender: Option<PathBuf>,
}

impl std::fmt::Debug for HostDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostDeps").finish_non_exhaustive()
    }
}

struct Run {
    cancel: Arc<AtomicBool>,
    queue: VecDeque<Waiting>,
    started: Instant,
    /// The current message's reply is going out, so a follow-up is not waiting on anything.
    answered: bool,
}

struct Shared {
    bot: Bot,
    deps: HostDeps,
    gate: Mutex<Gate>,
    runs: Mutex<HashMap<String, Run>>,
    approvals: Arc<PendingApprovals>,
    posters: HashMap<ConnectorKind, Arc<dyn Poster>>,
    /// Posts of the dispatcher, one poster thread per connector: a slow connector must not delay
    /// `/stop` or a yes/no answer of another conversation.
    outboxes: HashMap<ConnectorKind, mpsc::Sender<(Inbound, String)>>,
    configs: Mutex<HashMap<ConnectorKind, ConnectorConfig>>,
    statuses: Vec<(ConnectorKind, StatusCell)>,
    stop: AtomicBool,
}

/// A running bot.
#[derive(Debug)]
pub struct BotHost {
    pub bot_id: String,
    shared: Arc<Shared>,
    connectors: Vec<ConnectorHandle>,
    dispatcher: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("bot", &self.bot.id)
            .finish_non_exhaustive()
    }
}

impl BotHost {
    /// Start every enabled connector of `bot` and the dispatcher.
    #[must_use]
    pub fn start(bot: &Bot, deps: &HostDeps) -> Self {
        let (tx, rx) = mpsc::channel::<Delivery>();
        let mut connectors = Vec::new();
        let mut posters: HashMap<ConnectorKind, Arc<dyn Poster>> = HashMap::new();
        let mut configs = HashMap::new();
        let mut statuses = Vec::new();
        for config in bot.connectors.iter().filter(|c| c.enabled) {
            let handle = ConnectorHandle::start(
                ConnectorEnv {
                    bot_id: bot.id.clone(),
                    config: config.clone(),
                    secrets: deps.secrets.clone(),
                    state_dir: deps.state_dir.clone(),
                    poll_secs: deps.poll_secs,
                    sender: deps.imessage_sender.clone(),
                },
                tx.clone(),
            );
            posters.insert(config.kind, handle.poster());
            statuses.push((config.kind, handle.status_cell()));
            configs.insert(config.kind, config.clone());
            connectors.push(handle);
        }
        drop(tx);
        let mut outboxes = HashMap::new();
        let mut outgoing = Vec::new();
        for kind in posters.keys() {
            let (send, receive) = mpsc::channel();
            outboxes.insert(*kind, send);
            outgoing.push(receive);
        }
        let shared = Arc::new(Shared {
            bot: bot.clone(),
            deps: deps.clone(),
            gate: Mutex::new(Gate::default()),
            runs: Mutex::new(HashMap::new()),
            approvals: Arc::new(PendingApprovals::in_data_dir(deps.store.data_dir())),
            posters,
            outboxes,
            configs: Mutex::new(configs),
            statuses,
            stop: AtomicBool::new(false),
        });
        shared
            .deps
            .hub
            .note(&bot.id, EventKind::Started, format!("{} started", bot.name));
        for receive in outgoing {
            let worker = shared.clone();
            std::thread::spawn(move || post_outbox(&worker, &receive));
        }
        resume_queued(&shared);
        let worker = shared.clone();
        let dispatcher = std::thread::spawn(move || dispatch(&worker, &rx));
        Self {
            bot_id: bot.id.clone(),
            shared,
            connectors,
            dispatcher: Some(dispatcher),
        }
    }

    /// Connector statuses, in config order.
    #[must_use]
    pub fn statuses(&self) -> Vec<(ConnectorKind, ConnectorStatus)> {
        self.connectors
            .iter()
            .map(|c| (c.kind, c.status()))
            .collect()
    }

    /// Conversations with a run in progress.
    #[must_use]
    pub fn active_runs(&self) -> usize {
        self.shared
            .runs
            .lock()
            .map(|runs| runs.len())
            .unwrap_or_default()
    }

    /// Keys of the conversations with a run in progress.
    #[must_use]
    pub(crate) fn active_keys(&self) -> Vec<String> {
        self.shared
            .runs
            .lock()
            .map(|runs| runs.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// A function that posts `text` to the first allowed chat of every connector; it holds the
    /// host's connections only through the shared posters, so it may outlive a restart.
    pub(crate) fn announce_handle(&self) -> Box<dyn Fn(&str) + Send> {
        let shared = self.shared.clone();
        Box::new(move |text| announce(&shared, text))
    }

    /// Post `text` to the first allowed chat of every connector (schedule results, alerts).
    pub fn announce(&self, text: &str) {
        announce(&self.shared, text);
    }
}

fn announce(shared: &Shared, text: &str) {
    {
        let configs = shared
            .configs
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        for (kind, config) in &configs {
            let (Some(chat), Some(poster)) =
                (config.allowed_chats.first(), shared.posters.get(kind))
            else {
                continue;
            };
            for piece in split_message(text, kind.message_limit()) {
                if let Err(err) = poster.post(chat, None, None, &piece) {
                    shared
                        .deps
                        .hub
                        .note(&shared.bot.id, EventKind::Error, err.message);
                    break;
                }
            }
        }
    }
}

impl Drop for BotHost {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(runs) = self.shared.runs.lock() {
            for run in runs.values() {
                run.cancel.store(true, Ordering::SeqCst);
            }
        }
        for connector in &self.connectors {
            connector.stop();
        }
        drop(self.dispatcher.take());
        self.shared.deps.hub.note(
            &self.bot_id,
            EventKind::Stopped,
            format!("{} stopped", self.shared.bot.name),
        );
    }
}

fn dispatch(shared: &Arc<Shared>, rx: &mpsc::Receiver<Delivery>) {
    let mut reported = false;
    while !shared.stop.load(Ordering::SeqCst) {
        if !reported
            && shared
                .statuses
                .iter()
                .all(|(_, cell)| cell.lock().is_ok_and(|s| s.is_connected()))
            && !shared.statuses.is_empty()
        {
            reported = true;
            shared
                .deps
                .hub
                .note(&shared.bot.id, EventKind::Connected, "connected");
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            // What a stopping host drops stays unconfirmed, so its service sends it again.
            Ok(delivery) => {
                if shared.stop.load(Ordering::SeqCst) {
                    continue;
                }
                if delivery.missed > 0 {
                    shared.deps.hub.note_missed(Missed {
                        bot_id: shared.bot.id.clone(),
                        connector: delivery.message.kind,
                        chat: delivery.message.chat.clone(),
                        count: delivery.missed,
                    });
                    delivery.accept();
                } else if handle(shared, delivery.message.clone()) {
                    delivery.accept();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn post_outbox(shared: &Shared, rx: &mpsc::Receiver<(Inbound, String)>) {
    while !shared.stop.load(Ordering::SeqCst) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((inbound, text)) => Replier::new(shared, &inbound).say(&text),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Answer `inbound` from the dispatcher without waiting for the connector.
fn post_later(shared: &Shared, inbound: &Inbound, text: impl Into<String>) {
    if let Some(outbox) = shared.outboxes.get(&inbound.kind) {
        let _ = outbox.send((inbound.clone(), text.into()));
    }
}

/// Frees a conversation when its worker ends by any way out, a panic included.
struct RunGuard {
    shared: Arc<Shared>,
    key: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        let mut runs = self
            .shared
            .runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // A later run of the same conversation has its own flag and stays.
        if runs
            .get(&self.key)
            .is_some_and(|run| Arc::ptr_eq(&run.cancel, &self.cancel))
        {
            runs.remove(&self.key);
        }
    }
}

/// Sends the pieces of one answer; only the first reply points at the message that asked.
struct Replier<'a> {
    shared: &'a Shared,
    inbound: &'a Inbound,
    first: bool,
}

impl<'a> Replier<'a> {
    const fn new(shared: &'a Shared, inbound: &'a Inbound) -> Self {
        Self {
            shared,
            inbound,
            first: true,
        }
    }

    fn say(&mut self, text: &str) {
        let Some(poster) = self.shared.posters.get(&self.inbound.kind) else {
            return;
        };
        for piece in split_message(text, self.inbound.kind.message_limit()) {
            let reply_to = self
                .first
                .then_some(self.inbound.message_id.as_str())
                .filter(|id| !id.is_empty());
            self.first = false;
            let thread = self.inbound.thread.as_deref();
            if let Err(err) = poster.post(&self.inbound.chat, thread, reply_to, &piece) {
                self.shared
                    .deps
                    .hub
                    .note(&self.shared.bot.id, EventKind::Error, err.message);
                return;
            }
        }
    }
}

fn allow_claimed_user(shared: &Shared, inbound: &Inbound) {
    if let Ok(mut configs) = shared.configs.lock()
        && let Some(config) = configs.get_mut(&inbound.kind)
        && !config.allowed_users.contains(&inbound.user)
    {
        config.allowed_users.push(inbound.user.clone());
    }
    let mut bots = shared.deps.store.load();
    if let Some(bot) = bots.iter_mut().find(|bot| bot.id == shared.bot.id) {
        let config = bot.ensure_connector(inbound.kind);
        if !config.allowed_users.contains(&inbound.user) {
            config.allowed_users.push(inbound.user.clone());
        }
        if let Err(err) = shared.deps.store.save(&bots) {
            shared
                .deps
                .hub
                .note(&shared.bot.id, EventKind::Error, err.to_string());
        }
    }
}

/// Act on one message. `false` when the host could not take it, which leaves it unconfirmed.
fn handle(shared: &Arc<Shared>, inbound: Inbound) -> bool {
    let Some(config) = shared
        .configs
        .lock()
        .ok()
        .and_then(|configs| configs.get(&inbound.kind).cloned())
    else {
        return true;
    };
    // A pairing code claims a token-connected bot before the allow-list gate.
    if inbound.kind.form().pairing_code && !config.allows(&inbound.chat, &inbound.user) {
        match shared
            .deps
            .hub
            .check_telegram_claim(&shared.bot.id, &inbound.text)
        {
            ClaimCheck::Match => {
                allow_claimed_user(shared, &inbound);
                shared.deps.hub.note(
                    &shared.bot.id,
                    EventKind::Command,
                    format!("{} {} paired", inbound.kind.title(), inbound.user),
                );
                post_later(
                    shared,
                    &inbound,
                    "Paired. You are now this bot's owner and can talk to it here.",
                );
                return true;
            }
            ClaimCheck::Wrong => {
                post_later(
                    shared,
                    &inbound,
                    "That pairing code is not right. Check the code in Lumen and try again.",
                );
                return true;
            }
            ClaimCheck::Locked => {
                post_later(
                    shared,
                    &inbound,
                    "Too many wrong pairing codes. Try again in an hour.",
                );
                return true;
            }
            ClaimCheck::NotAGuess => {}
        }
    }
    // The question says "Reply yes or no", so the person asked needs no mention to answer it.
    if !(inbound.direct || inbound.mentioned) {
        if shared
            .approvals
            .answer(&inbound.conversation(), &inbound.user, &inbound.text)
            == Reply::Resolved
        {
            return true;
        }
        // Unmentioned channel messages are delivered for answers only.
        if inbound.kind.form().overhears_rooms {
            return true;
        }
    }
    let decision = match shared.gate.lock() {
        Ok(mut gate) => gate.decide(&config, &inbound, Instant::now()),
        Err(_) => return false,
    };
    let hub = &shared.deps.hub;
    let bot_id = shared.bot.id.as_str();
    match decision {
        Decision::Ignore => {}
        Decision::Decline { notify } => {
            hub.note(
                bot_id,
                EventKind::Declined,
                format!("{} {} not allowed", inbound.kind.title(), inbound.user),
            );
            if notify {
                post_later(
                    shared,
                    &inbound,
                    format!(
                        "You are not on this bot's allow-list. Ask its owner to allow chat {} or user {}.",
                        inbound.chat, inbound.user
                    ),
                );
            }
            hub.request_access(AccessRequest {
                bot_id: bot_id.to_owned(),
                connector: inbound.kind,
                chat: inbound.chat.clone(),
                user: inbound.user.clone(),
                user_name: inbound.user_name,
                at: lumen_core::timeutil::now_secs(),
                count: 1,
            });
        }
        Decision::Limited { notify } => {
            hub.note(
                bot_id,
                EventKind::Limited,
                format!("{} {} rate limited", inbound.kind.title(), inbound.user),
            );
            if notify {
                post_later(
                    shared,
                    &inbound,
                    "You are sending messages too fast. Wait a minute and try again.",
                );
            }
        }
        Decision::Command(command) => run_command(shared, &inbound, command),
        Decision::Prompt => {
            match shared
                .approvals
                .answer(&inbound.conversation(), &inbound.user, &inbound.text)
            {
                Reply::NoRequest => return start_or_queue(shared, inbound),
                Reply::Resolved => {}
                Reply::Reminder => post_later(
                    shared,
                    &inbound,
                    "I am waiting for your answer: reply yes or no, or send /stop.",
                ),
            }
        }
    }
    true
}

fn run_command(shared: &Arc<Shared>, inbound: &Inbound, command: Command) {
    let key = inbound.conversation();
    let say = |text: String| post_later(shared, inbound, text);
    shared
        .deps
        .hub
        .note(&shared.bot.id, EventKind::Command, inbound.text.clone());
    match command {
        Command::Help => say(format!(
            "I am {}. Send me a message and I will work on it.\n/status - what I am doing\n/stop - stop the current work\n/reset - forget this conversation\n/help - this list",
            shared.bot.name
        )),
        Command::Reset => {
            chatlog::clear(&home::chat_log_path(
                &shared.deps.store.home_dir(&shared.bot),
                &key,
            ));
            forget_restore_points(&shared.deps.store, &shared.bot, &key);
            say("Started a fresh conversation.".to_owned());
        }
        Command::Stop => {
            let stopped = shared.runs.lock().is_ok_and(|mut runs| {
                let found = runs.get_mut(&key).is_some_and(|run| {
                    run.cancel.store(true, Ordering::SeqCst);
                    run.queue.clear();
                    true
                });
                store_queued(shared, &runs);
                found
            });
            say(if stopped {
                "Stopping."
            } else {
                "Nothing is running here."
            }
            .to_owned());
        }
        Command::Status => say(status_text(shared, &key)),
    }
}

fn status_text(shared: &Shared, key: &str) -> String {
    let bot = &shared.bot;
    let agent = if bot.agent.model.is_empty() {
        "default model".to_owned()
    } else {
        format!("{}/{}", bot.agent.provider, bot.agent.model)
    };
    let cwd = resolve_cwd(&shared.deps.store, bot).map_or_else(
        |err| format!("unavailable ({err})"),
        |p| p.display().to_string(),
    );
    let work = shared
        .runs
        .lock()
        .ok()
        .map_or_else(String::new, |runs| match runs.get(key) {
            Some(run) => format!(
                "Working for {}s, {} waiting.",
                run.started.elapsed().as_secs(),
                run.queue.len()
            ),
            None => "Idle.".to_owned(),
        });
    let links: Vec<String> = shared
        .statuses
        .iter()
        .map(|(kind, cell)| {
            let state = match cell.lock().map(|s| s.clone()).unwrap_or_default() {
                ConnectorStatus::Connected(who) => format!("connected ({who})"),
                ConnectorStatus::Failed(why) | ConnectorStatus::Retrying(why) => {
                    format!("not connected: {why}")
                }
                ConnectorStatus::Connecting => "connecting".to_owned(),
                ConnectorStatus::Stopped => "stopped".to_owned(),
            };
            format!("{} {state}", kind.title())
        })
        .collect();
    format!(
        "{} - {agent} ({}) in {cwd}\n{work}\n{}",
        bot.name,
        bot.agent.mode.label(),
        links.join("; ")
    )
}

fn start_or_queue(shared: &Arc<Shared>, inbound: Inbound) -> bool {
    let key = inbound.conversation();
    let Ok(mut runs) = shared.runs.lock() else {
        return false;
    };
    // Checked under the lock `drop` cancels with: a stopping host starts and queues nothing.
    if shared.stop.load(Ordering::SeqCst) {
        return false;
    }
    if let Some(run) = runs.get_mut(&key) {
        if run.queue.len() >= MAX_QUEUE {
            drop(runs);
            post_later(
                shared,
                &inbound,
                "I am busy and too many messages are waiting. Try again soon, or send /stop.",
            );
        } else {
            run.queue.push_back(Waiting {
                message: inbound.clone(),
                at: lumen_core::timeutil::now_secs(),
            });
            let ahead = run.queue.len();
            let quiet = run.answered && ahead == 1;
            store_queued(shared, &runs);
            drop(runs);
            if !quiet {
                post_later(
                    shared,
                    &inbound,
                    format!("Working on something else. Queued ({ahead} waiting)."),
                );
            }
        }
        return true;
    }
    let cancel = new_run(&mut runs, key.clone());
    drop(runs);
    spawn_worker(shared, key, cancel, inbound);
    true
}

/// Mark the conversation `key` busy and return the run's cancel flag.
fn new_run(runs: &mut HashMap<String, Run>, key: String) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    runs.insert(
        key,
        Run {
            cancel: cancel.clone(),
            queue: VecDeque::new(),
            started: Instant::now(),
            answered: false,
        },
    );
    cancel
}

/// Store what waits behind the runs. Called with `runs` locked: once the host stops it writes
/// nothing more, because its successor owns the file.
fn store_queued(shared: &Shared, runs: &HashMap<String, Run>) {
    if shared.stop.load(Ordering::SeqCst) {
        return;
    }
    let Some(dir) = &shared.deps.state_dir else {
        return;
    };
    let waiting: Vec<&Waiting> = runs.values().flat_map(|run| &run.queue).collect();
    if let Err(err) = backlog::save(&backlog::path(dir, &shared.bot.id), &waiting) {
        shared.deps.hub.note(
            &shared.bot.id,
            EventKind::Error,
            format!("cannot store the waiting messages: {err}"),
        );
    }
}

/// Run what an earlier host of this bot took but did not start.
fn resume_queued(shared: &Arc<Shared>) {
    let Some(dir) = &shared.deps.state_dir else {
        return;
    };
    let waiting = backlog::load(&backlog::path(dir, &shared.bot.id));
    if waiting.is_empty() {
        return;
    }
    let oldest = lumen_core::timeutil::now_secs().saturating_sub(backlog::MAX_AGE_SECS);
    let configs = shared
        .configs
        .lock()
        .map(|configs| configs.clone())
        .unwrap_or_default();
    let mut first = Vec::new();
    let Ok(mut runs) = shared.runs.lock() else {
        return;
    };
    for item in waiting {
        // The owner may have removed the sender or the connector since.
        let allowed = configs
            .get(&item.message.kind)
            .is_some_and(|config| config.allows(&item.message.chat, &item.message.user));
        if !allowed || item.at < oldest {
            shared.deps.hub.note(
                &shared.bot.id,
                EventKind::Declined,
                format!(
                    "a waiting {} message from {} was dropped: too old or no longer allowed",
                    item.message.kind.title(),
                    item.message.user
                ),
            );
            continue;
        }
        let key = item.message.conversation();
        if let Some(run) = runs.get_mut(&key) {
            run.queue.push_back(item);
        } else {
            let cancel = new_run(&mut runs, key.clone());
            first.push((key, cancel, item.message));
        }
    }
    store_queued(shared, &runs);
    drop(runs);
    for (key, cancel, message) in first {
        spawn_worker(shared, key, cancel, message);
    }
}

fn spawn_worker(shared: &Arc<Shared>, key: String, cancel: Arc<AtomicBool>, inbound: Inbound) {
    let worker = shared.clone();
    std::thread::spawn(move || {
        let _guard = RunGuard {
            shared: worker.clone(),
            key: key.clone(),
            cancel: cancel.clone(),
        };
        let mut next = Some(inbound);
        while let Some(mut message) = next.take() {
            // Only now: nothing is downloaded for a sender the bot turned away.
            if let Some(poster) = worker.posters.get(&message.kind) {
                poster.fetch_media(&mut message);
            }
            execute(&worker, &key, &cancel, &message);
            next = worker.runs.lock().ok().and_then(|mut runs| {
                // What still waits on a stopping host stays stored for the next one.
                if worker.stop.load(Ordering::SeqCst) {
                    runs.remove(&key);
                    return None;
                }
                let queued = runs.get_mut(&key).and_then(|run| {
                    run.answered = false;
                    run.queue.pop_front()
                });
                if queued.is_none() {
                    runs.remove(&key);
                } else {
                    store_queued(&worker, &runs);
                }
                queued.map(|waiting| waiting.message)
            });
        }
    });
}

fn execute(shared: &Shared, key: &str, cancel: &Arc<AtomicBool>, inbound: &Inbound) {
    let hub = &shared.deps.hub;
    let bot = &shared.bot;
    hub.note(
        &bot.id,
        EventKind::Received,
        format!("{}: {}", inbound.kind.title(), clip(&inbound.text, 80)),
    );
    let mut replier = Replier::new(shared, inbound);
    let cwd = match resolve_cwd(&shared.deps.store, bot) {
        Ok(cwd) => cwd,
        Err(problem) => {
            hub.note(&bot.id, EventKind::Error, problem.clone());
            replier.say(&format!("I cannot start: {problem}."));
            return;
        }
    };
    let log = home::chat_log_path(&shared.deps.store.home_dir(bot), key);
    let prompt = if inbound.media.is_empty() {
        inbound.text.clone()
    } else {
        let mut prompt = inbound.text.clone();
        prompt.push_str("\n\nAttachments:");
        for item in &inbound.media {
            if item.local_path.is_empty() {
                prompt.push_str(&format!(
                    "\n- {} {} ({}), not downloaded",
                    item.kind, item.file_name, item.mime
                ));
            } else {
                prompt.push_str(&format!(
                    "\n- {} {}: {} ({})",
                    item.kind, item.file_name, item.local_path, item.mime
                ));
            }
        }
        prompt
    };
    let request = RunRequest {
        bot: bot.clone(),
        system: load_system(&shared.deps.store, bot, inbound.kind.title()),
        history: chatlog::load(&log),
        prompt: prompt.clone(),
        mcp_servers: crate::mcp::servers_for(&shared.deps.store, bot, &cwd),
        cwd,
        cancel: cancel.clone(),
        approval: Some(owner_approval(shared, key, cancel, inbound)),
        record: recording(&shared.deps.store, bot, key),
    };
    let mut streamer = Streamer::new(inbound.kind.message_limit(), STREAM_FLUSH);
    let mut streamed = false;
    let result = shared.deps.runner.run(&request, &mut |delta| {
        for block in streamer.push(delta) {
            streamed = true;
            replier.say(&block);
        }
    });
    match result {
        Ok(text) => {
            // Marked before the reply goes out: the sender can answer the moment it arrives.
            if let Ok(mut runs) = shared.runs.lock()
                && let Some(run) = runs.get_mut(key)
            {
                run.answered = true;
            }
            if streamed {
                for block in streamer.finish() {
                    replier.say(&block);
                }
            } else if text.trim().is_empty() {
                replier.say("(no reply)");
            } else {
                replier.say(&text);
            }
            chatlog::record_reply(hub, &bot.id, &log, &prompt, &text);
            hub.note(&bot.id, EventKind::Replied, clip(&text, 80));
        }
        Err(_) if cancel.load(Ordering::SeqCst) => {
            if streamed {
                for block in streamer.finish() {
                    replier.say(&block);
                }
            }
            replier.say("Stopped.");
        }
        Err(problem) => {
            hub.note(&bot.id, EventKind::Error, clip(&problem, 200));
            replier.say(&format!("Something went wrong: {}", clip(&problem, 300)));
        }
    }
}

/// The hook that asks the sender, in their own chat, before a mutating tool runs.
fn owner_approval(
    shared: &Shared,
    key: &str,
    cancel: &Arc<AtomicBool>,
    inbound: &Inbound,
) -> BotApproval {
    let poster = shared.posters.get(&inbound.kind).cloned();
    let (chat, thread) = (inbound.chat.clone(), inbound.thread.clone());
    let limit = inbound.kind.message_limit();
    let ask: Box<dyn Fn(&str) -> bool + Send + Sync> = Box::new(move |text| {
        poster.as_ref().is_some_and(|poster| {
            split_message(text, limit)
                .iter()
                .all(|part| poster.post(&chat, thread.as_deref(), None, part).is_ok())
        })
    });
    BotApproval(shared.approvals.hook(
        key.to_owned(),
        inbound.user.clone(),
        ask,
        cancel.clone(),
        APPROVAL_TIMEOUT,
    ))
}

fn clip(text: &str, max: usize) -> String {
    let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        one_line
    } else {
        format!("{}…", one_line.chars().take(max).collect::<String>())
    }
}
