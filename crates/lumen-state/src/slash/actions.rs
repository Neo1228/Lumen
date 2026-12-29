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
        let rest = rest.trim();
        if let Some(arg) = rest.strip_prefix("files")
            && (arg.is_empty() || arg.starts_with(' '))
        {
            self.slash_rewind_files(arg);
            return;
        }
        match rest {
            "restore" => {
                self.restore_rewind();
            }
            "confirm" => {
                self.slash_rewind_confirm();
            }
            "cancel" => {
                self.slash_rewind_cancel();
            }
            "" => {
                self.rewind_turns(1);
            }
            n => match n.parse::<usize>() {
                Ok(back) if back > 0 => {
                    self.rewind_turns(back);
                }
                _ => {
                    self.status = StatusMessage::info(crate::i18n::tr(
                        "state.msg.usage_rewind_n_restore_files_n_confirm_cancel",
                    ))
                }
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
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.usage_grep_query"));
        } else {
            self.start_grep(query, 60);
        }
    }

    pub(super) fn slash_fork(&mut self, rest: &str) {
        if let Some(title) = self.fork_session(if rest.is_empty() { None } else { Some(rest) }) {
            self.push_system(crate::i18n::tr_with(
                "state.msg.forked_session_title",
                &[("title", &title)],
            ));
        }
    }

    /// `/side <question>`: fork this chat and ask the question in the fork, leaving the main
    /// thread untouched.
    pub(super) fn slash_side(&mut self, rest: &str) {
        let question = rest.trim();
        if question.is_empty() {
            self.push_system("Usage: /side <question>");
            return;
        }
        if self.turn_is_here() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
            return;
        }
        let title = format!("Side: {}", shorten(question, 48));
        if self.fork_session(Some(&title)).is_some() {
            self.send_prompt_text(question);
        }
    }

    pub(super) fn slash_shake(&mut self, rest: &str) {
        // An agent with its own /shake owns its context: the command is its.
        if self.forward_to_agent("/shake", rest) {
            return;
        }
        self.shake_command(rest, crate::chat_shake::ShakeMode::current());
    }

    /// Send `command` to the chat's agent when the agent runs it itself.
    fn forward_to_agent(&mut self, command: &str, rest: &str) -> bool {
        if !self.agent_runs_command(command) {
            return false;
        }
        if let Some(refusal) = self.command_refusal(command) {
            self.push_system(refusal);
        } else {
            self.send_prompt_text(format!("{command} {rest}").trim_end());
        }
        true
    }

    pub(super) fn slash_compact(&mut self, rest: &str) {
        // Summarising Lumen's copy would leave the agent's own context as it is.
        if self.forward_to_agent("/compact", rest) {
            return;
        }
        if self.turn_is_here() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
            return;
        }
        if self.chat.context.compacting {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.compaction_already_running"));
            return;
        }
        let focus = rest.trim().to_owned();
        let before = self.active_session().map(|s| s.messages.len()).unwrap_or(0);
        let Some(plan) = self
            .active_session()
            .and_then(|session| crate::chat_compact::manual_plan(&session.messages))
        else {
            self.push_system(crate::i18n::tr(
                "korean.msg.nothing_to_compact_needs_more_than_6_mes",
            ));
            return;
        };
        let spec = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .filter(|spec| spec.available)
            .cloned();
        let Some(spec) = spec else {
            // No active model to summarize with: deterministic local fallback.
            if self.compact_current(&focus) {
                let after = self.active_session().map(|s| s.messages.len()).unwrap_or(0);
                self.push_system(format!(
                    "Compacted session context: {before} → {after} messages"
                ));
            } else {
                self.push_system(crate::i18n::tr(
                    "korean.msg.nothing_to_compact_needs_more_than_6_mes",
                ));
            }
            return;
        };
        let Some(session_id) = self.active_session().map(|s| s.id.clone()) else {
            return;
        };
        let removed = plan.cut;
        let old = plan.old;
        // Mark where the summary takes over at once; the worker fills it in when it lands. The
        // earlier rows stay readable.
        if let Some(index) = self.chats.sessions.iter().position(|s| s.id == session_id) {
            let session = &mut self.chats.sessions[index];
            let replaced = removed - crate::chat_context::live_start(&session.messages);
            session.messages.insert(
                removed,
                crate::model::Msg::system(crate::chat_compact::pending_summary(replaced)),
            );
            session.updated = now_secs();
            self.chat.checkpoints.move_rows(&session_id, removed, true);
        }
        self.chat.context.invalidate();
        self.transcript.jump_to_end();
        let provider = spec.provider.clone();
        let model = spec.id.clone();
        let effort = self.models.effort;
        let cwd = self.ws.cwd.clone();
        let providers = std::sync::Arc::clone(&self.models.providers);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let side = self.routed_on(crate::RoutedWork::Side, &provider);
        let old_worker = old.clone();
        let focus_worker = focus.clone();
        self.chat.context.compacting = true;
        self.status = StatusMessage::working(&crate::i18n::tr("state.msg.compacting_context_2"));
        self.spawn_task(
            "Compacting context",
            move || {
                let request = crate::chat_compact::summary_request(
                    &provider,
                    &model,
                    effort,
                    &cwd,
                    &old_worker,
                    &focus_worker,
                    std::sync::Arc::clone(&cancel),
                );
                crate::chat_compact::summarize_billed(&providers, &request, side.as_deref())
            },
            move |state, result| {
                apply_compaction_result(state, &session_id, &old, &focus, before, result);
            },
        );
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
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.usage_terminal_restart_close_clear_reset_rename_title_cw_16e11d1",
            ));
        }
    }

    pub(super) fn slash_inbox(&mut self, rest: &str) {
        let arg = rest.trim();
        if arg.is_empty() {
            self.open_inbox();
        } else if arg == "clear" {
            self.clear_inbox();
        } else if arg == "clear read" {
            let removed = self.clear_read_inbox();
            if removed == 0 {
                self.push_system(crate::i18n::tr("korean.msg.no_read_notifications_to_clear"));
            }
        } else if arg == "read" || arg == "all" {
            self.mark_all_inbox_read();
        } else if let Some(name) = arg.strip_prefix("filter ") {
            match crate::InboxFilter::parse(name) {
                Some(filter) => {
                    self.set_inbox_filter(filter);
                    self.open_inbox();
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.inbox_filter_arg0",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(filter.label()))),
                        )],
                    ));
                }
                None => self.push_system(crate::i18n::tr(
                    "korean.msg.inbox_filters_all_unread_turn_agent_appr",
                )),
            }
        } else if let Some(index) = arg
            .strip_prefix("unread ")
            .and_then(|value| value.trim().parse::<usize>().ok())
        {
            if index >= 1 && index <= self.attention.inbox.len() {
                self.toggle_inbox_unread(index - 1);
            } else {
                self.push_system(crate::i18n::tr("korean.msg.inbox_index_out_of_range"));
            }
        } else if let Ok(index) = arg.parse::<usize>() {
            if index >= 1 && index <= self.attention.inbox.len() {
                self.select_inbox_entry(index - 1);
            } else {
                self.push_system(crate::i18n::tr("korean.msg.inbox_index_out_of_range"));
            }
        } else {
            self.push_system(crate::i18n::tr(
                "korean.msg.usage_inbox_read_unread_n_clear_clear_re",
            ));
        }
    }

    /// `/status-note [text]`: the workspace's status comment. It saves no files.
    pub(super) fn slash_status_note(&mut self, rest: &str) {
        if rest.trim().is_empty() {
            self.handle_worktree_command("current");
        } else {
            self.handle_worktree_set(rest);
        }
    }

    pub(super) fn slash_mcp(&mut self, rest: &str) {
        match rest.trim() {
            "" => {
                let cwd = self.ws.cwd.clone();
                let summary = lumen_provider::mcp_config_summary(&cwd);
                self.push_system(crate::i18n::tr_with(
                    "korean.msg.mcp_servers",
                    &[("summary", &summary)],
                ));
            }
            other => self.slash_mcp_trust(other),
        }
    }

    pub(super) fn slash_spawn(&mut self, rest: &str) {
        let (role, prompt) = parse_agent_command(rest);
        if prompt.trim().is_empty() {
            self.push_system("Usage: /spawn <scout|reviewer|worker|tester> <prompt>");
        } else if let Some(id) = self.spawn_agent(role, &prompt) {
            self.push_system(crate::i18n::tr_with(
                "korean.msg.spawned_agent",
                &[
                    ("a1", &role.label()),
                    ("id", &id),
                    ("a3", &(shorten(&prompt, 80))),
                ],
            ));
        } else {
            self.push_system(crate::i18n::tr_with(
                "korean.msg.could_not_spawn_agent",
                &[("status", &self.status)],
            ));
        }
    }

    pub(super) fn slash_run(&mut self, rest: &str) {
        if rest.is_empty() {
            self.push_system(crate::i18n::tr("korean.msg.usage_run_shell_command"));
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
            self.status = StatusMessage::success(crate::i18n::tr_args(
                "state.msg.renamed_session_to_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(shorten(rest, 64)))),
                )],
            ));
            self.save();
        }
    }
}

