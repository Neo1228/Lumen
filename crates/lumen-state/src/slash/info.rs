//! Read-only slash commands: status, usage, diagnostics, model and session lists, help.

use crate::State;
use crate::types::PickerKind;

/// Most matching sessions listed by `/sessions <query>`.
const SESSIONS_MATCH_SHOWN: usize = 20;

impl State {
    pub(super) fn slash_status(&mut self) {
        let session_count = self.sessions.len();
        let agent_count = self.active_agents();
        let lines = self
            .active_session()
            .map(|session| session.messages.len())
            .unwrap_or(0);
        self.push_system(format!(
            "Status: provider={} model={} effort={} mode={} cwd={} sessions={} messages={} agents={} busy={} tokens={} cost=${:.4}",
            self.provider,
            self.model,
            self.effort.label(),
            self.mode.label(),
            self.cwd.display(),
            session_count,
            lines,
            agent_count,
            self.busy(),
            self.total_tokens,
            self.total_cost
        ));
    }

    pub(super) fn slash_diagnostics(&mut self, rest: &str) {
        if rest.is_empty() {
            self.run_diagnostics(true);
        } else {
            let rest = &match super::words::one_path(rest, "/diagnostics [path]") {
                Ok(path) => path,
                Err(message) => {
                    self.push_system(message);
                    return;
                }
            };
            let list: Vec<String> = self
                .diagnostics
                .iter()
                .filter(|diag| diag.path.contains(rest))
                .take(crate::lsp::DIAGNOSTICS_SHOWN)
                .map(|diag| {
                    format!(
                        "{}:{}:{} [{}] {}",
                        diag.path, diag.line, diag.column, diag.severity, diag.message
                    )
                })
                .collect();
            if list.is_empty() {
                self.push_system(format!(
                    "No diagnostics for '{rest}' · run /diagnostics to refresh"
                ));
            } else {
                self.push_system(list.join("\n"));
            }
        }
    }

    pub(super) fn slash_usage(&mut self) {
        let session_tokens: u64 = self
            .active_session()
            .map(|session| session.messages.iter().map(|msg| msg.tokens).sum())
            .unwrap_or(0);
        let session_cached: u64 = self
            .active_session()
            .map(|session| session.messages.iter().map(|msg| msg.cached_tokens).sum())
            .unwrap_or(0);
        let session_cost: f64 = self
            .active_session()
            .map(|session| session.messages.iter().map(|msg| msg.cost_usd).sum::<f64>())
            .unwrap_or(0.0)
            // An empty sum is -0.0, which prints as "$-0.0000".
            + 0.0;
        let context = self.context_summary();
        self.push_system(format!(
            "Usage: this session {session_tokens} tokens ({session_cached} cached) · ${session_cost:.4} cost · all sessions {} tokens · ${:.4} cost · context {} / {} · {} · {} · effort {}", 
            self.total_tokens,
            self.total_cost,
            crate::context_info::format_context_tokens(context.usage.used_tokens),
            crate::context_info::format_context_tokens(context.usage.window_tokens),
            context.usage.quality(),
            self.model_label(),
            self.effort.label()
        ));
    }

    pub(super) fn slash_models(&mut self) {
        let lines: Vec<String> = self
            .providers
            .models()
            .iter()
            .map(|m| {
                format!(
                    "{} {}/{} — {}{}",
                    if m.provider == self.provider && m.id == self.model {
                        "*"
                    } else {
                        " "
                    },
                    m.provider,
                    m.id,
                    m.label,
                    if m.available { "" } else { " (unavailable)" }
                )
            })
            .collect();
        self.push_system(lines.join("\n"));
    }

    /// `/sessions` lists them (`*` marks the open one); `/sessions <n|id|title>` opens one.
    pub(super) fn slash_sessions(&mut self, rest: &str) {
        let query = rest.trim();
        if query.is_empty() {
            let lines: Vec<String> = self
                .sessions
                .iter()
                .enumerate()
                .map(|(index, session)| {
                    let mark = if index == self.active_index() {
                        '*'
                    } else {
                        ' '
                    };
                    format!("{mark}{index:02} {}", session.title)
                })
                .collect();
            self.push_system(lines.join("\n"));
            return;
        }
        let by_number = query
            .parse::<usize>()
            .ok()
            .filter(|n| *n < self.sessions.len());
        let by_id = self.sessions.iter().position(|session| session.id == query);
        if let Some(index) = by_number.or(by_id) {
            self.select_session(index);
            return;
        }
        let needle = query.to_lowercase();
        let hits: Vec<usize> = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| session.title.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect();
        match hits.as_slice() {
            [] => self.push_system(format!(
                "No session matching '{query}' · /sessions lists them"
            )),
            [only] => self.select_session(*only),
            many => {
                let lines: Vec<String> = many
                    .iter()
                    .take(SESSIONS_MATCH_SHOWN)
                    .map(|index| format!(" {index:02} {}", self.sessions[*index].title))
                    .collect();
                self.push_system(format!(
                    "{} sessions match '{query}' · pick one with /sessions <n>\n{}",
                    many.len(),
                    lines.join("\n")
                ));
            }
        }
    }

    pub(super) fn slash_keys(&mut self) {
        let listing = self.keys_listing();
        self.push_system(listing);
    }

    pub(crate) fn show_help(&mut self) {
        self.picker = PickerKind::None;
        self.handle_command("/help");
    }
}
