//! Read-only slash commands: status, usage, diagnostics, model and session lists, help.

use crate::State;
use crate::types::PickerKind;

/// Most matching sessions listed by `/sessions <query>`.
const SESSIONS_MATCH_SHOWN: usize = 20;

impl State {
    pub(super) fn slash_status(&mut self) {
        let session_count = self.chats.sessions.len();
        let agent_count = self.active_agents();
        let lines = self
            .active_session()
            .map(|session| session.messages.len())
            .unwrap_or(0);
        self.push_system(format!(
            "Status: provider={} model={} effort={} mode={} cwd={} sessions={} messages={} agents={} busy={} tokens={} cost=${:.4}",
            self.models.provider,
            self.models.model,
            self.models.effort.label(),
            self.models.mode.label(),
            self.ws.cwd.display(),
            session_count,
            lines,
            agent_count,
            self.busy(),
            self.chats.total_tokens,
            self.chats.total_cost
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
                .code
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
                self.push_system(crate::i18n::tr_with(
                    "korean.msg.no_diagnostics_for_run_diagnostics_to_re",
                    &[("rest", &rest)],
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
        self.push_system(crate::i18n::tr_with(
            "korean.msg.usage_this_session_tokens_cached_cost_al",
            &[
                ("session_tokens", &session_tokens),
                ("session_cached", &session_cached),
                ("session_cost", &format!("{session_cost:.4}")),
                ("total_tokens", &self.chats.total_tokens),
                ("total_cost", &format!("{:.4}", self.chats.total_cost)),
                (
                    "used",
                    &crate::context_info::format_context_tokens(context.usage.used_tokens),
                ),
                (
                    "window",
                    &crate::context_info::format_context_tokens(context.usage.window_tokens),
                ),
                ("quality", &crate::i18n::tr_source(&context.usage.quality())),
                ("model", &self.model_label()),
                (
                    "effort",
                    &crate::i18n::tr_source(self.models.effort.label()),
                ),
            ],
        ));
    }

    pub(super) fn slash_models(&mut self) {
        let lines: Vec<String> = self
            .models
            .providers
            .models()
            .iter()
            .map(|m| {
                format!(
                    "{} {}/{} — {}{}",
                    if m.provider == self.models.provider && m.id == self.models.model {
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
                .chats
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
            .filter(|n| *n < self.chats.sessions.len());
        let by_id = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == query);
        if let Some(index) = by_number.or(by_id) {
            self.select_session(index);
            return;
        }
        let needle = query.to_lowercase();
        let hits: Vec<usize> = self
            .chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| session.title.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect();
        match hits.as_slice() {
            [] => self.push_system(crate::i18n::tr_with(
                "korean.msg.no_session_matching_sessions_lists_them",
                &[("query", &query)],
            )),
            [only] => self.select_session(*only),
            many => {
                let lines: Vec<String> = many
                    .iter()
                    .take(SESSIONS_MATCH_SHOWN)
                    .map(|index| format!(" {index:02} {}", self.chats.sessions[*index].title))
                    .collect();
                self.push_system(crate::i18n::tr_with(
                    "korean.msg.sessions_match_pick_one_with_sessions_n",
                    &[
                        ("count", &many.len()),
                        ("query", &query),
                        ("a2", &(lines.join("\n"))),
                    ],
                ));
            }
        }
    }

    pub(super) fn slash_keys(&mut self) {
        let listing = self.keys_listing();
        self.push_system(listing);
    }

    pub(crate) fn show_help(&mut self) {
        self.palette.picker = PickerKind::None;
        self.handle_command("/help");
    }
}
