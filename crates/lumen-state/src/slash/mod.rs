//! Slash-command table, help text and the command router.

mod actions;
mod config;
mod info;
mod table;
pub(crate) mod words;

use crate::State;

pub(crate) use self::table::SLASH_COMMANDS;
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

    pub(super) fn handle_command_depth(&mut self, raw: &str, depth: usize) {
        let raw = raw.trim();
        if depth < MAX_ALIAS_DEPTH
            && raw.starts_with('/')
            && let Some(mapped) = lumen_workspace::plugins::resolve_alias(&self.plugins, raw)
            && mapped.trim() != raw
        {
            let mapped = mapped.trim();
            let mapped = if mapped.starts_with('/') {
                mapped.to_owned()
            } else {
                format!("/{mapped}")
            };
            self.handle_command_depth(&mapped, depth + 1);
            return;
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
                return;
            }
            if self.try_skill_slash(command, rest) {
                return;
            }
            if let Some(expanded) =
                crate::chat_context::expand_custom_command(&self.cwd, command, rest)
            {
                match expanded {
                    Ok(prompt) => {
                        if self.command_is_disabled(command) {
                            self.push_system(crate::i18n::tr_with(
                                "korean.msg.command_is_disabled_on_the_skills_page_e",
                                &[("command", &command)],
                            ));
                            return;
                        }
                        self.send_prompt_text(&prompt);
                    }
                    Err(message) => self.push_system(message),
                }
                return;
            }
            let other = command.to_ascii_lowercase();
            let hint = match suggest_command(&other) {
                Some(name) => crate::i18n::tr_with("korean.msg.did_you_mean", &[("name", &name)]),
                None => " Try /help.".to_owned(),
            };
            self.push_system(crate::i18n::tr_with(
                "korean.msg.unknown_command",
                &[("other", &other), ("hint", &hint)],
            ));
            return;
        };
        // `/save!` shares `/save`'s handler: the bang is the same as passing `!`.
        let rest = if command.eq_ignore_ascii_case("/save!") {
            "!"
        } else {
            rest
        };
        (entry.run)(self, rest);
    }
}
