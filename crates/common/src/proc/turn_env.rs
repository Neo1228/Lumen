//! Variables the host adds to everything one agent turn starts: its command shell, the agent
//! CLIs and the MCP servers. They travel with the turn's thread; [`carried`] takes them to a
//! thread the turn starts.

use std::cell::RefCell;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, PoisonError};

use super::identity::Group;

/// The variables of a turn. `Debug` shows their names only.
#[derive(Clone, Default)]
pub struct TurnEnv {
    vars: Arc<[(String, String)]>,
    /// Names whose value is not to appear in anything kept.
    secret: Arc<[String]>,
    /// The process groups the turn started, in every clone alike. Unix only: elsewhere there
    /// are none to end.
    groups: Arc<Mutex<Vec<Group>>>,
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
            groups: Arc::default(),
        }
    }

    /// End what the turn started and still runs, for a caller whose turn does not return.
    pub fn end_started(&self) {
        let groups =
            std::mem::take(&mut *self.groups.lock().unwrap_or_else(PoisonError::into_inner));
        let live = super::live_groups();
        for (group, started) in groups {
            if live.as_ref().is_none_or(|live| live.contains(&group)) {
                super::identity::end_tree(group, started.as_ref());
            }
        }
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
/// [`TurnEnv::end_started`] ends it. A turn without variables is not ended from outside.
///
/// # Errors
/// The command cannot be started.
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    let asked = std::time::SystemTime::now();
    let child = command.spawn()?;
    #[cfg(unix)]
    CURRENT.with_borrow(|env| {
        if !env.is_empty() {
            let started = super::identity::started_about(child.id(), asked);
            env.groups
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((child.id(), started));
        }
    });
    Ok(child)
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

    #[cfg(unix)]
    #[test]
    fn what_a_turn_started_can_be_ended_from_outside() {
        let sleep = || {
            let mut command = crate::proc::command("sleep");
            command.arg("600");
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            spawn(&mut command)
        };
        let env = TurnEnv::new(vec![("A".to_owned(), "1".to_owned())], &[]);
        let kept = env.clone();
        let mut ours = env.scope(sleep).unwrap();
        let mut other = sleep().unwrap();
        kept.end_started();
        assert!(!ours.wait().unwrap().success());
        assert!(other.try_wait().unwrap().is_none(), "not of the turn");
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
