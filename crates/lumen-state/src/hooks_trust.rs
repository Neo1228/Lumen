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
        let Some(pending) = hooks::pending_trust(&self.data_dir, &self.cwd) else {
            return;
        };
        if self.hooks_announced.as_deref() == Some(pending.fingerprint.as_str()) {
            return;
        }
        self.hooks_announced = Some(pending.fingerprint.clone());
        self.push_system(pending_note(&pending));
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.workspace_hooks_need_approval_hooks_trust",
        ));
    }

    /// `/hooks [trust|untrust|status]`.
    pub(crate) fn slash_hooks(&mut self, rest: &str) {
        match rest.trim() {
            "" | "status" => match hooks::pending_trust(&self.data_dir, &self.cwd) {
                Some(pending) => self.push_system(pending_note(&pending)),
                None => self.push_system(
                    "No workspace hooks are waiting for approval. /hooks untrust withdraws trust.",
                ),
            },
            "trust" => match hooks::pending_trust(&self.data_dir, &self.cwd) {
                None => self.push_system("There are no workspace hooks to trust."),
                Some(pending) => match hooks::trust(&self.data_dir, &pending) {
                    Ok(()) => {
                        self.hooks_announced = None;
                        self.push_system(format!(
                            "Trusted the hooks in {}. They run on the events they name.",
                            pending.workspace.display()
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
            "untrust" => match hooks::untrust(&self.data_dir, &self.cwd) {
                Ok(()) => {
                    self.hooks_announced = None;
                    self.push_system("Workspace hooks are no longer trusted.");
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
            "status" => match lumen_provider::pending_workspace_mcp_in(&self.data_dir, &self.cwd) {
                Some(pending) => self.push_system(mcp_note(&pending)),
                None => self.push_system(
                    "No workspace MCP servers are waiting for approval. /mcp untrust withdraws trust.",
                ),
            },
            "trust" => match lumen_provider::pending_workspace_mcp_in(&self.data_dir, &self.cwd) {
                None => self.push_system("There is no workspace MCP configuration to trust."),
                Some(pending) => match lumen_provider::trust_workspace_mcp_in(&self.data_dir, &pending) {
                    Ok(()) => {
                        self.mcp_announced = None;
                        self.push_system(format!(
                            "Trusted the MCP servers in {}. They start when a tool needs them.",
                            pending.workspace.display()
                        ));
                    }
                    Err(err) => {
                        self.status = StatusMessage::error(crate::i18n::tr_args("state.msg.could_not_trust_the_mcp_servers_err", &[("err", crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)))]));
                    }
                },
            },
            "untrust" => match lumen_provider::untrust_workspace_mcp_in(&self.data_dir, &self.cwd) {
                Ok(()) => {
                    self.mcp_announced = None;
                    self.push_system("Workspace MCP servers are no longer trusted.");
                }
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args("state.msg.could_not_withdraw_trust_err", &[("err", crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)))]));
                }
            },
            _ => self.push_system("Usage: /mcp [status|trust|untrust]"),
        }
    }

    /// Tell the user, once per version of the file, that `mcp.json` waits for approval.
    pub(crate) fn announce_pending_mcp(&mut self) {
        let Some(pending) = lumen_provider::pending_workspace_mcp(&self.cwd) else {
            return;
        };
        if self.mcp_announced.as_deref() == Some(pending.fingerprint.as_str()) {
            return;
        }
        self.mcp_announced = Some(pending.fingerprint.clone());
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.workspace_mcp_servers_need_approval_mcp_trust",
        ));
        self.push_system(mcp_note(&pending));
    }
}

fn mcp_note(pending: &lumen_common::trust::Pending) -> String {
    let mut note = String::from(if pending.changed {
        "The MCP servers in this workspace changed since you trusted them and will not start until you approve them again:"
    } else {
        "This workspace defines MCP servers (commands Lumen would start) and they will not start until you approve them:"
    });
    for (path, text) in &pending.files {
        note.push_str(&format!(
            "\n\n{}\n{}",
            path.display(),
            truncate_output(text.trim(), SHOWN_CHARS)
        ));
    }
    note.push_str("\n\nRun /mcp trust to allow them, or ignore this to keep them off.");
    note
}

fn pending_note(pending: &lumen_common::trust::Pending) -> String {
    let mut note = String::from(if pending.changed {
        "The hooks in this workspace changed since you trusted them and will not run until you approve them again:"
    } else {
        "This workspace defines hooks (commands that run on app events) and they will not run until you approve them:"
    });
    for (path, text) in &pending.files {
        note.push_str(&format!(
            "\n\n{}\n{}",
            path.display(),
            truncate_output(text.trim(), SHOWN_CHARS)
        ));
    }
    note.push_str("\n\nRun /hooks trust to allow them, or ignore this to keep them off.");
    note
}
