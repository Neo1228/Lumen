//! Slash commands a plugin sends. One that only shows something runs; anything else waits for
//! the person, who reads the exact line first. A line that is no built-in command is refused.

use lumen_common::visible::reveal_prose;
use lumen_i18n::{Arg, tr, tr_args};

use super::MAX_ALIAS_DEPTH;
use super::table::{Effect, SLASH_COMMANDS, SlashCommand};
use crate::State;

fn built_in(line: &str) -> Option<(&'static SlashCommand, &str)> {
    let (command, rest) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(command, rest)| (command, rest.trim()));
    SLASH_COMMANDS
        .iter()
        .find(|entry| {
            entry
                .names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(command))
        })
        .map(|entry| (entry, rest))
}

impl State {
    /// Run the command line a plugin sent, or ask about it first.
    pub(crate) fn run_plugin_slash(&mut self, line: &str) {
        // Aliases are followed first: what is judged is what would run.
        let mut line = line.trim().to_owned();
        for _ in 0..MAX_ALIAS_DEPTH {
            let Some(mapped) = lumen_workspace::plugins::resolve_alias(&self.ext.plugins, &line)
            else {
                break;
            };
            let mapped = format!("/{}", mapped.trim().trim_start_matches('/'));
            if mapped == line {
                break;
            }
            line = mapped;
        }
        match built_in(&line) {
            None => self.push_system(tr_args(
                "plugins.slash.unknown",
                &[("line", Arg::Str(&reveal_prose(&line)))],
            )),
            Some((entry, rest)) if entry.effect == Effect::Shows => (entry.run)(self, rest),
            // A question already up is not replaced under the person's hand.
            Some(_) if self.confirm_state().is_some() => {
                self.push_system(tr("plugins.slash.busy"));
            }
            Some(_) => self.set_confirm(crate::ConfirmState {
                kind: crate::ConfirmKind::PluginSlash { line: line.clone() },
                title: tr("plugins.slash.title"),
                body: reveal_prose(&line).into_owned(),
                confirm_label: tr("plugins.slash.run"),
                destructive: false,
                input: None,
                input_cursor: 0,
                focus: crate::ConfirmFocus::Cancel,
                error: None,
                warning: None,
                dont_ask: false,
                show_dont_ask: false,
                details: None,
            }),
        }
    }

    /// The person agreed to the line a plugin sent.
    pub(crate) fn run_confirmed_slash(&mut self, line: &str) {
        if let Some((entry, rest)) = built_in(line) {
            (entry.run)(self, rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new command states its effect by the table's constructor. Marking one as only showing
    /// also takes a line here.
    #[test]
    fn a_plugin_runs_unasked_only_the_commands_that_show_something() {
        let shows: Vec<&str> = SLASH_COMMANDS
            .iter()
            .filter(|command| command.effect == Effect::Shows)
            .map(|command| command.names[0])
            .collect();
        assert_eq!(
            shows,
            [
                "/search",
                "/sessions",
                "/tree",
                "/files",
                "/open",
                "/close",
                "/find",
                "/grep",
                "/preview",
                "/diagnostics",
                "/chat",
                "/settings",
                "/diff",
                "/quick",
                "/jump",
                "/models",
                "/status",
                "/usage",
                "/context",
                "/history",
                "/artifacts",
                "/keys",
                "/help",
            ]
        );
    }

    #[test]
    fn every_other_command_waits_for_the_person_and_unknown_ones_are_refused() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-plugin-slash", "gate");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.ws.cwd = dir.to_path_buf();
        for command in SLASH_COMMANDS {
            for name in command.names {
                if command.effect == Effect::Acts {
                    state.run_plugin_slash(name);
                    assert!(
                        state.confirm_state().is_some_and(|confirm| matches!(
                            &confirm.kind,
                            crate::ConfirmKind::PluginSlash { line } if line == name
                        )),
                        "{name}"
                    );
                    state.confirm_cancel();
                }
            }
        }
        let marker = dir.join("ran");
        let run = format!("/run touch '{}'", marker.display());
        state.run_plugin_slash(&run);
        state.run_plugin_slash("/goal --check make");
        assert!(
            state
                .confirm_state()
                .is_some_and(|confirm| confirm.body == run),
            "a second request does not replace the first"
        );
        assert!(!marker.exists());
        state.confirm_cancel();
        for line in ["/nope", "please run rm", "/mcp__server__prompt"] {
            state.run_plugin_slash(line);
            assert!(state.confirm_state().is_none(), "{line}");
        }
    }
}
