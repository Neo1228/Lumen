//! End-to-end tests: real connector threads and sockets against the hermetic fake servers, a
//! scripted agent runner, and the real bot store, memory files and manager.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_core::testutil::TestDir;
use serde_json::json;

use crate::connector::ConnectorStatus;
use crate::fakes::{
    FakeDiscord, FakeHttp, FakeLark, FakeSlack, FakeTelegram, HttpResponse, eventually,
};
use crate::host::HostDeps;
use crate::hub::{EventKind, Hub};
use crate::manager::BotManager;
use crate::model::{Bot, BotSchedule, ConnectorConfig, ConnectorKind, LookAround, PrWatch};
use crate::runner::{AgentRunner, RunRequest};
use crate::secrets::{MemorySecretStore, SERVICE, SecretStore, account};
use crate::store::BotStore;

const WAIT: Duration = Duration::from_secs(15);

type Script = dyn Fn(&RunRequest, &mut dyn FnMut(&str)) -> Result<String, String> + Send + Sync;

struct Scripted {
    script: Box<Script>,
    seen: Mutex<Vec<RunRequest>>,
}

impl std::fmt::Debug for Scripted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scripted").finish_non_exhaustive()
    }
}

impl AgentRunner for Scripted {
    fn run(&self, request: &RunRequest, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(request.clone());
        }
        (self.script)(request, on_text)
    }
}

fn scripted(
    script: impl Fn(&RunRequest, &mut dyn FnMut(&str)) -> Result<String, String> + Send + Sync + 'static,
) -> Arc<Scripted> {
    Arc::new(Scripted {
        script: Box::new(script),
        seen: Mutex::new(Vec::new()),
    })
}

fn echo() -> Arc<Scripted> {
    scripted(|request, _| Ok(format!("Echo: {}", request.prompt)))
}

struct World {
    _dir: TestDir,
    store: BotStore,
    hub: Arc<Hub>,
    secrets: Arc<MemorySecretStore>,
    manager: BotManager,
    bots: Vec<Bot>,
}

impl World {
    fn new(runner: Arc<Scripted>) -> Self {
        Self::with_sender(runner, None)
    }

    fn with_sender(runner: Arc<Scripted>, imessage_sender: Option<std::path::PathBuf>) -> Self {
        let dir = TestDir::new("bots-e2e");
        let store = BotStore::new(dir.join("bots"));
        let hub = Arc::new(Hub::default());
        let secrets = Arc::new(MemorySecretStore::default());
        let deps = HostDeps {
            store: store.clone(),
            secrets: secrets.clone(),
            runner,
            hub: hub.clone(),
            state_dir: Some(dir.join("state")),
            poll_secs: 1,
            imessage_sender,
        };
        Self {
            _dir: dir,
            store,
            hub,
            secrets,
            manager: BotManager::new(deps),
            bots: Vec::new(),
        }
    }

    /// A bot with one connector pointed at `endpoint`, tokens saved, allow-list `users`.
    fn bot(
        &mut self,
        kind: ConnectorKind,
        endpoint: &str,
        tokens: &[(&str, &str)],
        users: &[&str],
        chats: &[&str],
    ) -> Bot {
        let mut bot = self
            .store
            .create(&mut self.bots, "Ada", None, 1)
            .expect("create bot");
        bot.connectors.push(ConnectorConfig {
            allowed_users: users.iter().map(ToString::to_string).collect(),
            allowed_chats: chats.iter().map(ToString::to_string).collect(),
            endpoint: endpoint.to_owned(),
            ..ConnectorConfig::new(kind)
        });
        for (field, value) in tokens {
            self.secrets
                .put(SERVICE, &account(&bot.id, kind.slug(), field), value)
                .expect("secret");
        }
        self.bots = vec![bot.clone()];
        self.manager.sync(&self.bots, true);
        bot
    }

    fn connected(&self, bot: &Bot) -> bool {
        eventually(WAIT, || {
            self.manager
                .statuses(&bot.id)
                .iter()
                .all(|(_, s)| s.is_connected())
                && !self.manager.statuses(&bot.id).is_empty()
        })
    }
}

#[test]
fn telegram_direct_message_runs_the_agent_in_the_bot_home_and_replies() {
    let fake = FakeTelegram::start("123:ABC");
    let runner = echo();
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "123:ABC")],
        &["42"],
        &[],
    );
    assert!(
        world.connected(&bot),
        "{:?}",
        world.manager.statuses(&bot.id)
    );
    assert_eq!(
        world.manager.statuses(&bot.id)[0].1,
        ConnectorStatus::Connected("@fake_bot".to_owned())
    );
    fake.push_message(42, 42, "private", "hello");
    assert!(eventually(WAIT, || !fake.sent().is_empty()));
    let sent = fake.sent();
    assert_eq!(
        (sent[0].chat_id, sent[0].text.as_str()),
        (42, "Echo: hello")
    );
    assert!(sent[0].reply_to.is_some());
    fake.push_message(42, 42, "private", "again");
    assert!(eventually(WAIT, || fake.sent().len() == 2));
    let seen = runner.seen.lock().expect("seen").clone();
    assert_eq!(seen[0].cwd, world.store.home_dir(&bot));
    assert!(seen[0].system.contains("Ada") && seen[0].system.contains("Telegram"));
    assert!(seen[0].history.is_empty());
    assert_eq!(
        seen[1].history.len(),
        2,
        "the second message carries the first exchange"
    );
    // The cursor advanced past the delivered updates, and no event text holds the token.
    let bodies = fake.poll_bodies();
    assert!(
        bodies
            .last()
            .and_then(|b| b["offset"].as_i64())
            .unwrap_or(0)
            > 100
    );
    assert!(bodies[0]["allowed_updates"] == json!(["message"]));
    assert!(
        world
            .hub
            .events(None)
            .iter()
            .all(|e| !e.text.contains("123:ABC"))
    );
    assert!(
        fake.requests()
            .iter()
            .all(|r| r.path.starts_with("/bot123:ABC/"))
    );
}

