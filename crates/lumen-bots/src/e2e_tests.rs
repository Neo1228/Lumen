//! End-to-end tests: real connector threads and sockets against the hermetic fake servers, a
//! scripted agent runner, and the real bot store, memory files and manager.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_common::testutil::TestDir;
use serde_json::json;

use crate::connector::ConnectorStatus;
use crate::fakes::{FakeSlack, FakeTelegram, eventually};
use crate::host::HostDeps;
use crate::hub::Hub;
use crate::manager::BotManager;
use crate::model::{Bot, ConnectorConfig, ConnectorKind};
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
fn a_webhook_run_is_marked_started_before_the_agent_acts() {
    let marked = Arc::new(Mutex::new(None));
    let dir = TestDir::new("bots-e2e-webhook-mark");
    let root = dir.join("inbox");
    let (seen, claimed) = (marked.clone(), root.join("webhook-claimed"));
    let runner = scripted(move |_, _| {
        let found = std::fs::read_dir(&claimed)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "started"));
        if let Ok(mut marked) = seen.lock() {
            *marked = Some(found);
        }
        Ok("done".to_owned())
    });
    let mut world = World::new(runner);
    let bot = world
        .store
        .create(&mut world.bots, "Ada", None, 1)
        .expect("create bot");
    std::fs::create_dir_all(&root).expect("dir");
    let event = crate::webhooks::WebhookEvent {
        at: 1,
        bot_id: bot.id.clone(),
        hook_id: "h1".into(),
        provider: crate::model::WebhookProvider::GitHub,
        event: "push".into(),
        delivery: "d1".into(),
        payload: json!({}),
    };
    std::fs::write(
        crate::webhooks::inbox_path(&root),
        format!("{}\n", crate::webhooks::encode_event(&event)),
    )
    .expect("write");
    let claim = crate::webhooks::claim_inbox(&root).remove(0);
    world.manager.run_webhook(&bot, claim);
    assert!(eventually(WAIT, || marked
        .lock()
        .is_ok_and(|m| m.is_some())));
    assert_eq!(*marked.lock().expect("marked"), Some(true));
    // Finished: nothing is left behind to report or rerun.
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 0));
    assert!(crate::webhooks::claim_inbox(&root).is_empty());
    assert_eq!(
        std::fs::read_dir(root.join("webhook-claimed"))
            .expect("dir")
            .count(),
        0
    );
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
    assert!(
        eventually(WAIT, || fake
            .posted()
            .iter()
            .any(|p| p.text.contains("Slack connected"))),
        "posted: {:?}, statuses: {:?}",
        fake.posted().iter().map(|p| &p.text).collect::<Vec<_>>(),
        world.manager.statuses(&bot.id)
    );
    fake.push_slash("C9", "U9", "/ask", "may I?");
    assert!(eventually(WAIT, || fake
        .posted()
        .iter()
        .any(|p| p.channel == "C9" && p.text.contains("allow-list"))));

    let (opens, connections, hellos) = (fake.open_calls(), fake.connections(), fake.hellos());
    fake.refresh();
    assert!(
        eventually(WAIT, || fake.open_calls() > opens
            && fake.connections() > connections
            && fake.hellos() > hellos),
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
fn a_plain_yes_in_the_thread_answers_the_approval_question() {
    let fake = FakeSlack::start("xapp-1-A", "xoxb-1-B");
    let runner = scripted(|request, _| {
        let Some(approval) = &request.approval else {
            return Err("no approval hook".to_owned());
        };
        let decision = (approval.0)(lumen_provider::ApprovalRequest::tool(
            "run_command",
            "ls".to_owned(),
        ));
        Ok(format!("decision {decision:?}"))
    });
    let mut world = World::new(runner);
    let bot = world.bot(
        ConnectorKind::Slack,
        &fake.url(),
        &[("app_token", "xapp-1-A"), ("bot_token", "xoxb-1-B")],
        &["U1"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_mention("C1", "U1", "tidy up", "Ev1");
    assert!(eventually(WAIT, || !fake.posted().is_empty()));
    let thread = "1700000000.000100";
    fake.push_thread_reply("C1", "U1", "yes", thread, "Ev2");
    assert!(
        eventually(WAIT, || fake
            .posted()
            .iter()
            .any(|p| p.text == "decision Approve")),
        "{:?}",
        fake.posted().iter().map(|p| &p.text).collect::<Vec<_>>()
    );
    // With no question open, an unmentioned yes is chatter.
    let before = fake.posted().len();
    fake.push_thread_reply("C1", "U1", "yes", thread, "Ev3");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.posted().len(), before);
}

#[test]
fn telegram_attachments_of_a_stranger_are_never_downloaded() {
    use crate::fakes::{FakeHttp, HttpResponse};
    let fake = FakeHttp::start(|request| {
        let ok =
            |result: serde_json::Value| HttpResponse::json(&json!({"ok": true, "result": result}));
        if request.path.ends_with("/getMe") {
            ok(json!({"id": 1, "username": "fake_bot"}))
        } else if request.path.ends_with("/getUpdates") {
            if request.json()["offset"] == 0 {
                ok(json!([{"update_id": 5, "message": {"message_id": 6,
                    "from": {"id": 999, "is_bot": false},
                    "chat": {"id": 999, "type": "private"},
                    "document": {"file_id": "f1", "file_name": "big.bin"}}}]))
            } else {
                std::thread::sleep(Duration::from_millis(50));
                ok(json!([]))
            }
        } else {
            ok(json!({"message_id": 7, "file_path": "documents/big.bin"}))
        }
    });
    let mut world = World::new(echo());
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
    assert!(eventually(WAIT, || fake
        .requests()
        .iter()
        .any(|r| r.path.ends_with("/sendMessage"))));
    assert!(
        !fake.requests().iter().any(|r| r.path.ends_with("/getFile")),
        "nothing is fetched for a sender who was turned away"
    );
}

#[test]
fn a_run_that_panics_does_not_leave_its_conversation_busy() {
    let fake = FakeTelegram::start("123:ABC");
    let runner = scripted(|request, _| {
        assert!(request.prompt != "boom", "scripted failure");
        Ok(format!("Echo: {}", request.prompt))
    });
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "123:ABC")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_message(42, 42, "private", "boom");
    assert!(eventually(WAIT, || runner
        .seen
        .lock()
        .is_ok_and(|seen| seen.len() == 1)));
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 0));
    fake.push_message(42, 42, "private", "after");
    assert!(eventually(WAIT, || fake
        .sent()
        .iter()
        .any(|sent| sent.text == "Echo: after")));
}

