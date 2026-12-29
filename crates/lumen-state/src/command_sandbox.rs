//! The command sandbox setting ([`lumen_common::sandbox`]): how far the shell commands an agent
//! runs are confined. It is stored in its own file, which the provider reads for every command.

use lumen_common::sandbox::{self, Level, Support};

use crate::State;

impl State {
    /// The level in force.
    #[must_use]
    pub fn command_sandbox_level(&self) -> Level {
        sandbox::load_level(&self.host.data_dir)
    }

    /// Choose how far agent commands are confined, from the next command on.
    pub fn set_command_sandbox_level(&mut self, level: Level) {
        if let Err(err) = sandbox::save_level(&self.host.data_dir, level) {
            self.status = crate::StatusMessage::error(err);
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
            Level::Offline => "chat_agents.sandbox.offline_desc",
        }
    }
}