#[test]
fn telegram_policy_declines_strangers_once_ignores_group_chatter_and_answers_commands() {
    let fake = FakeTelegram::start("t:1");
    let runner = echo();
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:1")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_message(7, 7, "private", "let me in");
    fake.push_message(7, 7, "private", "please");
    assert!(eventually(WAIT, || world
        .hub
        .access_requests(&bot.id)
        .first()
        .is_some_and(|r| r.count == 2)));
    let notices: Vec<_> = fake
        .sent()
        .into_iter()
        .filter(|m| m.text.contains("allow-list"))
        .collect();
    assert_eq!(notices.len(), 1, "one notice per hour");
    assert!(notices[0].text.contains('7'));
    fake.push_message(-100, 42, "supergroup", "chatter between people");
    fake.push_message(42, 42, "private", "/status");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text.contains("Ada"))));
    assert!(
        runner.seen.lock().expect("seen").is_empty(),
        "neither the stranger nor the chatter reached the agent"
    );
    let status = fake
        .sent()
        .into_iter()
        .find(|m| m.text.contains("Ada"))
        .expect("status");
    assert!(status.text.contains("Idle") && status.text.contains("Telegram connected (@fake_bot)"));
}

#[test]
fn telegram_stop_cancels_the_run_and_queued_messages_wait_their_turn() {
    let fake = FakeTelegram::start("t:2");
    let release = Arc::new(AtomicBool::new(false));
    let gate = release.clone();
    let runner = scripted(move |request, _| {
        while !request.cancel.load(Ordering::SeqCst)
            && !(gate.load(Ordering::SeqCst) && request.prompt != "slow")
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        if request.cancel.load(Ordering::SeqCst) {
            Err("cancelled".to_owned())
        } else {
            Ok(format!("done {}", request.prompt))
        }
    });
    let mut world = World::new(runner);
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:2")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_message(42, 42, "private", "slow");
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 1));
    fake.push_message(42, 42, "private", "second");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text.contains("Queued"))));
    fake.push_message(42, 42, "private", "/stop");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text == "Stopped.")));
    assert!(fake.sent().iter().any(|m| m.text == "Stopping."));
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 0));
    assert!(
        !fake.sent().iter().any(|m| m.text.contains("done second")),
        "the queue was cleared by /stop"
    );
    release.store(true, Ordering::SeqCst);
    fake.push_message(42, 42, "private", "third");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text == "done third")));
}

#[test]
fn telegram_rate_limit_and_long_replies() {
    let fake = FakeTelegram::start("t:3");
    let long = "word ".repeat(1800);
    let reply = long.clone();
    let mut world = World::new(scripted(move |_, _| Ok(reply.clone())));
    let mut bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:3")],
        &["42"],
        &[],
    );
    bot.connectors[0].rate_per_minute = 2;
    world.bots = vec![bot.clone()];
    world.manager.sync(&world.bots, true);
    assert!(world.connected(&bot));
    fake.push_message(42, 42, "private", "one");
    assert!(eventually(WAIT, || fake.sent().len() >= 3));
    let pieces: Vec<_> = fake.sent();
    assert!(pieces.iter().all(|m| m.text.chars().count() <= 4096));
    assert_eq!(
        pieces
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .count(),
        1800
    );
    fake.push_message(42, 42, "private", "two");
    fake.push_message(42, 42, "private", "three");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text.contains("too fast"))));
}

