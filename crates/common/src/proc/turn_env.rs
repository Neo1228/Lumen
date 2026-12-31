//! Variables the host adds to everything one agent turn starts: its command shell, the agent
//! CLIs and the MCP servers. They travel with the turn's thread; [`carried`] takes them to a
//! thread the turn starts.

use std::cell::RefCell;
use std::process::Command;
use std::sync::Arc;

/// The variables of a turn. `Debug` shows their names only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TurnEnv {
    vars: Arc<[(String, String)]>,
    /// Names whose value is not to appear in anything kept.
    secret: Arc<[String]>,
}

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

    /// Tells two environments apart without showing a value.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        crate::hash::sha256_hex(format!("{:?}", self.vars).as_bytes())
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

/// `work`, to be run on another thread as part of this turn.
pub fn carried<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let env = current();
    move || env.scope(work)
}

#[cfg(test)]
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
}
