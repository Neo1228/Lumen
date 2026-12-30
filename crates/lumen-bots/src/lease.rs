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

use crate::model::Bot;

/// The lock the running process holds, inside the data directory.
pub const LOCK_FILE: &str = "background.lock";
/// Bots whose hosts must restart, written by a process that does not run them.
const RESTART_FILE: &str = "bots/restart.json";

/// This process's claim on the data directory's background services.
pub struct ServiceLease {
    path: PathBuf,
    /// The interactive app or the daemon: it may run the services.
    wanted: bool,
    held: Option<File>,
    /// Another process held the lock at the last try.
    elsewhere: bool,
}

impl ServiceLease {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(LOCK_FILE),
            wanted: false,
            held: None,
            elsewhere: false,
        }
    }

    /// Say whether this process may run the services. Giving up releases the lock.
    pub fn set_wanted(&mut self, wanted: bool) {
        self.wanted = wanted;
        if !wanted {
            self.held = None;
            self.elsewhere = false;
        }
    }

    /// Take the lock when wanted and free, without waiting. True when it was just taken.
    pub fn acquire(&mut self) -> bool {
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

    pub const fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Another process runs the services.
    pub const fn elsewhere(&self) -> bool {
        self.elsewhere
    }
}

/// Modification time and length: enough to notice that another process rewrote a file.
pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Keep the newer "already ran" marks when the list is re-read, so a process that saved from an
/// older copy cannot make a schedule fire a second time.
pub fn keep_run_marks(previous: &[Bot], next: &mut [Bot]) {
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
pub fn request_restart(data_dir: &Path, bot_id: &str) -> std::io::Result<()> {
    let mut asked = read_restarts(data_dir);
    let next = asked.get(bot_id).copied().unwrap_or_default() + 1;
    asked.insert(bot_id.to_owned(), next);
    let text = serde_json::to_string(&asked).map_err(std::io::Error::other)?;
    lumen_core::fsutil::write_private(&data_dir.join(RESTART_FILE), text)
}

/// Restart requests this process has already seen.
#[derive(Default)]
pub struct Restarts {
    seen: HashMap<String, u64>,
    stamp: Stamp,
}

impl Restarts {
    /// Bots asked to restart since the last call.
    pub fn take(&mut self, data_dir: &Path) -> HashSet<String> {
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
    use lumen_common::testutil::TestDir;

    use super::*;
    use crate::model::Bot;

    #[test]
    fn bots_schedule_marks_survive_an_older_copy() {
        let bot = |last_run| Bot {
            id: "b".to_owned(),
            schedules: vec![crate::model::BotSchedule {
                id: "s".to_owned(),
                last_run,
                ..crate::model::BotSchedule::default()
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