/// Runs `slow` until it is cancelled and echoes everything else.
fn slow_or_echo() -> Arc<Scripted> {
    scripted(|request, _| {
        if request.prompt == "slow" {
            while !request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            return Err("stopped".to_owned());
        }
        Ok(format!("Echo: {}", request.prompt))
    })
}

fn said(fake: &FakeTelegram, text: &str) -> usize {
    fake.sent()
        .iter()
        .filter(|sent| sent.text.contains(text))
        .count()
}

#[test]
fn a_queued_message_survives_a_restart_of_its_bot() {
    let fake = FakeTelegram::start("123:ABC");
    let runner = slow_or_echo();
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "123:ABC")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_message(42, 42, "private", "slow");
    assert!(eventually(WAIT, || runner
        .seen
        .lock()
        .is_ok_and(|seen| seen.len() == 1)));
    fake.push_message(42, 42, "private", "next");
    assert!(eventually(WAIT, || said(&fake, "Queued") == 1));
    world.manager.restart(&bot.id);
    world.manager.sync(&world.bots, true);
    assert!(
        eventually(WAIT, || said(&fake, "Echo: next") == 1),
        "{:?}",
        fake.sent()
    );
    // It ran, so another restart does not run it again.
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 0));
    world.manager.restart(&bot.id);
    world.manager.sync(&world.bots, true);
    assert!(world.connected(&bot));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(said(&fake, "Echo: next"), 1);
}

#[test]
fn stop_also_discards_the_stored_queue() {
    let fake = FakeTelegram::start("123:ABC");
    let runner = slow_or_echo();
    let mut world = World::new(runner.clone());
    let bot = world.bot(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", "123:ABC")],
        &["42"],
        &[],
    );
    assert!(world.connected(&bot));
    fake.push_message(42, 42, "private", "slow");
    assert!(eventually(WAIT, || runner
        .seen
        .lock()
        .is_ok_and(|seen| seen.len() == 1)));
    fake.push_message(42, 42, "private", "next");
    assert!(eventually(WAIT, || said(&fake, "Queued") == 1));
    fake.push_message(42, 42, "private", "/stop");
    assert!(eventually(WAIT, || said(&fake, "Stopped.") == 1));
    assert!(eventually(WAIT, || world.manager.active_runs(&bot.id) == 0));
    world.manager.restart(&bot.id);
    world.manager.sync(&world.bots, true);
    assert!(world.connected(&bot));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(said(&fake, "Echo: next"), 0);
}
