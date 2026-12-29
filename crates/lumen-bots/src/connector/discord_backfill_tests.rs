//! Messages sent while the bot was away arrive once, in order, after it reconnects.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;

use super::{ConnectorEnv, ConnectorHandle, Delivery};
use crate::fakes::FakeDiscord;
use crate::model::{ConnectorConfig, ConnectorKind};
use crate::secrets::{MemorySecretStore, SERVICE, SecretStore, account};

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for a message that should not come to have come.
const SETTLE: Duration = Duration::from_millis(700);
const HOUR: Duration = Duration::from_secs(3600);

struct Running {
    handle: ConnectorHandle,
    received: Receiver<Delivery>,
}

fn connect(fake: &FakeDiscord, state: &Path) -> Running {
    let secrets = Arc::new(MemorySecretStore::default());
    secrets
        .put(SERVICE, &account("bot", "discord", "bot_token"), "tok")
        .expect("secret");
    let env = ConnectorEnv {
        bot_id: "bot".to_owned(),
        config: ConnectorConfig {
            endpoint: fake.url(),
            ..ConnectorConfig::new(ConnectorKind::Discord)
        },
        secrets,
        state_dir: Some(state.to_path_buf()),
        poll_secs: 1,
        sender: None,
    };
    let (inbox, received) = mpsc::channel();
    let handle = ConnectorHandle::start(env, inbox);
    let end = Instant::now() + WAIT;
    while !handle.status().is_connected() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(handle.status().is_connected(), "{:?}", handle.status());
    Running { handle, received }
}

impl Running {
    /// The next message, accepted as a bot that handled it would.
    fn take(&self) -> (String, bool) {
        let delivery = self.received.recv_timeout(WAIT).expect("a message");
        let got = (delivery.message.text.clone(), delivery.message.direct);
        delivery.accept();
        got
    }

    fn text(&self) -> String {
        self.take().0
    }

    /// The next delivery, which must be the notice that messages of `C1` were skipped.
    fn skipped(&self) -> usize {
        let delivery = self.received.recv_timeout(WAIT).expect("a notice");
        assert_eq!(delivery.message.chat, "C1");
        let count = delivery.missed;
        delivery.accept();
        count
    }

    fn quiet(&self) {
        if let Ok(delivery) = self.received.recv_timeout(SETTLE) {
            panic!("unexpected {:?}", delivery.message.text);
        }
    }

    fn stop(self) {
        self.handle.stop();
        // The thread drops its sender when it has ended.
        while self.received.recv_timeout(WAIT).is_ok() {}
    }
}

fn history_requests(fake: &FakeDiscord) -> usize {
    fake.requests()
        .iter()
        .filter(|r| r.method == "GET" && r.path.ends_with("/messages"))
        .count()
}

/// A position saved long ago for guild channel `C1`.
fn saved_position(state: &Path) {
    std::fs::create_dir_all(state).expect("dir");
    std::fs::write(
        state.join("discord-bot.seen"),
        r#"{"C1":{"last":"1","guild":true}}"#,
    )
    .expect("write");
}

#[test]
fn discord_first_run_backfills_nothing() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-first"));
    fake.miss_message("C1", "u1", "before the bot existed", HOUR);
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    assert_eq!(running.text(), "one");
    running.quiet();
    assert_eq!(history_requests(&fake), 0);
}