fn apply_compaction_result(
    state: &mut State,
    session_id: &str,
    old: &[crate::model::Msg],
    focus: &str,
    before: usize,
    (result, billed): (
        Result<crate::chat_compact::SummaryOutcome, String>,
        crate::chat_compact::SummaryOutcome,
    ),
) {
    state.chat.context.compacting = false;
    // What the models asked for the summary is owed however the compaction ends.
    let cost = if billed.cost_usd > 0.0 {
        billed.cost_usd
    } else {
        state.selected_model().map_or(0.0, |model| {
            model.model_info().pricing.cost_usd(
                billed.input_tokens,
                billed.cached_input_tokens,
                billed.output_tokens,
            )
        })
    };
    let tokens = billed.input_tokens.saturating_add(billed.output_tokens);
    state.chats.total_tokens = state.chats.total_tokens.saturating_add(tokens);
    state.chats.total_cost += cost;
    state.record_side_spend(session_id, "compaction", &billed);
    let Some(index) = state.chats.sessions.iter().position(|s| s.id == session_id) else {
        state.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.compaction_stopped_session_no_longer_exists",
        ));
        state.save();
        return;
    };
    let Some(at) = crate::chat_compact::pending_at(&state.chats.sessions[index].messages) else {
        state.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.session_changed_while_compacting_compaction_skipped",
        ));
        state.save();
        return;
    };
    let (text, local) = match result {
        Ok(outcome) => (crate::chat_compact::pinned_summary(&outcome.text), false),
        Err(_) => (crate::chat_compact::local_summary(old, focus), true),
    };
    let session = &mut state.chats.sessions[index];
    let mut pinned = crate::model::Msg::system(text);
    pinned.tokens = tokens;
    pinned.cached_tokens = billed.cached_input_tokens;
    pinned.cost_usd = cost;
    session.messages[at] = pinned;
    session.updated = now_secs();
    let after = session.messages.len();
    state.chat.context.invalidate();
    state.status = StatusMessage::success(if local {
        crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.compacted_session_context_locally_before_after_messages",
            &[
                (
                    "before",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&before)),
                ),
                (
                    "after",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&after)),
                ),
            ],
        )
    } else {
        crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.compacted_session_context_before_after_messages",
            &[
                (
                    "before",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&before)),
                ),
                (
                    "after",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&after)),
                ),
            ],
        )
    });
    state.save();
}
