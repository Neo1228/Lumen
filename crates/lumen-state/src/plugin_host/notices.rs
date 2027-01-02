//! Telling the person that a plugin that judges tool calls could not judge one.

use super::*;
use lumen_workspace::hook_gate::{Cause, Unanswered, take_left, take_unanswered_in};

impl State {
    /// Show what the gates of this process noted since the last call.
    pub(crate) fn poll_gate_notices(&mut self) -> bool {
        self.show_unanswered(take_unanswered_in(&self.host.data_dir))
    }

    /// Show what the gates of other processes left: agents in terminals, tool servers, runs of
    /// the command line. Only the app has someone to show it to.
    pub(crate) fn poll_left_gate_notices(&mut self) -> bool {
        !self.host.headless && self.show_unanswered(take_left(&self.host.data_dir))
    }

    /// Each one in the status line, and once per plugin and cause in the inbox.
    pub(crate) fn show_unanswered(&mut self, notices: Vec<Unanswered>) -> bool {
        let shown = !notices.is_empty();
        for notice in notices {
            let Unanswered {
                plugin,
                cause,
                reason,
            } = notice;
            let fields: [(&str, &dyn std::fmt::Display); 2] =
                [("plugin", &plugin), ("reason", &reason)];
            let (title, body) = match cause {
                Cause::WeakerSandbox => ("plugins.sandbox.weaker_title", "plugins.sandbox.weaker"),
                Cause::Record => ("plugins.gate.refused_title", "plugins.gate.refused"),
                cause if cause.refuses() => ("plugins.gate.skipped_title", "plugins.gate.stopped"),
                _ => ("plugins.gate.skipped_title", "plugins.gate.unanswered"),
            };
            let title = lumen_i18n::tr_with(title, &fields);
            let body = lumen_i18n::tr_with(body, &fields);
            self.status = StatusMessage::error(body.clone());
            let known = |entry: &crate::types::InboxEntry| {
                !entry.read && entry.title == title && entry.body == body
            };
            if self.ext.plugin_host.told.insert((plugin, cause))
                && !self.attention.inbox.iter().any(known)
            {
                let session = self.active_session_id();
                self.push_inbox(&title, &body, "error", &session);
                self.save();
            }
        }
        shown
    }
}