#[test]
fn discord_delivers_what_was_sent_while_away_once_and_in_order() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-away"));
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    fake.push_message("D1", "u1", "dm one", false, false);
    assert_eq!(running.text(), "one");
    assert_eq!(running.text(), "dm one");
    running.stop();

    fake.miss_message("C1", "u1", "two", Duration::ZERO);
    fake.miss_message("C1", "BOT1", "my own answer", Duration::ZERO);
    fake.miss_message("C1", "u2", "three", Duration::ZERO);
    fake.miss_message("D1", "u1", "dm two", Duration::ZERO);
    // Also dispatched live on the new connection, while history lists it too.
    fake.push_message("C1", "u1", "four", false, true);

    let next = connect(&fake, &dir);
    let mut got: Vec<(String, bool)> = (0..4).map(|_| next.take()).collect();
    next.quiet();
    let direct: Vec<&str> = got
        .iter()
        .filter(|(_, direct)| *direct)
        .map(|(text, _)| text.as_str())
        .collect();
    assert_eq!(direct, ["dm two"], "{got:?}");
    got.retain(|(_, direct)| !direct);
    let guild: Vec<&str> = got.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(guild, ["two", "three", "four"]);
    next.stop();

    let again = connect(&fake, &dir);
    again.quiet();
}

#[test]
fn discord_message_not_handled_before_a_stop_comes_again() {
    let (fake, dir) = (
        FakeDiscord::start("tok", 1000),
        TestDir::new("dc-unhandled"),
    );
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    assert_eq!(running.text(), "one");
    fake.push_message("C1", "u1", "two", false, true);
    drop(running.received.recv_timeout(WAIT).expect("two"));
    running.stop();
    let next = connect(&fake, &dir);
    assert_eq!(next.text(), "two");
    next.quiet();
}

#[test]
fn discord_backfills_after_the_resume_window_has_passed() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-expired"));
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    assert_eq!(running.text(), "one");
    fake.expire_session();
    fake.miss_message("C1", "u1", "two", Duration::ZERO);
    fake.disconnect();
    assert_eq!(running.text(), "two");
    running.quiet();
}

#[test]
fn discord_resume_replays_without_backfill_or_repeats() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-resume"));
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    assert_eq!(running.text(), "one");
    fake.disconnect();
    fake.push_message("C1", "u1", "two", false, true);
    assert_eq!(running.text(), "two");
    running.quiet();
    assert_eq!(fake.connections(), 2);
    assert_eq!(history_requests(&fake), 0);
}

#[test]
fn discord_backfill_leaves_out_what_is_older_than_a_day_and_says_so() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-bounds"));
    saved_position(&dir);
    fake.miss_message("C1", "u1", "too old", 25 * HOUR);
    for n in 0..105 {
        fake.miss_message("C1", "u1", &format!("m{n}"), HOUR);
    }
    let running = connect(&fake, &dir);
    assert_eq!(running.skipped(), 1);
    for n in 0..105 {
        assert_eq!(running.text(), format!("m{n}"));
    }
    running.quiet();
    assert_eq!(history_requests(&fake), 2);
}

#[test]
fn discord_backfill_keeps_the_newest_five_pages_and_counts_the_oldest_it_skips() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-pages"));
    saved_position(&dir);
    for n in 0..530 {
        fake.miss_message("C1", "u1", &format!("m{n}"), HOUR);
    }
    let running = connect(&fake, &dir);
    assert_eq!(running.skipped(), 30);
    for n in 30..530 {
        assert_eq!(running.text(), format!("m{n}"));
    }
    running.quiet();
}

#[test]
fn discord_a_channel_that_cannot_be_listed_is_read_at_the_next_ready() {
    let (fake, dir) = (FakeDiscord::start("tok", 1000), TestDir::new("dc-gap"));
    let running = connect(&fake, &dir);
    fake.push_message("C1", "u1", "one", false, true);
    assert_eq!(running.text(), "one");
    running.stop();

    fake.miss_message("C1", "u1", "two", Duration::ZERO);
    fake.fail_history(3);
    let next = connect(&fake, &dir);
    fake.push_message("C1", "u1", "three", false, true);
    assert_eq!(next.text(), "three");
    next.quiet();
    assert_eq!(history_requests(&fake), 3);
    next.stop();

    let again = connect(&fake, &dir);
    assert_eq!(again.text(), "two");
    again.quiet();
    again.stop();
    connect(&fake, &dir).quiet();
}
