//! Which process runs this data directory's background services.
//!
//! Every window, CLI command and SSH host builds a full `State`, but bot connectors, bot
//! schedules and automations must run exactly once per data directory: two pollers take each
//! other's messages, and a short command would consume one and exit before answering. The one
//! process that runs them holds an OS lock. The others leave them alone and take over when the
//! holder exits (or dies: the system releases its lock).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lumen_bots::model::Bot;

/// The lock the running process holds, inside the data directory.
const LOCK_FILE: &str = "background.lock";
/// Bots whose hosts must restart, written by a process that does not run them.
const RESTART_FILE: &str = "bots/restart.json";

/// This process's claim on the data directory's background services.
pub(crate) struct ServiceLease {
    path: PathBuf,
    /// The interactive app or the daemon: it may run the services.
    wanted: bool,
    held: Option<File>,
    /// Another process held the lock at the last try.
    elsewhere: bool,
}

impl ServiceLease {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(LOCK_FILE),
            wanted: false,
            held: None,
            elsewhere: false,
        }
    }

    /// Say whether this process may run the services. Giving up releases the lock.
    pub(crate) fn set_wanted(&mut self, wanted: bool) {
        self.wanted = wanted;
        if !wanted {
            self.held = None;
            self.elsewhere = false;
        }
    }

    /// Take the lock when wanted and free, without waiting. True when it was just taken.
    pub(crate) fn acquire(&mut self) -> bool {
        if !self.wanted || self.held.is_some() {
            return false;
        }
        match lumen_common::fslock::lock_file(&self.path, Duration::ZERO) {
            Ok(file) => {
                self.held = Some(file);
                self.elsewhere = false;
                true
            }
            Err(err) => {
                self.elsewhere = err.kind() == std::io::ErrorKind::WouldBlock;
                false
            }
        }
    }

    pub(crate) const fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Another process runs the services.
    pub(crate) const fn elsewhere(&self) -> bool {
        self.elsewhere
    }
}

/// Modification time and length: enough to notice that another process rewrote a file.
pub(crate) type Stamp = Option<(SystemTime, u64)>;

pub(crate) fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Keep the newer "already ran" marks when the list is re-read, so a process that saved from an
/// older copy cannot make a schedule fire a second time.
pub(crate) fn keep_run_marks(previous: &[Bot], next: &mut [Bot]) {
    for bot in next {
        let Some(old) = previous.iter().find(|old| old.id == bot.id) else {
            continue;
        };
        for schedule in &mut bot.schedules {
            if let Some(seen) = old.schedules.iter().find(|s| s.id == schedule.id) {
                schedule.last_run = schedule.last_run.max(seen.last_run);
            }
        }
        bot.look_around.last_run = bot.look_around.last_run.max(old.look_around.last_run);
        if old.pr_watch.last_poll > bot.pr_watch.last_poll {
            bot.pr_watch.last_poll = old.pr_watch.last_poll;
            bot.pr_watch.seen.clone_from(&old.pr_watch.seen);
        }
    }
}

