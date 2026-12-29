//! The login shell's environment arrives after the window opened (a Dock or launcher start, see
//! `lumen_common::proc::login_env`). What the window read from the process environment before
//! then (provider keys, CLI logins) is read again once it is there. Background jobs need nothing:
//! they wait for the answer before reading a variable or starting a program.

use crate::State;
use crate::status::StatusMessage;
use lumen_core::proc::login_env;

impl State {
    /// Look for keys and logins again when the login shell's answer arrived since the last look.
    pub(crate) fn login_env_tick(&mut self) -> bool {
        let generation = login_env::generation();
        if generation == self.login_env_seen {
            return false;
        }
        self.login_env_seen = generation;
        self.apply_login_env(login_env::shell_timed_out());
        true
    }

    fn apply_login_env(&mut self, timed_out: bool) {
        if !self.connections_are_fixed() {
            self.accounts_rediscover();
            self.connections_probe();
        }
        if timed_out {
            self.status = StatusMessage::error(crate::i18n::tr("perf.login_env.timed_out"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::State;
    use lumen_core::testutil::TestDir;

    #[test]
    fn a_shell_that_never_answers_is_reported_once() {
        let dir = TestDir::with_prefix("lumen-login-env", "timeout");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(!state.login_env_tick(), "nothing arrived");
        state.apply_login_env(true);
        assert_eq!(
            state.status.text(),
            crate::i18n::tr("perf.login_env.timed_out")
        );
    }

    #[test]
    fn the_window_looks_again_once_per_answer() {
        let dir = TestDir::with_prefix("lumen-login-env", "rediscover");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        // As if an answer arrived after the window read the environment.
        state.login_env_seen = state.login_env_seen.wrapping_sub(1);
        assert!(state.login_env_tick());
        assert!(!state.login_env_tick(), "one look per answer");
        assert_eq!(
            state.login_env_seen,
            lumen_core::proc::login_env::generation()
        );
    }
}