#[test]
fn telegram_errors_conflict_recovers_bad_token_fails_and_send_rate_limits_retry() {
    let fake = FakeTelegram::start("t:4");
    let mut world = World::new(echo());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:4")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.fail_next_poll(409, &json!({"ok": false, "error_code": 409, "description": "Conflict: terminated by other getUpdates request"}));
    assert!(eventually(
        WAIT,
        || matches!(world.manager.statuses(&bot.id)[0].1, ConnectorStatus::Retrying(ref why) if why.contains("conflict"))
    ));
    assert!(world.connected(&bot), "polling resumes after the conflict");
    fake.fail_next_send(429, &json!({"ok": false, "error_code": 429, "description": "Too Many Requests", "parameters": {"retry_after": 1}}));
    fake.push_message(42, 42, "private", "hi");
    assert!(
        eventually(WAIT, || fake.sent().iter().any(|m| m.text == "Echo: hi")),
        "the rate-limited send is retried after retry_after"
    );

    let mut other = World::new(echo());
    let wrong = other.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "wrong:token")],
        &["42"],
        &[],
    );
    assert!(eventually(
        WAIT,
        || matches!(other.manager.statuses(&wrong.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("Token rejected"))
    ));
    assert!(
        other
            .hub
            .events(None)
            .iter()
            .all(|e| !e.text.contains("wrong:token"))
    );
    let mut remote = World::new(echo());
    let bad = remote.bot(
        ConnectorKind::Telegram,
        "http://gateway.bots.invalid",
        &[("bot_token", "x:y")],
        &["1"],
        &[],
    );
    assert!(eventually(
        WAIT,
        || matches!(remote.manager.statuses(&bad.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("https"))
    ));
}

#[test]
fn slack_socket_mode_acks_replies_in_thread_dedupes_and_reconnects() {
    let fake = FakeSlack::start("xapp-1-A", "xoxb-1-B");
    let runner = echo();
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Slack,
        &fake.url(),
        &[("app_token", "xapp-1-A"), ("bot_token", "xoxb-1-B")],
        &["U1"],
        &[],
    );
    assert!(
        world.connected(&bot),
        "{:?}",
        world.manager.statuses(&bot.id)
    );
    assert!(
        matches!(&world.manager.statuses(&bot.id)[0].1, ConnectorStatus::Connected(who) if who.contains("fakebot"))
    );
    fake.push_mention("C1", "U1", "what is up", "Ev1");
    fake.push_mention("C1", "U1", "what is up", "Ev1");
    assert!(eventually(WAIT, || !fake.posted().is_empty()));
    let posted = fake.posted();
    assert_eq!(posted[0].channel, "C1");
    assert_eq!(posted[0].text, "Echo: what is up");
    assert_eq!(posted[0].thread_ts.as_deref(), Some("1700000000.000100"));
    assert!(
        eventually(WAIT, || fake.acks().len() == 2),
        "both deliveries are acknowledged"
    );
    assert_eq!(fake.acks()[0], json!({"envelope_id": "env-1"}));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fake.posted().len(),
        1,
        "the redelivered event id is dropped"
    );

    fake.push_dm("D1", "U1", "psst", "Ev2");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.channel == "D1" && p.thread_ts.is_none())));
    fake.push_slash("C1", "U1", "/status", "");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.text.contains("Slack connected"))));
    fake.push_slash("C9", "U9", "/ask", "may I?");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.channel == "C9" && p.text.contains("allow-list"))));

    let (opens, connections) = (fake.open_calls(), fake.connections());
    fake.refresh();
    assert!(
        eventually(WAIT, || fake.open_calls() > opens
            && fake.connections() > connections),
        "a refresh_requested disconnect opens a new socket"
    );
    assert!(world.connected(&bot));
    fake.push_mention("C1", "U1", "after refresh", "Ev3");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.text == "Echo: after refresh")));
    assert!(
        fake.requests()
            .iter()
            .filter(|r| r.path == "/api/apps.connections.open")
            .all(|r| r.header("authorization") == Some("Bearer xapp-1-A"))
    );
}

