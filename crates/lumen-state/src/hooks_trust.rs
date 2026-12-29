//! Workspace hooks run only after the user has read them and said yes (`/hooks trust`).
//!
//! `.lumen/hooks.json` is a file anyone who can write to a repository controls, so it never
//! runs on its own: the trust store (`lumen_workspace::hooks`) keys a grant to the canonical
//! workspace path and the file's hash, and an edited file is pending again. This module is the
//! user-facing half: it shows the commands once per version of the file and applies the answer.

use lumen_workspace::hooks;

use crate::State;
use crate::status::StatusMessage;
use crate::util::truncate_output;

/// Characters of one hook file shown in the confirmation note.
const SHOWN_CHARS: usize = 1500;

impl State {
    /// Tell the user, once per version of the file, that the workspace has hooks waiting for a
    /// decision. Cheap when there is nothing to ask: the hook file is small and read directly.
    pub(crate) fn announce_pending_hooks(&mut self) {
        let Some(pending) = hooks::pending_trust(&self.host.data_dir, &self.ws.cwd) else {
            return;
        };
        if !self.ext.announce_hooks(&pending.fingerprint) {
            return;
        }
        self.push_system(pending_note(&pending));
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.workspace_hooks_need_approval_hooks_trust",
        ));
    }

    /// `/hooks [trust|untrust|status]`.
    pub(crate) fn slash_hooks(&mut self, rest: &str) {
        match rest.trim() {
            "" | "status" => match hooks::pending_trust(&self.host.data_dir, &self.ws.cwd) {
                Some(pending) => self.push_system(pending_note(&pending)),
                None => self.push_system(crate::i18n::tr(
                    "korean.msg.no_workspace_hooks_are_waiting_for_appro",
                )),
            },
            "trust" => match hooks::pending_trust(&self.host.data_dir, &self.ws.cwd) {
                None => self.push_system(crate::i18n::tr(
                    "korean.msg.there_are_no_workspace_hooks_to_trust",
                )),
                Some(pending) => match hooks::trust(&self.host.data_dir, &pending) {
                    Ok(()) => {
                        self.ext.forget_hooks_announcement();
                        self.push_system(crate::i18n::tr_with(
                            "korean.msg.trusted_the_hooks_in_they_run_on_the_eve",
                            &[("a1", &pending.workspace.display())],
                        ));
                    }
                    Err(err) => {
                        self.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.could_not_trust_the_hooks_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                },
            },
            "untrust" => match hooks::untrust(&self.host.data_dir, &self.ws.cwd) {
                Ok(()) => {
                    self.ext.forget_hooks_announcement();
                    self.push_system(crate::i18n::tr(
                        "korean.msg.workspace_hooks_are_no_longer_trusted",
                    ));
                }
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_withdraw_trust_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ))
                }
            },
            _ => self.push_system("Usage: /hooks [status|trust|untrust]"),
        }
    }
}

impl State {
    /// `/mcp status|trust|untrust`: the workspace's `mcp.json` spawns commands, so it starts only
    /// after the user read and approved it (same flow as hooks).
    pub(crate) fn slash_mcp_trust(&mut self, sub: &str) {
        match sub {
            "status" => {
                match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
                    Some(pending) => self.push_system(mcp_note(&pending)),
                    None => self.push_system(crate::i18n::tr(
                        "korean.msg.no_workspace_mcp_servers_are_waiting_for",
                    )),
                }
            }
            "trust" => {
                match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
                    None => self.push_system(crate::i18n::tr(
                        "korean.msg.there_is_no_workspace_mcp_configuration",
                    )),
                    Some(pending) => {
                        match lumen_provider::trust_workspace_mcp_in(&self.host.data_dir, &pending)
                        {
                            Ok(()) => {
                                self.ext.forget_mcp_announcement();
                                self.push_system(crate::i18n::tr_with(
                                    "korean.msg.trusted_the_mcp_servers_in_they_start_wh",
                                    &[("a1", &pending.workspace.display())],
                                ));
                            }
                            Err(err) => {
                                self.status = StatusMessage::error(crate::i18n::tr_args(
                                    "state.msg.could_not_trust_the_mcp_servers_err",
                                    &[(
                                        "err",
                                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                                    )],
                                ));
                            }
                        }
                    }
                }
            }
            "untrust" => {
                match lumen_provider::untrust_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
                    Ok(()) => {
                        self.ext.forget_mcp_announcement();
                        self.push_system(crate::i18n::tr(
                            "korean.msg.workspace_mcp_servers_are_no_longer_trus",
                        ));
                    }
                    Err(err) => {
                        self.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.could_not_withdraw_trust_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            }
            _ => self.push_system("Usage: /mcp [status|trust|untrust]"),
        }
    }

    /// Tell the user, once per version of the file, that `mcp.json` waits for approval.
    pub(crate) fn announce_pending_mcp(&mut self) {
        let Some(pending) = lumen_provider::pending_workspace_mcp(&self.ws.cwd) else {
            return;
        };
        if !self.ext.announce_mcp(&pending.fingerprint) {
            return;
        }
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.workspace_mcp_servers_need_approval_mcp_trust",
        ));
        self.push_system(mcp_note(&pending));
    }
}