fn read_restarts(data_dir: &Path) -> HashMap<String, u64> {
    std::fs::read_to_string(data_dir.join(RESTART_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Ask the process that runs the hosts to restart one bot's (its saved tokens changed).
pub(crate) fn request_restart(data_dir: &Path, bot_id: &str) -> std::io::Result<()> {
    let mut asked = read_restarts(data_dir);
    let next = asked.get(bot_id).copied().unwrap_or_default() + 1;
    asked.insert(bot_id.to_owned(), next);
    let text = serde_json::to_string(&asked).map_err(std::io::Error::other)?;
    lumen_core::fsutil::write_private(&data_dir.join(RESTART_FILE), text)
}

/// Restart requests this process has already seen.
#[derive(Default)]
pub(crate) struct Restarts {
    seen: HashMap<String, u64>,
    stamp: Stamp,
}

impl Restarts {
    /// Bots asked to restart since the last call.
    pub(crate) fn take(&mut self, data_dir: &Path) -> HashSet<String> {
        let now = stamp(&data_dir.join(RESTART_FILE));
        if now == self.stamp {
            return HashSet::new();
        }
        self.stamp = now;
        let asked = read_restarts(data_dir);
        let fresh = asked
            .iter()
            .filter(|(id, count)| self.seen.get(*id) != Some(*count))
            .map(|(id, _)| id.clone())
            .collect();
        self.seen = asked;
        fresh
    }
}

#[cfg(test)]
mod tests {
    use lumen_bots::BotStore;
    use lumen_bots::model::{ConnectorConfig, ConnectorKind};
    use lumen_common::testutil::TestDir;

    use super::*;
    use crate::State;

    /// One unpaused bot with an enabled connector that has no token: hosted, it only fails.
    fn add_bot(data: &Path, name: &str) -> String {
        let store = BotStore::new(data.join("bots"));
        let mut bots = store.load();
        let id = store.create(&mut bots, name, None, 1).expect("bot").id;
        for bot in &mut bots {
            if bot.id == id {
                let mut config = ConnectorConfig::new(ConnectorKind::Telegram);
                config.enabled = true;
                bot.connectors.push(config);
            }
        }
        store.save(&bots).expect("save");
        id
    }

    /// Run the next tick's bot work now instead of after the poll interval.
    fn tick_soon(state: &mut State) {
        std::thread::sleep(Duration::from_millis(750));
        state.tick();
    }

    #[test]
    fn bots_hosts_run_in_one_process_of_a_data_dir_and_move_on_when_it_exits() {
        let dir = TestDir::with_prefix("lumen-bots-host", "elect");
        let data = dir.join("data");
        let id = add_bot(&data, "Watcher");

        // A command or an SSH host never takes a message.
        let command = State::headless_with_data_dir(data.clone());
        assert!(!command.bots_host_running(&id));

        let first = State::new_with_data_dir(data.clone());
        assert!(first.bots_host_running(&id));
        let mut second = State::new_with_data_dir(data.clone());
        assert!(!second.bots_host_running(&id));
        assert!(second.bots_hosted_elsewhere());
        assert!(!second.runs_background_services());
        assert!(second.bots_sidebar_rows()[0].running);
        tick_soon(&mut second);
        assert!(!second.bots_host_running(&id));

        drop(first);
        tick_soon(&mut second);
        assert!(second.bots_host_running(&id));
        assert!(!second.bots_hosted_elsewhere());
        drop(command);
    }

    #[test]
    fn bots_hosts_follow_what_another_process_saves_and_the_daemon_may_hold_them() {
        let dir = TestDir::with_prefix("lumen-bots-host", "follow");
        let data = dir.join("data");
        // `lumen serve`: headless, then told to handle what others hand it.
        let mut daemon = State::headless_with_data_dir(data.clone());
        daemon.set_external_polling(true);
        assert!(daemon.runs_background_services());
        let id = add_bot(&data, "Added elsewhere");
        daemon.tick();
        assert!(daemon.bots_host_running(&id));
        daemon.set_external_polling(false);
        assert!(!daemon.bots_host_running(&id));
        assert!(!daemon.runs_background_services());
    }

    #[test]
    fn bots_schedules_stay_untouched_in_a_process_without_the_lease() {
        let dir = TestDir::with_prefix("lumen-bots-host", "schedule");
        let data = dir.join("data");
        let store = BotStore::new(data.join("bots"));
        let mut bots = Vec::new();
        store.create(&mut bots, "Daily", None, 1).expect("bot");
        bots[0].schedules.push(lumen_bots::model::BotSchedule {
            id: "s".to_owned(),
            prompt: "report".to_owned(),
            enabled: true,
            last_run: 1,
            ..lumen_bots::model::BotSchedule::default()
        });
        store.save(&bots).expect("save");
        let _holder =
            lumen_common::fslock::lock_file(&data.join(LOCK_FILE), Duration::ZERO).expect("lease");
        State::headless_with_data_dir(data.clone()).tick();
        State::new_with_data_dir(data.clone()).tick();
        assert_eq!(store.load()[0].schedules[0].last_run, 1);
    }

    #[test]
    fn bots_schedule_marks_survive_an_older_copy() {
        let bot = |last_run| Bot {
            id: "b".to_owned(),
            schedules: vec![lumen_bots::model::BotSchedule {
                id: "s".to_owned(),
                last_run,
                ..lumen_bots::model::BotSchedule::default()
            }],
            ..Bot::default()
        };
        let mut next = vec![bot(5)];
        keep_run_marks(&[bot(9)], &mut next);
        assert_eq!(next[0].schedules[0].last_run, 9);
        keep_run_marks(&[bot(2)], &mut next);
        assert_eq!(next[0].schedules[0].last_run, 9);
    }

    #[test]
    fn bots_restart_requests_are_seen_once() {
        let dir = TestDir::with_prefix("lumen-bots-host", "restart");
        std::fs::create_dir_all(dir.join("bots")).expect("dir");
        let mut restarts = Restarts::default();
        assert!(restarts.take(&dir).is_empty());
        request_restart(&dir, "b").expect("ask");
        assert!(restarts.take(&dir).contains("b"));
        assert!(restarts.take(&dir).is_empty());
    }
}
