//! The command sandbox setting ([`lumen_common::sandbox`]): how far the shell commands an agent
//! runs are confined. It is stored in its own file, which the provider reads for every command.

use lumen_common::sandbox::{self, Level, Missing, Options, Reach, Standing, Support};
use lumen_i18n::tr_with;

use crate::State;
use crate::settings::{SettingsField, SettingsPane};

impl State {
    /// The stored choice and what this system offers; a scene shows its own.
    fn sandbox_facts(&self) -> (Options, Support) {
        self.transcript
            .chat_extras
            .sandbox_pin
            .clone()
            .unwrap_or_else(|| {
                (
                    sandbox::load_options(&self.host.data_dir),
                    sandbox::support(),
                )
            })
    }

    /// Whether running unasked inside the sandbox can be offered on this system.
    #[must_use]
    pub fn command_sandbox_offers_leave(&self) -> bool {
        self.sandbox_facts().1.guards_later_run()
    }

    /// Whether a host list applies to the level in force.
    #[must_use]
    pub fn command_sandbox_takes_hosts(&self) -> bool {
        let (options, support) = self.sandbox_facts();
        options.level == Level::Offline && support.lists_hosts()
    }

    /// The level in force and whether commands run unasked inside it.
    #[must_use]
    pub fn command_sandbox_choice(&self) -> (Level, bool) {
        let options = self.sandbox_facts().0;
        (options.level, options.ask_only_to_leave)
    }

    /// Choose how far agent commands are confined, and whether only leaving that asks, from
    /// the next command on.
    pub fn set_command_sandbox_choice(&mut self, choice: (Level, bool)) {
        let (level, ask_only_to_leave) = choice;
        self.save_sandbox(&Options {
            level,
            ask_only_to_leave,
            ..self.sandbox_facts().0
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
        if let Some((shown, _)) = &mut self.transcript.chat_extras.sandbox_pin {
            shown.clone_from(options);
            return;
        }
        if let Err(err) = sandbox::save_options(&self.host.data_dir, options) {
            self.status = crate::StatusMessage::error(err);
        }
    }

    /// Show the stored host list in its settings field.
    pub(crate) fn prefill_sandbox_hosts(&mut self) {
        let hosts = self.sandbox_facts().0.allowed_hosts.join(", ");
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
                    ..self.sandbox_facts().0
                });
                self.prefill_sandbox_hosts();
                self.settings_blur();
            }
            Err(entry) => {
                self.status = crate::StatusMessage::error(tr_with(
                    "chat_agents.sandbox.hosts_invalid",
                    &[("entry", &entry)],
                ));
            }
        }
    }

    /// What the chosen level comes to on this system.
    #[must_use]
    pub fn command_sandbox_standing(&self) -> Standing {
        let (options, support) = self.sandbox_facts();
        Standing::of(&options, support)
    }

    /// Scenes say the same of the command sandbox on every machine.
    pub(crate) fn pin_sandbox_for_scene(&mut self) {
        self.transcript.chat_extras.sandbox_pin = Some((Options::default(), Support::Seatbelt));
    }

    /// Show the settings of the command sandbox at `level` on a system that offers `support`.
    pub(crate) fn scene_settings_sandbox(
        &mut self,
        support: Support,
        level: Level,
        ask_only_to_leave: bool,
        hosts: &str,
    ) {
        let options = Options {
            level,
            ask_only_to_leave,
            allowed_hosts: sandbox::parse_hosts(hosts).unwrap_or_default(),
        };
        self.transcript.chat_extras.sandbox_pin = Some((options, support));
        self.show_settings_anchor(SettingsPane::Agent, "command-sandbox");
        self.settings_set_text(SettingsField::SandboxHosts, hosts);
    }
}

/// Whether `standing` tells more than how far a command reaches, which its card says anyway: that
/// it will be refused, or why there is no sandbox.
#[must_use]
pub fn sandbox_says_more(standing: Standing) -> bool {
    matches!(standing, Standing::Refused(_) | Standing::Open(Some(_)))
}

/// `standing` in one sentence: the only text that says how far commands are confined, for the
/// settings and the approval card alike.
#[must_use]
pub fn sandbox_sentence(standing: Standing) -> String {
    let (key, by) = match standing {
        Standing::Open(None) => return lumen_i18n::tr("sandbox_state.open"),
        Standing::Open(Some(missing)) => {
            return tr_with("sandbox_state.open_missing", &[("why", &why(missing))]);
        }
        Standing::Refused(missing) => {
            return tr_with("sandbox_state.refused", &[("why", &why(missing))]);
        }
        Standing::Confined { by, reach, unasked } => match (reach, unasked) {
            (Reach::Everything, _) => ("sandbox_state.files", by),
            (Reach::Listed, false) => ("sandbox_state.listed", by),
            (Reach::Listed, true) => ("sandbox_state.unasked_listed", by),
            (Reach::Nothing, false) => ("sandbox_state.closed", by),
            (Reach::Nothing, true) => ("sandbox_state.unasked_closed", by),
        },
    };
    tr_with(key, &[("by", &by)])
}

/// Why there is no sandbox, and what would help.
fn why(missing: Missing) -> String {
    let path = sandbox::WINDOWS_HELPER;
    match missing {
        Missing::NoBubblewrap => lumen_i18n::tr("sandbox_state.why_no_bubblewrap"),
        Missing::AppArmor => tr_with(
            "sandbox_state.why_apparmor",
            &[("fix", &sandbox::APPARMOR_FIX)],
        ),
        Missing::NoNamespaces => lumen_i18n::tr("sandbox_state.why_no_namespaces"),
        Missing::NoSeatbelt => lumen_i18n::tr("sandbox_state.why_no_seatbelt"),
        Missing::NoHelper => tr_with("sandbox_state.why_no_helper", &[("path", &path)]),
        Missing::BadHelper(_) => tr_with("sandbox_state.why_bad_helper", &[("path", &path)]),
        Missing::NoMechanism => lumen_i18n::tr("sandbox_state.why_no_mechanism"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::fresh_state;

    /// Nothing but a real sandbox is called one.
    #[test]
    fn only_a_confined_command_is_called_sandboxed() {
        let missing = [
            Missing::NoBubblewrap,
            Missing::AppArmor,
            Missing::NoNamespaces,
            Missing::NoSeatbelt,
            Missing::NoHelper,
            Missing::BadHelper("changed"),
            Missing::NoMechanism,
        ];
        let open = missing.map(|why| Standing::Open(Some(why)));
        let refused = missing.map(Standing::Refused);
        for standing in open
            .into_iter()
            .chain(refused)
            .chain([Standing::Open(None)])
        {
            let said = sandbox_sentence(standing);
            assert!(!said.contains("Sandboxed by"), "{said}");
            assert!(
                said.starts_with("Not sandboxed") || said.starts_with("Commands are refused"),
                "{said}"
            );
            assert!(!said.contains('{'), "{said}");
        }
        for (reach, network) in [
            (Reach::Nothing, "no network"),
            (Reach::Listed, "only the allowed hosts"),
            (Reach::Everything, "can use the network"),
        ] {
            let said = sandbox_sentence(Standing::Confined {
                by: "bubblewrap",
                reach,
                unasked: false,
            });
            assert!(
                said.starts_with("Sandboxed by bubblewrap") && said.contains(network),
                "{said}"
            );
        }
    }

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
        assert_eq!(state.command_sandbox_choice().0, Level::Off);
    }
}
