//! Variables the host adds to everything one agent turn starts: its command shell, the agent
//! CLIs and the MCP servers. They travel with the turn's thread; [`carried`] takes them to a
//! thread the turn starts.

use std::cell::RefCell;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// What ends a process a turn started: on Unix its group's number, with the proof that the
/// number still is its own; on Windows the job it runs in, which ends it when dropped.
#[cfg(unix)]
type Held = (u32, super::identity::Began);
#[cfg(windows)]
type Held = super::Containment;
#[cfg(not(any(unix, windows)))]
type Held = ();

/// The processes a turn started and has not seen end, each under a number of its own.
type Started = Arc<Mutex<Vec<(u64, Held)>>>;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The variables of a turn. `Debug` shows their names only.
#[derive(Clone, Default)]
pub struct TurnEnv {
    vars: Arc<[(String, String)]>,
    /// Names whose value is not to appear in anything kept.
    secret: Arc<[String]>,
    /// What the turn started and is still listed, in every clone alike.
    started: Started,
}

/// Keeps a process of a turn on the turn's list. Drop it once the process is ended and reaped:
/// from then on its number may be another process's. On Windows that also ends what the
/// process left running.
#[derive(Debug, Default)]
#[must_use = "dropping it takes the process off the list of what its turn can end"]
pub struct Listed(Option<(Started, u64)>);

impl Drop for Listed {
    fn drop(&mut self) {
        if let Some((started, mine)) = self.0.take() {
            // Taken out under the lock, dropped after it: ending a job takes a moment.
            let mut list = started.lock().unwrap_or_else(PoisonError::into_inner);
            let gone = list
                .iter()
                .position(|(id, _)| *id == mine)
                .map(|at| list.swap_remove(at));
            drop(list);
            drop(gone);
        }
    }
}

/// By what a process sees; what was started says nothing about it.
impl PartialEq for TurnEnv {
    fn eq(&self, other: &Self) -> bool {
        self.vars == other.vars && self.secret == other.secret
    }
}

impl Eq for TurnEnv {}

impl std::fmt::Debug for TurnEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.vars.iter().map(|(name, _)| name))
            .finish()
    }
}

thread_local! {
    static CURRENT: RefCell<TurnEnv> = RefCell::new(TurnEnv::default());
}

struct Restore(TurnEnv);

impl Drop for Restore {
    fn drop(&mut self) {
        CURRENT.set(std::mem::take(&mut self.0));
    }
}

impl TurnEnv {
    #[must_use]
    pub fn new(vars: Vec<(String, String)>, secret: &[&str]) -> Self {
        Self {
            vars: vars.into(),
            secret: secret.iter().map(|&name| name.to_owned()).collect(),
            started: Arc::default(),
        }
    }

    /// End at once what the turn started and has not seen end, for a caller whose turn does
    /// not return. On Unix only a process that is proved to still be the one that was started:
    /// a number whose process is gone, or started at another time, gets no signal.
    pub fn end_started(&self) {
        #[cfg(unix)]
        {
            let held: Vec<Held> = self.list().iter().map(|(_, held)| held.clone()).collect();
            super::identity::kill_proved(&held);
        }
        // Closing a job ends every process in it.
        #[cfg(not(unix))]
        {
            let jobs = std::mem::take(&mut *self.list());
            drop(jobs);
        }
    }

    fn list(&self) -> std::sync::MutexGuard<'_, Vec<(u64, Held)>> {
        self.started.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many processes are listed.
    #[cfg(test)]
    fn listed(&self) -> usize {
        self.list().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    pub fn vars(&self) -> impl Iterator<Item = (&str, &str)> {
        self.vars
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// `text` without the values of the secret variables.
    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        self.vars()
            .filter(|(name, value)| {
                !value.is_empty() && self.secret.iter().any(|secret| secret == name)
            })
            .fold(text.to_owned(), |text, (name, value)| {
                text.replace(value, &format!("[{name}]"))
            })
    }

    /// Run `work` with these variables added to what it starts. With none, what the caller
    /// set stays: a turn within a turn belongs to the same agent.
    pub fn scope<T>(&self, work: impl FnOnce() -> T) -> T {
        if self.is_empty() {
            return work();
        }
        let _restore = Restore(CURRENT.replace(self.clone()));
        work()
    }
}

/// The variables of the turn running on this thread.
#[must_use]
pub fn current() -> TurnEnv {
    CURRENT.with_borrow(Clone::clone)
}

/// Add the turn's variables to `command`, after anything that removes variables from it.
pub fn apply(command: &mut Command) {
    CURRENT.with_borrow(|env| {
        for (name, value) in env.vars() {
            command.env(name, value);
        }
    });
}

/// Start `command`, which leads a process group of its own, as part of the turn on this thread:
/// [`TurnEnv::end_started`] ends it for as long as the returned [`Listed`] lives. A turn
/// without variables is not ended from outside, and its processes are started as they are.
///
/// On Windows a listed process runs in a job, so that it also ends with this process, and out
/// of reach of the console's Ctrl+C, which would end it beside this process.
///
/// # Errors
/// The command cannot be started.
pub fn spawn(command: &mut Command) -> std::io::Result<(Child, Listed)> {
    let list = CURRENT.with_borrow(|env| (!env.is_empty()).then(|| Arc::clone(&env.started)));
    if list.is_some() {
        super::keep_from_console_interrupt(command);
    }
    #[cfg(unix)]
    let asked = std::time::SystemTime::now();
    let child = command.spawn()?;
    let Some(list) = list else {
        return Ok((child, Listed::default()));
    };
    #[cfg(unix)]
    let held = super::identity::began(child.id(), asked).map(|began| (child.id(), began));
    #[cfg(windows)]
    let held = super::contain(&child);
    #[cfg(not(any(unix, windows)))]
    let held: Option<Held> = None;
    let Some(held) = held else {
        return Ok((child, Listed::default()));
    };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    list.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((id, held));
    Ok((child, Listed(Some((list, id)))))
}

/// `work`, to be run on another thread as part of this turn.
pub fn carried<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let env = current();
    move || env.scope(work)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap is a failed test")]
mod tests {
    use super::*;

