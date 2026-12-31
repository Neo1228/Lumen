//! Slash-command table, help text and the command router.

mod actions;
mod config;
mod info;
mod plugin;
mod table;
pub(crate) mod words;

use crate::State;

pub(crate) use self::table::SLASH_COMMANDS;

/// Whether `name` (with its slash) is a built-in command.
pub(crate) fn is_built_in(name: &str) -> bool {
    SLASH_COMMANDS
        .iter()
        .any(|command| command.names.contains(&name))
}
#[cfg(test)]
pub(super) use self::table::help_text;
use self::table::parse_toggle;
pub(super) use self::table::suggest_command;

/// Plugin aliases may expand into other aliases; stop runaway chains here.
const MAX_ALIAS_DEPTH: usize = 8;

impl State {
    pub fn handle_command(&mut self, raw: &str) {
        self.handle_command_depth(raw, 0);
    }

    /// Run a command line. False when nothing took the text (unknown command, or a prompt that
    /// was refused), so the composer must keep it.
    pub(crate) fn handle_command_depth(&mut self, raw: &str, depth: usize) -> bool {
        let raw = raw.trim();
        if depth < MAX_ALIAS_DEPTH
            && raw.starts_with('/')
            && let Some(mapped) = lumen_workspace::plugins::resolve_alias(&self.ext.plugins, raw)
            && mapped.trim() != raw
        {
            let mapped = mapped.trim();
            let mapped = if mapped.starts_with('/') {
                mapped.to_owned()
            } else {
                format!("/{mapped}")
            };
            return self.handle_command_depth(&mapped, depth + 1);
        }
        let (command, rest) = match raw.split_once(char::is_whitespace) {
            Some((command, rest)) => (command, rest.trim()),
            None => (raw, ""),
        };
        let Some(entry) = SLASH_COMMANDS.iter().find(|entry| {
            entry
                .names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(command))
        }) else {
            if self.try_mcp_slash(command, rest) {
                return true;
            }
            if let Some(sent) = self.try_skill_slash(command, rest) {
                return sent;
            }
            // Commands the agent runs itself go to it as typed.
            if self.agent_runs_command(command) {
                if let Some(refusal) = self.command_refusal(command) {
                    self.push_system(refusal);
                    return false;
                }
                return self.send_prompt_text(raw);
            }
            if let Some(expanded) =
                crate::chat_context::expand_custom_command(&self.ws.cwd, command, rest)
            {
                match expanded {
                    Ok(prompt) => {
                        if let Some(refusal) = self.command_refusal(command) {
                            self.push_system(refusal);
                            return false;
                        }
                        return self.send_prompt_text(&prompt);
                    }
                    Err(message) => self.push_system(message),
                }
                return false;
            }
            let other = command.to_ascii_lowercase();
            if self.forwards_unknown_command(&other) {
                return self.send_prompt_text(raw);
            }
            let hint = match suggest_command(&other) {
                Some(name) => lumen_i18n::tr_with("korean.msg.did_you_mean", &[("name", &name)]),
                None => lumen_i18n::tr("fixup.depth.slash.try_help"),
            };
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.unknown_command",
                &[("other", &other), ("hint", &hint)],
            ));
            return false;
        };
        // `/save!` shares `/save`'s handler: the bang is the same as passing `!`.
        let rest = if command.eq_ignore_ascii_case("/save!") {
            "!"
        } else {
            rest
        };
        (entry.run)(self, rest);
        if command.eq_ignore_ascii_case("/checkpoint") {
            self.push_system(lumen_i18n::tr("fixup.depth.note.checkpoint_alias"));
        }
        true
    }
}

impl State {
    /// Whether the chat's model is an agent with its own slash commands.
    fn agent_backend(&self) -> bool {
        lumen_provider::provider_traits(&self.models.provider).external_agent
    }

    /// Send `/command rest` to an agent that runs it itself. False when it does not.
    pub(crate) fn forward_native_command(&mut self, command: &str, rest: &str) -> bool {
        if !self.agent_runs_command(command) {
            return false;
        }
        if let Some(refusal) = self.command_refusal(command) {
            self.push_system(refusal);
        } else {
            self.send_prompt_text(format!("{command} {rest}").trim_end());
        }
        true
    }

    /// Whether the agent is known to run `command` (with its slash).
    fn agent_runs_command(&self, command: &str) -> bool {
        if !self.agent_backend() {
            return false;
        }
        let name = command.trim_start_matches('/');
        if lumen_provider::agent_commands(&self.models.provider)
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(name))
        {
            return true;
        }
        // Claude Code reads the workspace's command files itself.
        lumen_provider::provider_traits(&self.models.provider).reads_project_commands
            && crate::chat_context::load_custom_commands(&self.ws.cwd)
                .iter()
                .any(|known| known.name.eq_ignore_ascii_case(name))
    }

    /// An unknown command goes to the agent too, unless the agent listed its commands and this
    /// looks like a mistyped one of Lumen's.
    fn forwards_unknown_command(&self, command: &str) -> bool {
        self.agent_backend()
            && crate::slash_popup::is_command_name(command)
            && (lumen_provider::agent_commands(&self.models.provider).is_empty()
                || suggest_command(command).is_none())
    }
}
