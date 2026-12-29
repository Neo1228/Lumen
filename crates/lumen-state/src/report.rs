//! Headless reports: the text and JSON `lumen status` and `lumen ask` print.
//!
//! They live here so the CLI never reads provider, token or settings fields itself.

use serde_json::{Value, json};

use crate::State;
use crate::types::ViewerState;

/// Most search matches included in a text report preview.
const MAX_REPORT_MATCHES: usize = 12;

impl State {
    /// `lumen status --json`: the provider, model, usage and settings summary.
    pub fn status_json(&self) -> Value {
        let runtime_running = self.app.platform.ipc.is_some();
        json!({
            "app_running": runtime_running,
            "pid": runtime_running.then(std::process::id),
            "runtime_state": if runtime_running { "running" } else { "stopped" },
            "runtime_reachable": runtime_running,
            "runtime_id": self.app.platform.ipc.as_ref().map(|server| format!("{}:{}", server.endpoint().pid, server.endpoint().version)),
            "graph_state": if self.active_agents() > 0 { "running" } else { "idle" },
            "provider": self.models.provider.clone(),
            "model": self.models.model.clone(),
            "effort": self.models.effort.as_str(),
            "mode": self.models.mode.as_str(),
            "sessions": self.chats.sessions.len(),
            "active_session": self.active_session().map(|s| s.title.clone()),
            "tokens": self.chats.total_tokens,
            "cost_usd": self.chats.total_cost,
            "cwd": self.cwd_display(),
            "keepawake": self.attention.keepawake_mode.label(),
            "notifications": self.attention.notifications,
            "active_agents": self.active_agents(),
        })
    }

    /// `lumen status`: the one-line summary.
    pub fn status_line(&self) -> String {
        format!(
            "{} · {} · {} · {} · {} tok · ${:.3}",
            self.models.provider,
            self.model_label(),
            self.cwd_display(),
            lumen_provider::count_noun(self.chats.sessions.len(), "session", "sessions"),
            self.chats.total_tokens,
            self.chats.total_cost
        )
    }

    /// `lumen ask --json`: the reply `text` plus status, usage and the session it landed in.
    pub fn ask_result_json(&self, text: &str, error: bool) -> Value {
        json!({
            "text": text,
            "error": error || text.is_empty(),
            "status": self.status.text(),
            "tokens": self.chats.total_tokens,
            "cost_usd": self.chats.total_cost,
            "session": self.session_title(),
        })
    }

    /// Token and cost totals as the remote REPL prints them after a turn.
    pub fn usage_line(&self) -> String {
        format!(
            "{} tok · ${:.3}",
            self.chats.total_tokens, self.chats.total_cost
        )
    }
}

impl ViewerState {
    /// What identifies the viewer content the remote REPL already printed.
    pub fn remote_signature(&self) -> (String, String, usize) {
        (
            self.path.clone(),
            self.search.clone(),
            self.search_matches.len(),
        )
    }

    /// The viewer as terminal text for the remote REPL, one channel message per element.
    pub fn remote_chunks(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.is_binary {
            out.push(format!(
                "\x1b[1m{}\x1b[0m (binary, {} bytes)\r\n",
                self.path, self.size
            ));
        } else {
            out.push(format!(
                "\x1b[1m{}\x1b[0m ({} lines)\r\n",
                self.path,
                self.lines.len()
            ));
        }
        if !self.search.is_empty() {
            let lines: Vec<String> = self
                .search_matches
                .iter()
                .take(MAX_REPORT_MATCHES)
                .filter_map(|line| {
                    self.lines
                        .get(*line)
                        .map(|text| format!("{}: {}", line + 1, text.trim()))
                })
                .collect();
            if lines.is_empty() {
                out.push(crate::i18n::tr("korean.msg.no_matches"));
            } else {
                out.push(format!("{}\r\n", lines.join("\r\n")));
            }
            return out;
        }
        let count = self.lines.len().min(160);
        for (index, line) in self.lines.iter().take(count).enumerate() {
            let safe = lumen_terminal::terminal_store::strip_ansi(line).replace('\r', "");
            out.push(format!("{:>4}  {}\r\n", index + 1, safe));
        }
        if self.lines.len() > count || self.truncated {
            out.push(crate::i18n::tr(
                "korean.msg.truncated_use_find_query_or_open_the_des",
            ));
        }
        out
    }
}
