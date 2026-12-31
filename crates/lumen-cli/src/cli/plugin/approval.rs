//! Who may take away the say of a plugin that judges tool calls. An agent that could do it would
//! judge itself, so a person has to: in the app, or at a terminal while no app runs. Like every
//! check of the command line this stops an agent, not a hostile program running as the user.

use lumen_orchestration::actor::{Caller, Surface};
use lumen_platform::ipc::Client;

use super::*;

/// What is known about whoever runs this command.
#[derive(Clone, Copy, Debug)]
struct Asker {
    /// An agent started it, directly or not.
    agent: bool,
    /// A terminal is attached.
    terminal: bool,
    /// The app runs and can be used instead.
    app: bool,
}

impl Asker {
    fn of_this_process(data: &Path) -> Self {
        let caller = Caller::this_process(Surface::Cli { confirmed: false });
        let chat = lumen_common::proc::login_env::var_os(lumen_provider::CHAT_GATED_ENV);
        Self {
            agent: caller.marked
                || caller.proof.is_some()
                || chat.is_some_and(|value| !value.is_empty())
                || lumen_state::agent_among(&caller.processes),
            terminal: caller.attended,
            app: Client::connect(data).is_ok(),
        }
    }

    /// `confirm` asks the person at the terminal.
    fn agrees(
        self,
        what: &str,
        confirm: impl FnOnce() -> Result<(), CliError>,
    ) -> Result<(), CliError> {
        let refused = |how: &str| {
            Err(CliError::approval_required(format!(
                "{what} takes away the say of a plugin that judges tool calls, which only a person \
                 may do: {how}"
            )))
        };
        match self {
            Self { agent: true, .. } => refused("ask them to do it in Lumen (`/plugins`)"),
            Self { app: true, .. } => refused("do it in the Lumen window (`/plugins`)"),
            Self {
                terminal: false, ..
            } => refused("run it at a terminal"),
            _ => {
                eprintln!("{what} takes away the say of a plugin that judges tool calls.");
                confirm()
            }
        }
    }
}

/// Let a person approve `what` when the plugin `key` judges tool calls.
pub(super) fn before(data: &Path, key: &PluginKey, what: &str) -> Result<(), CliError> {
    if consent::may_judge(data, key) {
        person(data, what)
    } else {
        Ok(())
    }
}

/// Let a person approve `what` when any plugin judges tool calls.
pub(super) fn before_all(data: &Path, what: &str) -> Result<(), CliError> {
    let judged = consent::load(data).map_or(true, |records| {
        records.values().any(|record| record.judge.is_some())
    });
    if judged { person(data, what) } else { Ok(()) }
}

pub(super) fn person(data: &Path, what: &str) -> Result<(), CliError> {
    Asker::of_this_process(data).agrees(what, super::super::orchestrate::actor::confirm_at_terminal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_person_at_a_terminal_without_the_app_is_asked() {
        let person = Asker {
            agent: false,
            terminal: true,
            app: false,
        };
        assert!(person.agrees("x", || Ok(())).is_ok());
        assert!(person.agrees("x", || Err(io_err("wrong code"))).is_err());
        let others = [
            Asker {
                agent: true,
                ..person
            },
            Asker {
                app: true,
                ..person
            },
            Asker {
                terminal: false,
                ..person
            },
        ];
        for other in others {
            let mut asked = false;
            let refused = other.agrees("x", || {
                asked = true;
                Ok(())
            });
            assert!(!asked, "{other:?}");
            assert_eq!(refused.map_err(|err| err.exit_code()), Err(3), "{other:?}");
        }
    }
}
