//! No connector confirms a message to its service before the bot has handled it.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;

use super::{ConnectorEnv, ConnectorHandle, lark_pb};
use crate::fakes::{FakeLark, FakeSlack, FakeTelegram};
use crate::model::{ConnectorConfig, ConnectorKind};
use crate::secrets::{MemorySecretStore, SERVICE, SecretStore, account};

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for a connector that does not wait to have confirmed already.
const SETTLE: Duration = Duration::from_millis(300);

fn until(check: impl Fn() -> bool) -> bool {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    check()
}

fn env(
    kind: ConnectorKind,
    endpoint: &str,
    tokens: &[(&str, &str)],
    users: &[&str],
    state: &Path,
) -> ConnectorEnv {
    let secrets = Arc::new(MemorySecretStore::default());
    for (field, value) in tokens {
        secrets
            .put(SERVICE, &account("bot", kind.slug(), field), value)
            .expect("secret");
    }
    ConnectorEnv {
        bot_id: "bot".to_owned(),
        config: ConnectorConfig {
            endpoint: endpoint.to_owned(),
            allowed_users: users.iter().map(ToString::to_string).collect(),
            ..ConnectorConfig::new(kind)
        },
        secrets,
        state_dir: Some(state.to_path_buf()),
        poll_secs: 2,
        sender: None,
    }
}

struct Running {
    handle: ConnectorHandle,
    received: Receiver<super::Delivery>,
}

fn connect(env: ConnectorEnv) -> Running {
    let (inbox, received) = mpsc::channel();
    let running = Running {
        handle: ConnectorHandle::start(env, inbox),
        received,
    };
    assert!(
        until(|| running.handle.status().is_connected()),
        "{:?}",
        running.handle.status()
    );
    running
}

impl Drop for Running {
    /// The bot writes its position into the test folder, which goes right after this.
    fn drop(&mut self) {
        // A hand-over that waits for an answer ends when nobody can give one.
        self.received = mpsc::channel().1;
        self.handle.stop_and_join();
    }
}

impl Running {
    fn next(&self) -> super::Delivery {
        self.received.recv_timeout(WAIT).expect("a message")
    }