fn mcp_note(pending: &lumen_common::trust::Pending) -> String {
    let mut note = if pending.changed {
        crate::i18n::tr("korean.msg.the_mcp_servers_in_this_workspace_change")
    } else {
        crate::i18n::tr("korean.msg.this_workspace_defines_mcp_servers_comma")
    };
    for (path, text) in &pending.files {
        note.push_str(&format!(
            "\n\n{}\n{}",
            path.display(),
            truncate_output(text.trim(), SHOWN_CHARS)
        ));
    }
    note.push_str(&crate::i18n::tr_source(
        "\n\nRun /mcp trust to allow them, or ignore this to keep them off.",
    ));
    note
}

fn pending_note(pending: &lumen_common::trust::Pending) -> String {
    let mut note = if pending.changed {
        crate::i18n::tr("korean.msg.the_hooks_in_this_workspace_changed_sinc")
    } else {
        crate::i18n::tr("korean.msg.this_workspace_defines_hooks_commands_th")
    };
    for (path, text) in &pending.files {
        note.push_str(&format!(
            "\n\n{}\n{}",
            path.display(),
            truncate_output(text.trim(), SHOWN_CHARS)
        ));
        // Listed apart from the file text, which may be cut off above it.
        if let Some(warnings) = review_note(text) {
            note.push_str(&format!("\n\n{warnings}"));
        }
    }
    note.push_str(&crate::i18n::tr_source(
        "\n\nRun /hooks trust to allow them, or ignore this to keep them off.",
    ));
    note
}

/// Event names listed in one review, and the characters shown of each.
const SHOWN_EVENTS: usize = 16;
const SHOWN_EVENT_CHARS: usize = 80;

/// What a trust review must say beside the text of hook file `text`: the gates that opt out of
/// the sandbox, and the events nothing answers to (a misspelt gate never runs).
pub(crate) fn review_note(text: &str) -> Option<String> {
    let parts: Vec<String> = [unknown_events_note(text), unsandboxed_note(text)]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

fn unknown_events_note(text: &str) -> Option<String> {
    let events = hooks::unknown_events(text);
    (!events.is_empty()).then(|| {
        let mut note = crate::i18n::tr("state_fix.hooks.unknown_events");
        for event in events.iter().take(SHOWN_EVENTS) {
            note.push_str("\n- ");
            note.extend(
                event
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(SHOWN_EVENT_CHARS),
            );
        }
        note
    })
}

/// The gate commands of hook file `text` that would run outside the command sandbox, named.
pub(crate) fn unsandboxed_note(text: &str) -> Option<String> {
    let commands = lumen_workspace::hook_gate::unsandboxed(text);
    (!commands.is_empty()).then(|| {
        let mut note = crate::i18n::tr("chat_agents.ux.trust.unsandboxed");
        for command in commands {
            note.push_str("\n- ");
            note.push_str(&command);
        }
        note
    })
}

#[cfg(test)]
mod tests {
    use super::review_note;

    #[test]
    fn hooks_trust_review_names_events_nothing_answers_to() {
        let note = review_note(r#"{"on_pre_tooluse": [{"command": "exit 2"}]}"#).expect("note");
        assert!(note.contains("on_pre_tooluse"), "{note}");
        assert_eq!(review_note(r#"{"on_turn_complete": ["true"]}"#), None);
    }
}