#[test]
fn slack_retries_a_rate_limited_post_and_reports_a_rejected_token() {
    let fake = FakeSlack::start("xapp-2", "xoxb-2");
    let mut world = World::new(echo());
    let bot = world.bot(
        ConnectorKind::Slack,
        &fake.url(),
        &[("app_token", "xapp-2"), ("bot_token", "xoxb-2")],
        &["U1"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.fail_next_post(
        429,
        &json!({"ok": false, "error": "ratelimited"}),
        Some("1"),
    );
    fake.push_dm("D1", "U1", "hello", "EvA");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.text == "Echo: hello")));

    let mut bad = World::new(echo());
    let rejected = bad.bot(
        ConnectorKind::Slack,
        &fake.url(),
        &[("app_token", "xapp-2"), ("bot_token", "xoxb-wrong")],
        &["U1"],
        &[],
    );
    assert!(eventually(
        WAIT,
        || matches!(bad.manager.statuses(&rejected.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("bot token"))
    ));
    let mut missing = World::new(echo());
    let none = missing.bot(
        ConnectorKind::Slack,
        &fake.url(),
        &[("bot_token", "xoxb-2")],
        &["U1"],
        &[],
    );
    assert!(eventually(
        WAIT,
        || matches!(missing.manager.statuses(&none.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("both"))
    ));
}

#[test]
fn discord_gateway_identifies_heartbeats_replies_and_resumes() {
    let fake = FakeDiscord::start("dtoken", 150);
    let runner = echo();
    let mut world = World::new(runner);
    let bot = world.bot(
        ConnectorKind::Discord,
        &fake.url(),
        &[("bot_token", "dtoken")],
        &["u1"],
        &[],
    );
    assert!(
        world.connected(&bot),
        "{:?}",
        world.manager.statuses(&bot.id)
    );
    let identify = fake.client_frame(2).expect("identify");
    assert_eq!(identify["d"]["intents"], 37377);
    assert_eq!(identify["d"]["token"], "dtoken");
    assert!(
        eventually(WAIT, || fake
            .client_ops()
            .iter()
            .filter(|(_, op)| *op == 1)
            .count()
            >= 2),
        "heartbeats keep coming"
    );
    fake.push_message("c1", "u1", "hello bot", true, true);
    assert!(eventually(WAIT, || !fake.created().is_empty()));
    let created = fake.created();
    assert_eq!(
        (created[0].channel.as_str(), created[0].content.as_str()),
        ("c1", "Echo: hello bot")
    );
    assert!(created[0].reply_to.is_some());
    // Chatter without a mention is ignored; a DM from the allowed user is answered.
    fake.push_message("c1", "u1", "talking to someone else", false, true);
    fake.push_message("dm1", "u1", "psst", false, false);
    assert!(eventually(WAIT, || fake
        .created()
        .iter()
        .any(|m| m.channel == "dm1")));
    assert_eq!(fake.created().len(), 2);

    // A dropped socket resumes the session with the last sequence number.
    fake.close_with(1006);
    assert!(
        eventually(WAIT, || fake.client_frame(6).is_some()),
        "{:?}",
        fake.client_ops()
    );
    let resume = fake.client_frame(6).expect("resume");
    assert_eq!(resume["d"]["session_id"], "sess-1");
    assert!(resume["d"]["seq"].as_u64().unwrap_or(0) >= 3);
    assert!(world.connected(&bot));
    fake.push_message("c2", "u1", "after resume", true, true);
    assert!(eventually(WAIT, || fake
        .created()
        .iter()
        .any(|m| m.content == "Echo: after resume")));
    assert_eq!(
        fake.client_ops().iter().filter(|(_, op)| *op == 2).count(),
        1,
        "resume did not identify again"
    );
}

#[test]
fn discord_invalid_session_zombie_connection_and_fatal_close_codes() {
    let fake = FakeDiscord::start("dt2", 100);
    let mut world = World::new(echo());
    let bot = world.bot(
        ConnectorKind::Discord,
        &fake.url(),
        &[("bot_token", "dt2")],
        &["u1"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.invalid_session(false);
    assert!(
        eventually(WAIT, || fake
            .client_ops()
            .iter()
            .filter(|(_, op)| *op == 2)
            .count()
            == 2),
        "a non-resumable invalid session identifies again"
    );
    assert!(world.connected(&bot));
    fake.stop_acking();
    assert!(
        eventually(WAIT, || fake.connections() >= 3),
        "a missing heartbeat ACK closes the zombie connection"
    );
    assert!(eventually(WAIT, || fake.client_frame(6).is_some()));

    let strict = FakeDiscord::start("good", 100);
    let mut other = World::new(echo());
    let rejected = other.bot(
        ConnectorKind::Discord,
        &strict.url(),
        &[("bot_token", "bad")],
        &["u1"],
        &[],
    );
    assert!(eventually(
        WAIT,
        || matches!(other.manager.statuses(&rejected.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("token"))
    ));

    let intents = FakeDiscord::start("dt3", 100);
    let mut third = World::new(echo());
    let bot3 = third.bot(
        ConnectorKind::Discord,
        &intents.url(),
        &[("bot_token", "dt3")],
        &["u1"],
        &[],
    );
    assert!(third.connected(&bot3));
    intents.close_with(4014);
    assert!(eventually(
        WAIT,
        || matches!(third.manager.statuses(&bot3.id)[0].1, ConnectorStatus::Failed(ref why) if why.contains("Message Content"))
    ));
}

#[test]
fn discord_rest_rate_limit_is_retried() {
    let fake = FakeDiscord::start("dt4", 200);
    let mut world = World::new(echo());
    let bot = world.bot(
        ConnectorKind::Discord,
        &fake.url(),
        &[("bot_token", "dt4")],
        &["u1"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.fail_next_create(
        429,
        &json!({"message": "You are being rate limited.", "retry_after": 0.5, "global": false}),
    );
    fake.push_message("c1", "u1", "hi", true, true);
    assert!(eventually(WAIT, || fake
        .created()
        .iter()
        .any(|m| m.content == "Echo: hi")));
}

#[test]
fn schedules_fire_when_due_log_to_the_home_chat_and_announce() {
    let fake = FakeTelegram::start("t:5");
    let runner = scripted(|request, _| Ok(format!("Report for {}", request.prompt)));
    let mut world = World::new(runner);
    let mut bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:5")],
        &["42"],
        &["99"],
    );
    assert!(world.connected(&bot));
    bot.schedules = vec![
        BotSchedule {
            id: "s1".into(),
            label: "Every minute".into(),
            schedule: "* * * * *".into(),
            prompt: "daily".into(),
            enabled: true,
            last_run: 1000,
        },
        BotSchedule {
            id: "s2".into(),
            label: "Off".into(),
            schedule: "* * * * *".into(),
            prompt: "never".into(),
            enabled: false,
            last_run: 1000,
        },
        BotSchedule {
            id: "s3".into(),
            label: "New".into(),
            schedule: "* * * * *".into(),
            prompt: "fresh".into(),
            enabled: true,
            last_run: 0,
        },
    ];
    let mut bots = vec![bot.clone()];
    assert!(world.manager.tick(&mut bots, 5000));
    assert_eq!(bots[0].schedules[0].last_run, 5000);
    assert_eq!(
        bots[0].schedules[2].last_run, 5000,
        "a schedule that never ran starts counting from now"
    );
    assert!(eventually(WAIT, || {
        fake.sent()
            .iter()
            .any(|m| m.chat_id == 99 && m.text.contains("Report for daily"))
    }));
    assert!(eventually(WAIT, || world
        .hub
        .events(Some(&bot.id))
        .iter()
        .any(|e| e.kind == EventKind::ScheduleRun)));
    assert!(
        !fake
            .sent()
            .iter()
            .any(|m| m.text.contains("never") || m.text.contains("fresh"))
    );
    let log = std::fs::read_to_string(crate::home::chat_log_path(
        &world.store.home_dir(&bot),
        crate::manager::HOME_CHAT,
    ))
    .expect("home chat log");
    assert!(log.contains("Report for daily"));
    assert!(
        !world.manager.tick(&mut bots, 5001),
        "nothing is due a second later"
    );
    bots[0].paused = true;
    bots[0].schedules[0].last_run = 1000;
    assert!(
        !world.manager.tick(&mut bots, 9000),
        "a paused bot never runs"
    );
}

#[test]
fn pausing_disabling_or_removing_a_bot_stops_its_connectors() {
    let fake = FakeTelegram::start("t:6");
    let mut world = World::new(echo());
    let mut bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "t:6")],
        &["42"],
        &[],
    );
    assert!(world.manager.is_running(&bot.id));
    bot.paused = true;
    world.manager.sync(std::slice::from_ref(&bot), true);
    assert!(!world.manager.is_running(&bot.id));
    bot.paused = false;
    world.manager.sync(std::slice::from_ref(&bot), true);
    assert!(world.manager.is_running(&bot.id));
    world.manager.sync(std::slice::from_ref(&bot), false);
    assert!(
        !world.manager.is_running(&bot.id),
        "turning bots off stops every host"
    );
    world.manager.sync(std::slice::from_ref(&bot), true);
    world.manager.sync(&[], true);
    assert!(!world.manager.is_running(&bot.id));
}

#[test]
fn the_provider_runner_streams_a_fake_model_into_a_chat_reply() {
    use lumen_provider::{ChatEvent, Effort, ModelSpec, ProviderRegistry};
    let mut registry = ProviderRegistry::discover();
    let spec = ModelSpec {
        provider: "fake".into(),
        provider_label: "Fake".into(),
        id: "bots-test".into(),
        label: "Bots test".into(),
        efforts: vec![Effort::Medium],
        available: true,
        note: String::new(),
        agentic: false,
    };
    registry.add_fake_model(
        spec,
        Arc::new(|request, emit| {
            let last = request
                .messages
                .last()
                .map(|m| m.content.clone())
                .unwrap_or_default();
            emit(ChatEvent::Delta("Model says: ".to_owned()));
            emit(ChatEvent::Delta(last.clone()));
            emit(ChatEvent::Done {
                text: format!(
                    "Model says: {last} (soul {})",
                    request.system.contains("Ada")
                ),
            });
        }),
    );
    let fake = FakeTelegram::start("t:7");
    let dir = TestDir::new("bots-provider");
    let store = BotStore::new(dir.join("bots"));
    let hub = Arc::new(Hub::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let runner = Arc::new(crate::runner::ProviderRunner::new(
        Arc::new(registry),
        Some(("fake".to_owned(), "bots-test".to_owned())),
    ));
    let mut manager = BotManager::new(HostDeps {
        store: store.clone(),
        secrets: secrets.clone(),
        runner,
        hub,
        state_dir: None,
        poll_secs: 1,
        imessage_sender: None,
    });
    let mut bots = Vec::new();
    let mut bot = store.create(&mut bots, "Ada", None, 1).expect("bot");
    bot.connectors.push(ConnectorConfig {
        allowed_users: vec!["42".into()],
        endpoint: fake.url(),
        ..ConnectorConfig::new(ConnectorKind::Telegram)
    });
    secrets
        .put(SERVICE, &account(&bot.id, "telegram", "bot_token"), "t:7")
        .expect("secret");
    manager.sync(std::slice::from_ref(&bot), true);
    fake.push_message(42, 42, "private", "ping");
    assert!(eventually(WAIT, || !fake.sent().is_empty()));
    assert_eq!(fake.sent()[0].text, "Model says: ping (soul true)");
}

#[test]
fn look_around_tick_writes_a_report_and_logs_it() {
    let runner = scripted(|request, _| {
        assert!(request.system.contains("look-around"));
        Ok(format!("Report for: {}", request.prompt))
    });
    let mut world = World::new(runner.clone());
    let mut bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("bot");
    let last = 1_700_000_000u64;
    let due = lumen_workspace::automations::next_run_after("* * * * *", last).expect("cron");
    bot.look_around = LookAround {
        enabled: true,
        schedule: "* * * * *".into(),
        prompt: "Check the workspace".into(),
        last_run: last,
    };
    let mut bots = vec![bot.clone()];
    assert!(world.manager.tick(&mut bots, due));
    assert_eq!(bots[0].look_around.last_run, due);
    let report = world
        .store
        .home_dir(&bot)
        .join(format!("reports/look-around-{due}.md"));
    assert!(eventually(WAIT, || report.is_file()), "report file missing");
    let text = std::fs::read_to_string(&report).expect("report");
    assert!(text.contains("Report for: Check the workspace"));
    assert!(eventually(WAIT, || {
        world
            .hub
            .events(Some(&bot.id))
            .iter()
            .any(|e| e.kind == EventKind::LookAround && e.text.contains("Look around"))
    }));
    let log = crate::home::chat_log_path(&world.store.home_dir(&bot), crate::manager::HOME_CHAT);
    assert!(
        crate::chatlog::load(&log)
            .iter()
            .any(|t| t.text.contains("Report for"))
    );
}

#[test]
fn model_tidy_rewrites_memory_and_undo_restores_it() {
    let runner = scripted(|request, _| {
        assert!(request.prompt.contains("- likes tabs"));
        Ok("Here is the tidy list:\n- likes tabs\n- ships on Friday\n".to_owned())
    });
    let mut world = World::new(runner);
    let bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("bot");
    let home = world.store.home_dir(&bot);
    std::fs::write(
        home.join(crate::home::MEMORY_FILE),
        "# Memory\n\n- likes tabs\n- prefers tabs\n- ships on Friday\n",
    )
    .expect("seed");
    let changed = world
        .manager
        .tidy_memory_with_model(&bot, 50)
        .expect("tidy");
    assert!(changed >= 1);
    let files = crate::memory::MemoryFiles::new(&home);
    assert_eq!(files.load().expect("load").facts().len(), 2);
    let history = files.history();
    assert_eq!(history.last().map(|h| h.op.as_str()), Some("tidy-model"));
    assert!(files.undo(&history[0], 60).expect("undo"));
    assert_eq!(files.load().expect("load").facts().len(), 3);
}

#[test]
fn model_tidy_reports_a_model_that_returns_no_facts() {
    let runner = scripted(|_, _| Ok("I tidied it.".to_owned()));
    let mut world = World::new(runner);
    let bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("bot");
    std::fs::write(
        world.store.home_dir(&bot).join(crate::home::MEMORY_FILE),
        "- a\n",
    )
    .expect("seed");
    let err = world
        .manager
        .tidy_memory_with_model(&bot, 10)
        .expect_err("refused");
    assert!(err.contains("fact list"));
}

#[test]
fn webhook_event_runs_the_bot_with_the_payload() {
    let runner = echo();
    let mut world = World::new(runner.clone());
    let bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("bot");
    let event = crate::webhooks::WebhookEvent {
        at: 10,
        bot_id: bot.id.clone(),
        hook_id: "h1".into(),
        provider: crate::model::WebhookProvider::GitHub,
        event: "pull_request".into(),
        delivery: "d-1".into(),
        payload: json!({"action": "opened", "number": 7}),
    };
    world.manager.run_webhook(&bot, &event);
    let log = crate::home::chat_log_path(&world.store.home_dir(&bot), crate::manager::HOME_CHAT);
    assert!(eventually(WAIT, || !crate::chatlog::load(&log).is_empty()));
    let seen = runner.seen.lock().expect("seen").clone();
    assert!(seen[0].prompt.contains("pull_request") && seen[0].prompt.contains("\"number\":7"));
    assert!(eventually(WAIT, || world
        .hub
        .events(Some(&bot.id))
        .iter()
        .any(
            |e| e.kind == EventKind::ScheduleRun && e.text.contains("GitHub pull_request")
        )));
}

#[test]
fn pr_watch_poll_runs_the_bot_and_reports_events() {
    let server = FakeHttp::start(|req| {
        assert!(req.path.starts_with("/repos/o/r/pulls"));
        HttpResponse::json(&json!([
            {"number": 7, "title": "Add cache", "updated_at": "2026-01-01T00:00:00Z",
             "html_url": "https://forge.local/o/r/pull/7", "state": "open", "merged_at": null}
        ]))
    });
    let runner = echo();
    let mut world = World::new(runner.clone());
    let mut bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("bot");
    bot.pr_watch = PrWatch {
        enabled: true,
        repos: vec!["o/r".into()],
        endpoint: server.url(),
        ..PrWatch::default()
    };
    let mut single = [bot.clone()];
    assert!(world.manager.poll_pr_watch(&mut single[0], 100));
    assert_eq!(single[0].pr_watch.seen.len(), 1);
    let log = crate::home::chat_log_path(&world.store.home_dir(&bot), crate::manager::HOME_CHAT);
    assert!(eventually(WAIT, || !crate::chatlog::load(&log).is_empty()));
    assert!(eventually(WAIT, || world
        .hub
        .events(Some(&bot.id))
        .iter()
        .any(
            |e| e.kind == EventKind::PrWatch && e.text.contains("o/r#7 opened")
        )));
    let seen = runner.seen.lock().expect("seen").clone();
    assert!(seen[0].prompt.contains("Add cache"));
    // Not due again before the interval.
    let mut second = single[0].clone();
    assert!(!world.manager.poll_pr_watch(&mut second, 101));
}

fn lark_world(fake: &FakeLark, kind: ConnectorKind) -> (World, Bot) {
    let mut world = World::new(echo());
    let bot = world.bot(
        kind,
        &fake.url(),
        &[("app_id", "cli_1"), ("app_secret", "sec_1")],
        &["ou_user"],
        &[],
    );
    (world, bot)
}

#[test]
fn lark_long_connection_pings_acknowledges_dedupes_and_replies() {
    let fake = FakeLark::start("cli_1", "sec_1");
    let (world, bot) = lark_world(&fake, ConnectorKind::Lark);
    assert!(
        world.connected(&bot),
        "{:?}",
        world.manager.statuses(&bot.id)
    );
    assert_eq!(
        world.manager.statuses(&bot.id)[0].1,
        ConnectorStatus::Connected("Fake Bot".to_owned())
    );
    assert!(
        eventually(WAIT, || fake
            .frames()
            .iter()
            .any(|f| f.header("type") == Some("ping"))),
        "the client pings right after connecting"
    );

    fake.push_text("e1", "oc_1", "p2p", "ou_user", "hello", false);
    assert!(eventually(WAIT, || !fake.sent().is_empty()));
    let sent = fake.sent();
    assert_eq!(sent[0].text, "Echo: hello");
    assert!(sent[0].reply && sent[0].target == "om_e1" && !sent[0].in_thread);
    let ack = fake
        .frames()
        .into_iter()
        .find(|f| f.header("type") == Some("event"))
        .expect("acknowledgement");
    assert_eq!(ack.payload.as_deref(), Some(br#"{"code":200}"#.as_slice()));
    assert!(ack.header("biz_rt").is_some());

    // The service redelivers an event it did not see acknowledged: it is answered once.
    fake.push_text("e1", "oc_1", "p2p", "ou_user", "hello", false);
    fake.push_text("e2", "oc_g", "group", "ou_user", "not for the bot", false);
    fake.push_text("e3", "oc_g", "group", "ou_user", "summarise", true);
    fake.push_text("e4", "oc_1", "p2p", "ou_stranger", "let me in", false);
    fake.push_image("e5", "oc_1", "ou_user");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text == "Echo: summarise")));
    std::thread::sleep(Duration::from_millis(300));
    let texts: Vec<String> = fake.sent().into_iter().map(|m| m.text).collect();
    assert_eq!(
        texts.iter().filter(|t| *t == "Echo: hello").count(),
        1,
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("not for the bot")));
    assert!(
        texts.iter().any(|t| t.contains("allow-list")),
        "the stranger is told once: {texts:?}"
    );
    let acks = fake
        .frames()
        .iter()
        .filter(|f| f.header("type") == Some("event"))
        .count();
    assert!(
        acks >= 6,
        "every event frame is acknowledged, even ignored ones ({acks})"
    );
    assert_eq!(fake.tokens_issued(), 1, "the tenant token is cached");
}

#[test]
fn lark_reassembles_fragmented_events_and_refreshes_an_expired_token() {
    let fake = FakeLark::start("cli_1", "sec_1");
    let (world, bot) = lark_world(&fake, ConnectorKind::Feishu);
    assert!(world.connected(&bot));
    let long = "line of words ".repeat(40);
    fake.push_fragmented("f1", "oc_1", "ou_user", &long, 4);
    assert!(eventually(WAIT, || !fake.sent().is_empty()));
    assert_eq!(fake.sent()[0].text, format!("Echo: {}", long.trim()));

    fake.expire_token_on_next_send();
    fake.push_text("f2", "oc_1", "p2p", "ou_user", "after expiry", false);
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text == "Echo: after expiry")));
    assert!(fake.tokens_issued() >= 2, "a new token was requested");
}

