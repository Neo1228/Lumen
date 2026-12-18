//! Slash commands that act on a session, the transcript, the workspace or the terminal.

use lumen_core::timeutil::now_secs;

use crate::State;
use crate::agents::parse_agent_command;
use crate::status::StatusMessage;
use crate::util::shorten;

impl State {
    /// `/new [title]`: a fresh session, titled when a title is given.
    pub(super) fn slash_new(&mut self, rest: &str) {
        self.new_session();
        if !rest.trim().is_empty() {
            self.slash_rename(rest.trim());
        }
    }

    pub(super) fn slash_rewind(&mut self, rest: &str) {
        match rest {
            "restore" => {
                self.restore_rewind();
            }
            "" => {
                self.rewind_turns(1);
            }
            n => match n.parse::<usize>() {
                Ok(back) if back > 0 => {
                    self.rewind_turns(back);
                }
                _ => self.status = StatusMessage::info("Usage: /rewind [n|restore]"),
            },
        }
    }

    pub(super) fn slash_open(&mut self, rest: &str) {
        match super::words::one_path(rest, "/open <path>") {
            Ok(path) => self.open_file(&path),
            Err(message) => self.push_system(message),
        }
    }

    pub(super) fn slash_grep(&mut self, rest: &str) {
        let query = rest.trim();
        if query.is_empty() {
            self.status = StatusMessage::info("Usage: /grep <query>");
        } else {
            self.start_grep(query, 60);
        }
    }

    pub(super) fn slash_fork(&mut self, rest: &str) {
        if let Some(title) = self.fork_session(if rest.is_empty() { None } else { Some(rest) }) {
            self.push_system(format!("Forked session: {}", title));
        }
    }

    pub(super) fn slash_compact(&mut self, rest: &str) {
        let before = self.active_session().map(|s| s.messages.len()).unwrap_or(0);
        if self.compact_current(rest) {
            let after = self.active_session().map(|s| s.messages.len()).unwrap_or(0);
            self.push_system(format!(
                "Compacted session context: {before} → {after} messages"
            ));
        } else {
            self.push_system("Nothing to compact (needs more than 6 messages)");
        }
    }

    pub(super) fn slash_terminal(&mut self, rest: &str) {
        if rest.trim() == "restart" {
            self.terminal_restart();
        } else if rest.trim() == "close" {
            // Same as the tab close button: stops the shell (asks once while a command runs).
            self.terminal_close_command();
        } else if rest.trim().is_empty() {
            self.open_terminal();
        } else if !self.terminal_subcommand(rest.trim()) {
            self.status = StatusMessage::info(
                "Usage: /terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab new|close]",
            );
        }
    }

    pub(super) fn slash_inbox(&mut self, rest: &str) {
        let arg = rest.trim();
        if arg.is_empty() {
            self.open_inbox();
        } else if arg == "clear" {
            self.clear_inbox();
        } else if arg == "read" || arg == "all" {
            self.mark_all_inbox_read();
        } else if let Some(index) = arg
            .strip_prefix("unread ")
            .and_then(|value| value.trim().parse::<usize>().ok())
        {
            if index >= 1 && index <= self.inbox.len() {
                self.toggle_inbox_unread(index - 1);
            } else {
                self.push_system("Inbox index out of range");
            }
        } else if let Ok(index) = arg.parse::<usize>() {
            if index >= 1 && index <= self.inbox.len() {
                self.select_inbox_entry(index - 1);
            } else {
                self.push_system("Inbox index out of range");
            }
        } else {
            self.push_system("Usage: /inbox [read|unread <n>|clear]");
        }
    }

    pub(super) fn slash_checkpoint(&mut self, rest: &str) {
        if rest.trim().is_empty() {
            self.handle_worktree_command("current");
        } else {
            self.handle_worktree_set(rest);
        }
    }

    pub(super) fn slash_mcp(&mut self, rest: &str) {
        match rest.trim() {
            "" => {
                let cwd = self.cwd.clone();
                let summary = lumen_provider::mcp_config_summary(&cwd);
                self.push_system(format!("MCP servers: {summary}"));
            }
            other => self.slash_mcp_trust(other),
        }
    }

    pub(super) fn slash_spawn(&mut self, rest: &str) {
        let (role, prompt) = parse_agent_command(rest);
        if prompt.trim().is_empty() {
            self.push_system("Usage: /spawn <scout|reviewer|worker|tester> <prompt>");
        } else if let Some(id) = self.spawn_agent(role, &prompt) {
            self.push_system(format!(
                "Spawned {} agent #{}: {}",
                role.label(),
                id,
                shorten(&prompt, 80)
            ));
        } else {
            self.push_system(format!("Could not spawn agent: {}", self.status));
        }
    }

    pub(super) fn slash_run(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system("Usage: /run <shell command>");
            return;
        }
        self.run_local_command(rest);
    }

    pub(super) fn slash_rename(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system("Usage: /rename <title>");
        } else if let Some(session) = self.active_session_mut() {
            session.title = shorten(rest, 64);
            session.updated = now_secs();
            self.status =
                StatusMessage::success(format!("Renamed session to {}", shorten(rest, 64)));
            self.save();
        }
    }
}
