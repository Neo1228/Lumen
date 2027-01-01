//! The command sandbox setting ([`lumen_common::sandbox`]): how far the shell commands an agent
//! runs are confined. It is stored in its own file, which the provider reads for every command.

use lumen_common::sandbox::{self, Level, Options, Support};

use crate::State;
use crate::settings::SettingsField;

impl State {
    /// The level in force.
    #[must_use]
    pub fn command_sandbox_level(&self) -> Level {
        sandbox::load_level(&self.host.data_dir)
    }

    /// Whether running unasked inside the sandbox can be offered on this system.
    #[must_use]
    pub fn command_sandbox_offers_leave(&self) -> bool {
        sandbox::enforces_ask_to_leave()
    }

    /// Whether a host list applies to the level in force.
    #[must_use]
    pub fn command_sandbox_takes_hosts(&self) -> bool {
        self.command_sandbox_level() == Level::Offline && sandbox::enforces_host_list()
    }

    /// The level in force and whether commands run unasked inside it.
    #[must_use]
    pub fn command_sandbox_choice(&self) -> (Level, bool) {
        let options = sandbox::load_options(&self.host.data_dir);
        (options.level, options.ask_only_to_leave)
    }

    /// Choose how far agent commands are confined, and whether only leaving that asks, from
    /// the next command on.
    pub fn set_command_sandbox_choice(&mut self, choice: (Level, bool)) {
        let (level, ask_only_to_leave) = choice;
        self.save_sandbox(&Options {
            level,
            ask_only_to_leave,
            ..sandbox::load_options(&self.host.data_dir)
        });
    }

    /// Confine agent commands on a new install, where the sandbox can enforce all it promises.
    /// A choice that is already stored stays, and so does every install from before.
    pub(crate) fn sandbox_new_install(&mut self) {
        if sandbox::enforces_ask_to_leave() && !sandbox::has_choice(&self.host.data_dir) {
            self.save_sandbox(&Options {
                level: Level::Workspace,
                ..Options::default()
            });
        }
    }

    fn save_sandbox(&mut self, options: &Options) {
        if let Err(err) = sandbox::save_options(&self.host.data_dir, options) {
            self.status = crate::StatusMessage::error(err);
        }
    }

    /// Show the stored host list in its settings field.
    pub(crate) fn prefill_sandbox_hosts(&mut self) {
        let hosts = sandbox::load_options(&self.host.data_dir)
            .allowed_hosts
            .join(", ");
        self.settings_set_text(SettingsField::SandboxHosts, &hosts);
    }

    /// Store the host list typed in its settings field. An entry that is no host keeps the
    /// stored list and is named.
    pub fn save_sandbox_hosts(&mut self) {
        let text = self.app.settings_ui.text(SettingsField::SandboxHosts);
        match sandbox::parse_hosts(text) {
            Ok(allowed_hosts) => {
                self.save_sandbox(&Options {
                    allowed_hosts,
                    ..sandbox::load_options(&self.host.data_dir)
                });
                self.prefill_sandbox_hosts();
                self.settings_blur();
            }
            Err(entry) => {
                self.status = crate::StatusMessage::error(lumen_i18n::tr_with(
                    "chat_agents.sandbox.hosts_invalid",
                    &[("entry", &entry)],
                ));
            }
        }
    }

    /// The text key that explains the level in force, or says that this system cannot enforce
    /// it.
    #[must_use]
    pub fn command_sandbox_explanation(&self) -> &'static str {
        match self.command_sandbox_level() {
            Level::Off => "chat_agents.sandbox.off_desc",
            _ if sandbox::support() == Support::Unavailable(sandbox::APPARMOR_BLOCKS_BWRAP) => {
                "platform_cli.sandbox_apparmor_desc"
            }
            _ if matches!(sandbox::support(), Support::Unavailable(_)) => {
                "chat_agents.sandbox.unavailable_desc"
            }
            Level::Workspace => "chat_agents.sandbox.workspace_desc",
            Level::Offline
                if self.command_sandbox_choice().1 && self.command_sandbox_offers_leave() =>
            {
                "chat_agents.sandbox.leave_desc"
            }
            Level::Offline => "chat_agents.sandbox.offline_desc",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::fresh_state;

    #[test]
    fn a_new_install_is_confined_where_that_is_complete_and_a_stored_choice_stays() {
        let (mut state, _dir) = fresh_state("sandbox-new-install");
        assert_eq!(state.command_sandbox_choice(), (Level::Off, false));
        state.sandbox_new_install();
        let expected = if sandbox::enforces_ask_to_leave() {
            Level::Workspace
        } else {
            Level::Off
        };
        // Confining a command is never a reason not to ask about it.
        assert_eq!(state.command_sandbox_choice(), (expected, false));
        state.set_command_sandbox_choice((Level::Off, false));
        state.sandbox_new_install();
        assert_eq!(state.command_sandbox_level(), Level::Off);
    }
}