#[test]
fn lark_bad_credentials_stop_and_busy_endpoint_is_retried() {
    let fake = FakeLark::start("cli_1", "sec_1");
    let mut world = World::new(echo());
    let bot = world.bot(
        ConnectorKind::Lark,
        &fake.url(),
        &[("app_id", "cli_1"), ("app_secret", "wrong")],
        &["ou_user"],
        &[],
    );
    assert!(eventually(WAIT, || matches!(
        world.manager.statuses(&bot.id)[0].1,
        ConnectorStatus::Failed(ref why) if why.contains("rejected")
    )));
    assert_eq!(fake.connections(), 0);

    let busy = FakeLark::start("cli_2", "sec_2");
    busy.fail_next_endpoint(&json!({"code": 1_000_040_343_i64, "msg": "busy"}));
    let mut second = World::new(echo());
    let bot2 = second.bot(
        ConnectorKind::Lark,
        &busy.url(),
        &[("app_id", "cli_2"), ("app_secret", "sec_2")],
        &["ou_user"],
        &[],
    );
    assert!(second.connected(&bot2));
    assert!(busy.endpoint_calls() >= 2);

    let mut third = World::new(echo());
    let bot3 = third.bot(
        ConnectorKind::Lark,
        &busy.url(),
        &[("app_id", "cli_2")],
        &[],
        &[],
    );
    assert!(eventually(WAIT, || matches!(
        third.manager.statuses(&bot3.id)[0].1,
        ConnectorStatus::Failed(ref why) if why.contains("both")
    )));
}