    /// The connector thread ended without handing anything more over.
    fn ended_quietly(&self) -> bool {
        matches!(
            self.received.recv_timeout(WAIT),
            Err(RecvTimeoutError::Disconnected)
        )
    }
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn telegram(fake: &FakeTelegram, state: &Path) -> ConnectorEnv {
    env(
        ConnectorKind::Telegram,
        &fake.url(),
        &[("bot_token", fake.token())],
        &["42"],
        state,
    )
}

#[test]
fn a_telegram_poll_answering_after_stop_is_discarded() {
    let (fake, dir) = (FakeTelegram::start("1:A"), TestDir::new("delivery-tg-stop"));
    let running = connect(telegram(&fake, &dir));
    assert!(until(|| !fake.poll_bodies().is_empty()));
    running.handle.stop();
    fake.push_message(42, 42, "private", "late");
    assert!(running.ended_quietly(), "nothing is handed over after stop");
    assert_eq!(read(&dir.join("telegram-bot.offset")), None);
}

#[test]
fn a_telegram_update_is_not_confirmed_until_it_is_handled() {
    let (fake, dir) = (FakeTelegram::start("1:A"), TestDir::new("delivery-tg-hold"));
    let running = connect(telegram(&fake, &dir));
    fake.push_message(42, 42, "private", "hello");
    let held = running.next();
    std::thread::sleep(SETTLE);
    assert_eq!(read(&dir.join("telegram-bot.offset")), None);
    assert_eq!(fake.poll_bodies().len(), 1, "no poll confirms it meanwhile");
    // Dropped unhandled, as a stopping host does.
    drop(held);
    assert!(running.ended_quietly());
    assert_eq!(read(&dir.join("telegram-bot.offset")), None);

    let next = connect(telegram(&fake, &dir));
    let again = next.next();
    assert_eq!(again.message.text, "hello", "the service sends it again");
    again.accept();
    assert!(until(
        || read(&dir.join("telegram-bot.offset")).is_some_and(|offset| offset == "101")
    ));
    assert!(until(|| fake
        .poll_bodies()
        .last()
        .is_some_and(|body| body["offset"] == 101)));
}

#[test]
fn a_slack_envelope_is_not_acknowledged_until_it_is_handled() {
    let (fake, dir) = (
        FakeSlack::start("xapp-1-A", "xoxb-1-B"),
        TestDir::new("delivery-slack"),
    );
    let slack = || {
        env(
            ConnectorKind::Slack,
            &fake.url(),
            &[("app_token", "xapp-1-A"), ("bot_token", "xoxb-1-B")],
            &["U1"],
            &dir,
        )
    };
    let running = connect(slack());
    fake.push_dm("D1", "U1", "first", "Ev1");
    let first = running.next();
    std::thread::sleep(SETTLE);
    assert!(fake.acks().is_empty(), "{:?}", fake.acks());
    first.accept();
    assert!(until(|| fake.acks().len() == 1));
    fake.push_dm("D1", "U1", "second", "Ev2");
    drop(running.next());
    assert!(running.ended_quietly());
    assert_eq!(fake.acks().len(), 1, "an unhandled envelope stays open");
}

#[test]
fn a_lark_event_is_not_acknowledged_until_it_is_handled() {
    let (fake, dir) = (
        FakeLark::start("cli_fake", "secret"),
        TestDir::new("delivery-lark"),
    );
    let lark = env(
        ConnectorKind::Lark,
        &fake.url(),
        &[("app_id", "cli_fake"), ("app_secret", "secret")],
        &["ou_user"],
        &dir,
    );
    let answers = || {
        fake.frames()
            .iter()
            .filter(|frame| frame.method == lark_pb::METHOD_DATA)
            .count()
    };
    let running = connect(lark);
    // Split as the service splits a large event: only the whole event is answered.
    fake.push_text_in_pieces("Ev1", "oc_1", "ou_user", "first", 3);
    let first = running.next();
    assert_eq!(first.message.text, "first");
    std::thread::sleep(SETTLE);
    assert_eq!(answers(), 0);
    first.accept();
    assert!(until(|| answers() == 1));
    fake.push_text("Ev2", "oc_1", "p2p", "ou_user", "second", false);
    drop(running.next());
    assert!(running.ended_quietly());
    assert_eq!(answers(), 1);
}

fn messages_database(path: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(path).expect("database");
    db.execute_batch(
        "CREATE TABLE message (ROWID INTEGER PRIMARY KEY, guid TEXT, text TEXT, attributedBody BLOB, \
            date INTEGER, service TEXT, associated_message_type INTEGER, item_type INTEGER, \
            group_action_type INTEGER, cache_has_attachments INTEGER, balloon_bundle_id TEXT);
         CREATE TABLE chat (ROWID INTEGER PRIMARY KEY, guid TEXT);
         CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT);
         CREATE TABLE chat_message_join (chat_id INTEGER, message_id INTEGER);
         CREATE TABLE chat_handle_join (chat_id INTEGER, handle_id INTEGER);
         INSERT INTO chat VALUES (1, 'iMessage;-;me@mail.test');
         INSERT INTO handle VALUES (1, 'me@mail.test');
         INSERT INTO chat_handle_join VALUES (1, 1);",
    )
    .expect("schema");
    db
}

fn type_message(db: &rusqlite::Connection, row: i64, text: &str) {
    // Nanoseconds since 2001-01-01, as the Messages database stores dates.
    let now = lumen_core::timeutil::now_secs();
    let date = i64::try_from(now.saturating_sub(978_307_200)).expect("date") * 1_000_000_000;
    db.execute_batch(&format!(
        "INSERT INTO message VALUES ({row}, 'guid-{row}', '{text}', NULL, {date}, 'iMessage', 0, 0, 0, 0, NULL);
         INSERT INTO chat_message_join VALUES (1, {row});"
    ))
    .expect("row");
}

#[test]
fn an_imessage_cursor_waits_until_the_message_is_handled() {
    let dir = TestDir::new("delivery-imessage");
    let path = dir.join("chat.db");
    let db = messages_database(&path);
    let imessage = || {
        env(
            ConnectorKind::IMessage,
            &path.to_string_lossy(),
            &[],
            &["me@mail.test"],
            &dir,
        )
    };
    let cursor = dir.join("imessage-bot.cursor");
    let running = connect(imessage());
    assert!(until(|| read(&cursor).is_some_and(|c| c == "0")));
    type_message(&db, 1, "hello");
    let held = running.next();
    std::thread::sleep(SETTLE);
    assert_eq!(read(&cursor).as_deref(), Some("0"));
    drop(held);
    assert!(running.ended_quietly());
    assert_eq!(read(&cursor).as_deref(), Some("0"));

    let next = connect(imessage());
    let again = next.next();
    assert_eq!(again.message.text, "hello");
    again.accept();
    assert!(until(|| read(&cursor).is_some_and(|c| c == "1")));
}

#[test]
fn a_delivery_still_waiting_when_the_bot_goes_away_is_not_accepted() {
    let (inbox, received) = mpsc::channel();
    let message = super::Inbound {
        kind: ConnectorKind::Telegram,
        chat: "1".to_owned(),
        user: "1".to_owned(),
        user_name: String::new(),
        text: "hi".to_owned(),
        message_id: "1".to_owned(),
        thread: None,
        direct: true,
        mentioned: false,
        media: Vec::new(),
    };
    let connector = std::thread::spawn(move || super::deliver(&inbox, message));
    std::thread::sleep(SETTLE);
    assert!(!connector.is_finished(), "it waits for the answer");
    drop(received);
    assert!(!connector.join().expect("connector"));
}