    fn set(command: &Command) -> Vec<(String, String)> {
        command
            .get_envs()
            .filter_map(|(name, value)| {
                Some((name.to_str()?.to_owned(), value?.to_str()?.to_owned()))
            })
            .collect()
    }

    #[test]
    fn a_turns_variables_reach_its_commands_and_threads_only() {
        let env = TurnEnv::new(
            vec![("A_PROOF".to_owned(), "s3cret".to_owned())],
            &["A_PROOF"],
        );
        let added = || {
            let mut command = crate::proc::command("true");
            command.env_clear();
            apply(&mut command);
            set(&command)
        };
        env.scope(|| {
            assert_eq!(added().len(), 1);
            TurnEnv::default().scope(|| assert_eq!(added().len(), 1));
            let work = carried(added);
            let there = std::thread::spawn(work).join().ok();
            assert_eq!(there.map(|vars| vars.len()), Some(1));
        });
        assert!(added().is_empty());
        assert_eq!(env.redact("key s3cret."), "key [A_PROOF].");
        assert!(!format!("{env:?}").contains("s3cret"));
    }

    fn turn() -> TurnEnv {
        TurnEnv::new(vec![("A".to_owned(), "1".to_owned())], &[])
    }

    #[cfg(unix)]
    #[test]
    fn what_a_turn_started_can_be_ended_from_outside() {
        let sleep = || {
            let mut command = crate::proc::command("sleep");
            command.arg("600");
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            spawn(&mut command)
        };
        let env = turn();
        let kept = env.clone();
        let (mut ours, listed) = env.scope(sleep).unwrap();
        let (mut other, _unlisted) = sleep().unwrap();
        assert_eq!(kept.listed(), 1);
        kept.end_started();
        assert!(!ours.wait().unwrap().success());
        assert!(other.try_wait().unwrap().is_none(), "not of the turn");
        other.kill().unwrap();
        other.wait().unwrap();
        drop(listed);
        assert_eq!(kept.listed(), 0, "a reaped command is forgotten");
    }

    #[cfg(unix)]
    #[test]
    fn a_number_whose_process_is_gone_gets_no_signal() {
        use crate::testutil::{TestDir, is_pid_alive, wait_for};

        let dir = TestDir::with_prefix("lumen-turn", "leaderless");
        // The leader leaves at once; a member of its group stays.
        let mut command = crate::proc::command("/bin/sh");
        command
            .args([
                "-c",
                "sleep 600 & echo $! > member.new; mv member.new member",
            ])
            .current_dir(&*dir);
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let env = turn();
        let kept = env.clone();
        let (mut leader, _listed) = env.scope(|| spawn(&mut command)).unwrap();
        let group = leader.id();
        // Reaped: from here on its number may be anybody's, and so may its group's.
        leader.wait().unwrap();
        let member = || -> Option<u32> {
            let text = std::fs::read_to_string(dir.join("member")).ok()?;
            text.trim().parse().ok()
        };
        wait_for("the member", || member().is_some());
        let member = member().unwrap();
        kept.end_started();
        assert!(
            is_pid_alive(member),
            "a group without its leader is not proved"
        );
        crate::proc::kill_groups(&[i32::try_from(group).unwrap()]);
        wait_for("the member to be gone", || !is_pid_alive(member));
    }

    /// The Windows runner shows this: a listed process is in a job, and closing the job ends
    /// it. Unix proves the same with process groups above.
    #[cfg(windows)]
    #[test]
    fn what_a_turn_started_ends_with_its_job() {
        use crate::testutil::wait_for;

        let ping = || {
            let mut command = crate::proc::command("ping");
            command
                .args(["-n", "600", "127.0.0.1"])
                .stdout(std::process::Stdio::null());
            spawn(&mut command)
        };
        let env = turn();
        let kept = env.clone();
        let (mut ours, _listed) = env.scope(ping).unwrap();
        let (mut other, _unlisted) = ping().unwrap();
        assert_eq!(kept.listed(), 1, "the system refused the job");
        kept.end_started();
        wait_for("the process in the job to end", || {
            ours.try_wait().unwrap().is_some()
        });
        assert!(other.try_wait().unwrap().is_none(), "not of the turn");
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