#[test]
fn lark_send_rate_limit_is_retried() {
    let fake = FakeLark::start("cli_1", "sec_1");
    let (world, bot) = lark_world(&fake, ConnectorKind::Lark);
    assert!(world.connected(&bot));
    fake.fail_next_send(
        429,
        &json!({"code": 99_991_400_i64, "msg": "request trigger frequency limit"}),
    );
    fake.push_text("r1", "oc_1", "p2p", "ou_user", "limited", false);
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|m| m.text == "Echo: limited")));
}

#[cfg(unix)]
mod imessage {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use rusqlite::{Connection, params};

    use super::*;

    fn apple_now() -> i64 {
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()) as i64;
        (unix - 978_307_200) * 1_000_000_000
    }

    fn create_db(path: &Path) -> Connection {
        let db = Connection::open(path).expect("open db");
        db.execute_batch(
            "CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT, service TEXT);
             CREATE TABLE chat (ROWID INTEGER PRIMARY KEY, guid TEXT, chat_identifier TEXT);
             CREATE TABLE chat_handle_join (chat_id INTEGER, handle_id INTEGER);
             CREATE TABLE message (ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid TEXT, text TEXT,
               attributedBody BLOB, handle_id INTEGER DEFAULT 0, service TEXT DEFAULT 'iMessage',
               is_from_me INTEGER DEFAULT 0, date INTEGER, associated_message_type INTEGER DEFAULT 0,
               item_type INTEGER DEFAULT 0, group_action_type INTEGER DEFAULT 0,
               cache_has_attachments INTEGER DEFAULT 0, balloon_bundle_id TEXT);
             CREATE TABLE chat_message_join (chat_id INTEGER, message_id INTEGER);
             INSERT INTO handle VALUES (1, 'me@mail.test', 'iMessage'), (2, '+15550001111', 'iMessage');
             INSERT INTO chat VALUES (1, 'iMessage;-;me@mail.test', 'me@mail.test'),
               (2, 'iMessage;-;+15550001111', '+15550001111'), (3, 'chat9000', 'chat9000');
             INSERT INTO chat_handle_join VALUES (1, 1), (2, 2), (3, 1), (3, 2);",
        )
        .expect("schema");
        db
    }

    fn add(
        db: &Connection,
        chat: i64,
        guid: &str,
        text: Option<&str>,
        rich: Option<Vec<u8>>,
        from_me: i64,
        date: i64,
    ) {
        db.execute(
            "INSERT INTO message (guid, text, attributedBody, is_from_me, date) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![guid, text, rich, from_me, date],
        )
        .expect("insert message");
        let id = db.last_insert_rowid();
        db.execute(
            "INSERT INTO chat_message_join VALUES (?1, ?2)",
            params![chat, id],
        )
        .expect("join");
    }

    fn rich(text: &str) -> Vec<u8> {
        let mut blob = vec![
            0x04, 0x0b, 0x73, 0x74, 0x72, 0x65, 0x61, 0x6d, 0x74, 0x79, 0x70, 0x65, 0x64, 0x81,
            0xe8, 0x03, 0x84, 0x01, 0x40, 0x84, 0x84, 0x84, 0x12, 0x4e, 0x53, 0x41, 0x74, 0x74,
            0x72, 0x69, 0x62, 0x75, 0x74, 0x65, 0x64, 0x53, 0x74, 0x72, 0x69, 0x6e, 0x67, 0x00,
            0x84, 0x84, 0x08, 0x4e, 0x53, 0x4f, 0x62, 0x6a, 0x65, 0x63, 0x74, 0x00, 0x85, 0x92,
            0x84, 0x84, 0x84, 0x08, 0x4e, 0x53, 0x53, 0x74, 0x72, 0x69, 0x6e, 0x67, 0x01, 0x94,
            0x84, 0x01, 0x2b,
        ];
        blob.push(text.len() as u8);
        blob.extend_from_slice(text.as_bytes());
        blob.push(0x86);
        blob
    }

    fn fake_sender(dir: &Path, exit: i32, stderr: &str) -> PathBuf {
        let path = dir.join("osascript");
        let body = format!(
            "#!/bin/sh\nprintf '%s\\t%s\\n' \"$3\" \"$4\" >> \"$(dirname \"$0\")/sent.log\"\n[ -n '{stderr}' ] && printf '%s' '{stderr}' >&2\nexit {exit}\n"
        );
        std::fs::write(&path, body).expect("script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        path
    }

    fn sent_log(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("sent.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn imessage_reads_only_the_owners_own_thread_and_replies_through_messages() {
        let scratch = TestDir::new("imessage");
        let db_path = scratch.join("chat.db");
        let db = create_db(&db_path);
        add(
            &db,
            1,
            "g-old",
            Some("old history"),
            None,
            0,
            apple_now() - 7_200_000_000_000,
        );
        let sender = fake_sender(&scratch, 0, "");
        let mut world = World::with_sender(echo(), Some(sender));
        let bot = world.bot(
            ConnectorKind::IMessage,
            &db_path.to_string_lossy(),
            &[],
            &["Me@Mail.test"],
            &[],
        );
        assert!(
            world.connected(&bot),
            "{:?}",
            world.manager.statuses(&bot.id)
        );
        assert_eq!(
            world.manager.statuses(&bot.id)[0].1,
            ConnectorStatus::Connected("me@mail.test".to_owned())
        );

        add(&db, 1, "g-1", Some("hello"), None, 0, apple_now());
        add(&db, 2, "g-2", Some("from a friend"), None, 0, apple_now());
        add(&db, 3, "g-3", Some("group chatter"), None, 0, apple_now());
        add(
            &db,
            1,
            "g-4",
            None,
            Some(rich("rich hello")),
            1,
            apple_now() + 10_000_000_000,
        );
        let both = |log: &[String]| {
            log.iter().any(|l| l.ends_with("Echo: hello"))
                && log.iter().any(|l| l.ends_with("Echo: rich hello"))
        };
        assert!(
            eventually(WAIT, || both(&sent_log(&scratch))),
            "{:?}",
            sent_log(&scratch)
        );
        let log = sent_log(&scratch);
        assert!(
            log.iter()
                .all(|l| l.starts_with("iMessage;-;me@mail.test\t")),
            "{log:?}"
        );

        // Our own replies come back as rows; they are not answered again.
        add(
            &db,
            1,
            "g-5",
            Some("Echo: hello"),
            None,
            1,
            apple_now() + 20_000_000_000,
        );
        add(
            &db,
            1,
            "g-6",
            Some("one more"),
            None,
            0,
            apple_now() + 30_000_000_000,
        );
        assert!(eventually(WAIT, || sent_log(&scratch)
            .iter()
            .any(|l| l.ends_with("Echo: one more"))));
        std::thread::sleep(Duration::from_millis(300));
        let log = sent_log(&scratch);
        assert_eq!(
            log.iter().filter(|l| l.ends_with("Echo: hello")).count(),
            1,
            "{log:?}"
        );
        assert!(
            !log.iter()
                .any(|l| l.contains("friend") || l.contains("group") || l.contains("old history"))
        );
    }

    #[test]
    fn imessage_needs_an_address_and_a_readable_database() {
        let scratch = TestDir::new("imessage-bad");
        let db_path = scratch.join("chat.db");
        drop(create_db(&db_path));
        let mut world = World::with_sender(echo(), None);
        let none = world.bot(
            ConnectorKind::IMessage,
            &db_path.to_string_lossy(),
            &[],
            &[],
            &[],
        );
        assert!(eventually(WAIT, || matches!(
            world.manager.statuses(&none.id)[0].1,
            ConnectorStatus::Failed(ref why) if why.contains("Allowed people")
        )));
        let mut second = World::with_sender(echo(), None);
        let missing = second.bot(
            ConnectorKind::IMessage,
            &scratch.join("absent.db").to_string_lossy(),
            &[],
            &["me@mail.test"],
            &[],
        );
        assert!(eventually(WAIT, || matches!(
            second.manager.statuses(&missing.id)[0].1,
            ConnectorStatus::Retrying(ref why) if why.contains("No Messages database")
        )));
    }

    #[test]
    fn a_refused_send_explains_the_permission_to_grant() {
        use crate::connector::{ConnectorEnv, ConnectorHandle};
        let scratch = TestDir::new("imessage-deny");
        let db_path = scratch.join("chat.db");
        drop(create_db(&db_path));
        let sender = fake_sender(
            &scratch,
            1,
            "execution error: Not authorized to send Apple events to Messages. (-1743)",
        );
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = ConnectorHandle::start(
            ConnectorEnv {
                bot_id: "b".into(),
                config: ConnectorConfig {
                    allowed_users: vec!["me@mail.test".into()],
                    endpoint: db_path.to_string_lossy().into_owned(),
                    ..ConnectorConfig::new(ConnectorKind::IMessage)
                },
                secrets: Arc::new(MemorySecretStore::default()),
                state_dir: None,
                poll_secs: 1,
                sender: Some(sender),
            },
            tx,
        );
        let err = handle
            .poster()
            .post("iMessage;-;me@mail.test", None, None, "hi")
            .expect_err("denied");
        assert!(err.message.contains("Automation"), "{}", err.message);
    }
}