const ROUNDS: usize = 50;

/// Hold a delivery on one connector, stop it, start its successor, then accept: the successor
/// must get only what came later.
#[test]
fn a_restarted_telegram_bot_never_runs_a_message_twice() {
    let mut passes = 0;
    for _ in 0..ROUNDS {
        let (fake, dir) = (
            FakeTelegram::start("1:A"),
            TestDir::new("delivery-tg-restart"),
        );
        let old = connect(telegram(&fake, &dir));
        fake.push_message(42, 42, "private", "hello");
        let held = old.next();
        old.handle.stop();
        let new = connect(telegram(&fake, &dir));
        // Long enough for a successor that does not wait to have read the old offset.
        std::thread::sleep(Duration::from_millis(50));
        held.accept();
        assert!(until(|| read(&dir.join("telegram-bot.offset")).is_some()));
        fake.push_message(42, 42, "private", "next");
        passes += usize::from(new.next().message.text == "next");
    }
    eprintln!("telegram restart: {passes}/{ROUNDS}");
    assert_eq!(passes, ROUNDS);
}

fn imessage_restart_round() -> bool {
    let dir = TestDir::new("delivery-im-restart");
    let path = dir.join("chat.db");
    let db = messages_database(&path);
    let cursor = dir.join("imessage-bot.cursor");
    let old = connect(imessage(&path, &dir));
    assert!(until(|| read(&cursor).is_some()));
    type_message(&db, 1, "hello");
    let held = old.next();
    old.handle.stop();
    let new = connect(imessage(&path, &dir));
    std::thread::sleep(Duration::from_millis(50));
    held.accept();
    assert!(until(|| read(&cursor).is_some_and(|c| c == "1")));
    type_message(&db, 2, "next");
    new.next().message.text == "next"
}

#[test]
fn a_restarted_imessage_bot_never_runs_a_message_twice() {
    // All side by side: each round waits out two database polls and does nothing else meanwhile.
    let passes: usize = std::thread::scope(|scope| {
        let rounds: [_; ROUNDS] = std::array::from_fn(|_| scope.spawn(imessage_restart_round));
        rounds
            .into_iter()
            .filter_map(|round| round.join().ok())
            .filter(|&passed| passed)
            .count()
    });
    eprintln!("imessage restart: {passes}/{ROUNDS}");
    assert_eq!(passes, ROUNDS);
}

/// Two processes on one state folder: each message is handed to exactly one of them.
fn handled_once(first: &Running, second: &Running, send: impl Fn(&str)) {
    for text in ["one", "two", "three"] {
        send(text);
        let mut got = Vec::new();
        let end = Instant::now() + Duration::from_secs(5);
        let mut quiet_from = None;
        while Instant::now() < end && quiet_from.is_none_or(|at: Instant| at.elapsed() < SETTLE * 4)
        {
            for running in [first, second] {
                if let Ok(delivery) = running.received.try_recv() {
                    got.push(delivery.message.text.clone());
                    // The other one reads the same message while this one is busy.
                    std::thread::sleep(SETTLE);
                    delivery.accept();
                    quiet_from = Some(Instant::now());
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(got, [text]);
    }
}

#[test]
fn two_telegram_connectors_on_one_state_folder_run_each_message_once() {
    let (fake, dir) = (FakeTelegram::start("1:A"), TestDir::new("delivery-tg-two"));
    let first = connect(telegram(&fake, &dir));
    let second = connect(telegram(&fake, &dir));
    handled_once(&first, &second, |text| {
        fake.push_message(42, 42, "private", text);
    });
}

#[test]
fn two_imessage_connectors_on_one_state_folder_run_each_message_once() {
    let dir = TestDir::new("delivery-im-two");
    let path = dir.join("chat.db");
    let db = messages_database(&path);
    let first = connect(imessage(&path, &dir));
    let second = connect(imessage(&path, &dir));
    assert!(until(|| read(&dir.join("imessage-bot.cursor")).is_some()));
    std::thread::sleep(SETTLE);
    let row = std::cell::Cell::new(0);
    handled_once(&first, &second, |text| {
        row.set(row.get() + 1);
        type_message(&db, row.get(), text);
    });
}

fn imessage(database: &Path, state: &Path) -> ConnectorEnv {
    env(
        ConnectorKind::IMessage,
        &database.to_string_lossy(),
        &[],
        &["me@mail.test"],
        state,
    )
}
