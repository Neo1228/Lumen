//! Draining a chat turn's provider events into the streaming message.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use lumen_core::session::ToolStatus;
use lumen_core::timeutil::now_secs;
use lumen_provider::{ChatEvent, Failure, ToolActivity, ToolKind};

use crate::State;
use crate::approvals::Owner;
use crate::model::ToolNote;
use crate::status::StatusMessage;
use crate::turn_machine::PhaseKind;
use crate::util::shorten;

/// The elapsed time every scene shows for a running turn.
const SCENE_TURN_SECS: u64 = 1;

/// What one tick learned from the turn's channel. Status, tool and usage events are applied as they
/// arrive; text is batched so the streaming message is touched once per tick.
#[derive(Default)]
struct TurnDrain {
    changed: bool,
    finished: bool,
    thought: String,
    delta: String,
    done: Option<String>,
    error: Option<Failure>,
}

impl State {
    /// Follow the approval gate, apply every event each chat's provider queued since the last
    /// tick and wind down stopped turns. True when anything changed.
    pub(super) fn poll_turn_events(&mut self) -> bool {
        let mut changed = self.drop_left_turn_status();
        for id in self.chat.turn.sessions() {
            changed |= self.advance_chat_turn(&id);
        }
        self.chat.turn.prune();
        self.chat
            .approval
            .gate
            .deny_orphaned_turns(|id| self.chat.turn.turn(id).is_some());
        changed
    }

    fn advance_chat_turn(&mut self, id: &str) -> bool {
        let now = self.store.clock.now();
        let Some(machine) = self.chat.turn.chat_mut(id) else {
            return false;
        };
        let waiting = machine
            .current()
            .is_some_and(|run| self.chat.approval.gate.has_pending(Owner::Turn(run.id)));
        let parked = machine.sync_approval(waiting);
        if !machine.busy() {
            return self.wind_down_turn(id, now) || parked;
        }
        let parked = machine.tick_second(Instant::now()) || parked;
        let Some(rx) = machine.take_rx() else {
            return parked;
        };
        let drain = self.drain_turn_events(id, &rx);
        if drain.changed
            && let Some(machine) = self.chat.turn.chat_mut(id)
        {
            machine.provider_spoke();
        }
        let elapsed = self.elapsed_secs(id);
        self.apply_turn_text(id, &drain, elapsed);
        // The find counter follows the reply as it streams.
        if drain.changed && self.session_on_screen(id) {
            self.refresh_chat_find(false);
        }
        let outcome = drain
            .error
            .as_ref()
            .map_or(Ok(()), |error| Err(error.message.clone()));
        let turn_ok = drain.error.is_none() && drain.done.is_some();
        // The goal belongs to the folder on screen.
        let here = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .is_some_and(|run| run.cwd == self.ws.cwd);
        let goal_reply = drain.done.clone().filter(|_| turn_ok && here);
        let ended = if let Some(error) = drain.error {
            Some(self.apply_turn_error(id, &error, elapsed))
        } else {
            drain
                .done
                .map(|text| self.apply_turn_done(id, text, elapsed))
        };
        let summary = ended.as_ref().map(|status| shorten(status, 120));
        if let Some(status) = ended {
            self.turn_status(id, status);
        }
        if drain.finished {
            let slot = self.turn_slot(id);
            if let Some(reply) = self.msg_at(slot).map(|msg| msg.text.clone()) {
                self.evidence_reply(id, &reply, turn_ok);
            }
        }
        if let Some(reply) = goal_reply {
            self.goal_check_after_turn(&reply);
        }
        if drain.finished {
            self.record_event(
                "agent_run_finished",
                serde_json::json!({
                    "backend": "native",
                    "outcome": if turn_ok { "completed" } else { "failed" },
                }),
            );
            self.finish_turn(id, outcome, turn_ok, &summary.unwrap_or_default());
        } else if let Some(machine) = self.chat.turn.chat_mut(id) {
            machine.restore_rx(rx);
        }
        drain.changed || parked
    }

    /// Step a stopping turn. What its provider still reports is kept (file changes, usage, how
    /// its tools ended), and the turn's checkpoint closes once the provider has exited. True when
    /// anything changed.
    pub(crate) fn wind_down_turn(&mut self, id: &str, now: Instant) -> bool {
        let session = self.chats.session_position(id);
        let Some(machine) = self.chat.turn.chat_mut(id) else {
            return false;
        };
        if machine.kind() != PhaseKind::Stopping {
            return false;
        }
        let Some((message, folder, provider, model)) = machine.current().map(|run| {
            (
                run.message,
                run.cwd.clone(),
                run.provider.clone(),
                run.model.clone(),
            )
        }) else {
            return false;
        };
        let mut late = Vec::new();
        let settled = machine.poll_stopping(now, &mut late);
        let changed = settled || !late.is_empty();
        let slot = session.map(|session| (session, message));
        for event in late {
            match event {
                ChatEvent::FileChange(change) => {
                    self.evidence_file(id, &change);
                    self.checkpoint_reopen_turn(id, message, &folder);
                    self.checkpoint_record_change(id, change);
                }
                ChatEvent::Usage {
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                } => self.apply_usage_event(
                    id,
                    slot,
                    Some((provider.clone(), model.clone())),
                    None,
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                ),
                ChatEvent::RoutedUsage {
                    model: routed,
                    purpose,
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                } => self.apply_usage_event(
                    id,
                    slot,
                    Some((provider.clone(), routed)),
                    Some(purpose),
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                ),
                ChatEvent::Tool(tool) => {
                    let ended = self.msg_at(slot).and_then(|msg| {
                        let row = record_tool(&mut msg.tools, tool);
                        msg.tools.get(row).cloned()
                    });
                    if let Some(note) = ended {
                        self.evidence_tool(id, &note);
                    }
                }
                ChatEvent::ToolRound(round) => self.keep_round(slot, round),
                ChatEvent::ResponseHeaders(headers) => self.record_chat_headers(id, headers),
                ChatEvent::CacheWrite { tokens } => self.note_cache_write(id, slot, tokens),
                // A summary that arrived is paid for and complete: stopping keeps it.
                ChatEvent::Compacted { summary } => self.apply_compacted(id, summary),
                ChatEvent::CacheBreak { cause, prefix } => {
                    self.note_cache_break(id, slot, cause, &prefix);
                }
                // The reply was marked stopped: nothing more is added to its text.
                ChatEvent::Status(_)
                | ChatEvent::Thought(_)
                | ChatEvent::Delta(_)
                | ChatEvent::Done { .. }
                | ChatEvent::Error(_) => {}
            }
        }
        if settled {
            self.retire_pending_summaries(id);
            self.checkpoint_commit_turn(id);
            self.scm_reread_turn_scope();
            self.save();
        }
        changed
    }

    fn keep_round(&mut self, slot: Option<(usize, usize)>, round: lumen_provider::ToolRound) {
        if let Some(msg) = self.msg_at(slot) {
            msg.rounds.push(round);
        }
    }

    pub(crate) fn msg_at(
        &mut self,
        slot: Option<(usize, usize)>,
    ) -> Option<&mut crate::model::Msg> {
        let (session, message) = slot?;
        self.chats
            .sessions
            .get_mut(session)?
            .messages
            .get_mut(message)
    }

    /// What the on-screen chat's running turn is doing: whole seconds so far and the step in
    /// progress (the name and first line of the target of the tool call that is running), if any.
    pub fn turn_activity(&self) -> Option<(u64, Option<(String, String)>)> {
        let id = self.active_session_id();
        let machine = self.chat.turn.chat(&id).filter(|machine| machine.busy())?;
        // A scene must not show how long this machine took to render it.
        let secs = if self.host.scene_fixed {
            SCENE_TURN_SECS
        } else {
            self.store.clock.since(machine.started()?).as_secs()
        };
        let step = self
            .turn_slot(&id)
            .and_then(|(session, message)| self.chats.sessions.get(session)?.messages.get(message))
            .and_then(|msg| {
                msg.tools
                    .iter()
                    .rev()
                    .find(|tool| tool.status == ToolStatus::Running.to_string())
            })
            .map(|tool| {
                let detail = tool.detail.lines().next().unwrap_or_default();
                let detail = lumen_core::session::tool_target(&tool.name, detail);
                (tool.name.clone(), shorten(detail.trim(), 100))
            });
        Some((secs, step))
    }

    /// Show a running turn's status line only while its chat is on screen.
    fn turn_status(&mut self, id: &str, status: StatusMessage) {
        if self.session_on_screen(id) {
            self.chat.turn.status_line = Some((id.to_owned(), status.clone()));
            self.status = status;
        }
    }

    /// Take a turn's status line down once another chat is on screen.
    fn drop_left_turn_status(&mut self) -> bool {
        let Some((chat, status)) = &self.chat.turn.status_line else {
            return false;
        };
        if self.session_on_screen(chat) {
            return false;
        }
        let stale = self.status == *status;
        self.chat.turn.status_line = None;
        if stale {
            self.status = StatusMessage::ready();
        }
        stale
    }

    fn drain_thought(&mut self, id: &str, thought: &str, drain: &mut TurnDrain) {
        self.clear_stale_reply(id, true);
        if !drain.thought.is_empty() {
            drain.thought.push('\n');
        }
        drain.thought.push_str(thought);
        self.turn_status(
            id,
            StatusMessage::info(lumen_i18n::tr("state.msg.thinking")),
        );
    }

    fn stream_round(&mut self, id: &str, round: lumen_provider::ToolRound) -> bool {
        self.clear_stale_reply(id, false);
        self.with_stream_msg(id, |msg| msg.rounds.push(round));
        true
    }

    fn drain_turn_events(&mut self, id: &str, rx: &Receiver<ChatEvent>) -> TurnDrain {
        let mut drain = TurnDrain::default();
        loop {
            match rx.try_recv() {
                Ok(ChatEvent::Status(status)) => {
                    self.turn_status(id, StatusMessage::from(status));
                    drain.changed = true;
                }
                Ok(ChatEvent::Thought(thought)) => {
                    self.drain_thought(id, &thought, &mut drain);
                    drain.changed = true;
                }
                Ok(ChatEvent::Delta(delta)) => {
                    self.clear_stale_reply(id, false);
                    drain.delta.push_str(&delta);
                    self.turn_status(
                        id,
                        StatusMessage::info(lumen_i18n::tr("state.msg.streaming")),
                    );
                    drain.changed = true;
                }
                Ok(ChatEvent::Tool(tool)) => {
                    self.clear_stale_reply(id, false);
                    // Text still buffered in this drain was said before the call.
                    self.apply_tool_event(id, tool, drain.delta.len());
                    drain.changed = true;
                }
                Ok(ChatEvent::ToolRound(round)) => drain.changed |= self.stream_round(id, round),
                Ok(ChatEvent::FileChange(change)) => {
                    self.apply_file_change(id, change);
                    drain.changed = true;
                }
                Ok(ChatEvent::ResponseHeaders(headers)) => {
                    self.record_chat_headers(id, headers);
                    drain.changed = true;
                }
                Ok(ChatEvent::CacheWrite { tokens }) => {
                    let slot = self.turn_slot(id);
                    self.note_cache_write(id, slot, tokens);
                    drain.changed = true;
                }
                Ok(ChatEvent::Compacted { summary }) => {
                    self.apply_compacted(id, summary);
                    drain.changed = true;
                }
                Ok(ChatEvent::CacheBreak { cause, prefix }) => {
                    let slot = self.turn_slot(id);
                    self.note_cache_break(id, slot, cause, &prefix);
                    drain.changed = true;
                }
                Ok(ChatEvent::Usage {
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                }) => {
                    let slot = self.turn_slot(id);
                    let asked = self.running_model(id);
                    self.apply_usage_event(
                        id,
                        slot,
                        asked,
                        None,
                        input_tokens,
                        output_tokens,
                        cached_input_tokens,
                        cost_usd,
                    );
                    drain.changed = true;
                }
                Ok(ChatEvent::RoutedUsage {
                    model,
                    purpose,
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                }) => {
                    let slot = self.turn_slot(id);
                    let asked = self
                        .chat
                        .turn
                        .chat(id)
                        .and_then(|machine| machine.current())
                        .map(|run| (run.provider.clone(), model));
                    self.apply_usage_event(
                        id,
                        slot,
                        asked,
                        Some(purpose),
                        input_tokens,
                        output_tokens,
                        cached_input_tokens,
                        cost_usd,
                    );
                    drain.changed = true;
                }
                Ok(ChatEvent::Done { text }) => {
                    drain.done = Some(text);
                    drain.finished = true;
                    drain.changed = true;
                    break;
                }
                Ok(ChatEvent::Error(error)) => {
                    drain.error = Some(error);
                    drain.finished = true;
                    drain.changed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    drain.error = Some(Failure::from(lumen_i18n::tr(
                        "korean.msg.provider_ended_without_a_response",
                    )));
                    drain.finished = true;
                    drain.changed = true;
                    break;
                }
            }
        }
        drain
    }

    /// Provider and model of the run that owns turn `id`.
    fn running_model(&self, id: &str) -> Option<(String, String)> {
        let run = self.chat.turn.chat(id)?.current()?;
        Some((run.provider.clone(), run.model.clone()))
    }

    /// A joined turn repeats its reply from the start: drop what is shown the first time it does.
    fn clear_stale_reply(&mut self, id: &str, thought: bool) {
        if self
            .chat
            .turn
            .chat_mut(id)
            .is_some_and(|machine| machine.take_stale(thought))
        {
            // A long turn loses its oldest lines: the rebuilt reply says so.
            let cut = !thought && self.hosted_slot(id).is_some_and(|slot| slot.truncated());
            self.with_stream_msg(id, |msg| {
                if thought {
                    msg.thought.clear();
                } else {
                    msg.text.clear();
                    msg.rounds.clear();
                    if cut {
                        msg.text = lumen_i18n::tr("chat_agents.detached.truncated");
                        msg.text.push_str("\n\n");
                        msg.lead = None;
                    }
                }
            });
        }
    }

    /// Keep a change the running turn reported. A replay of a joined turn repeats the ones the
    /// run that left already put in a checkpoint: those are skipped.
    fn apply_file_change(&mut self, id: &str, change: lumen_provider::FileChange) {
        if !self.change_already_kept(id, &change) {
            self.evidence_file(id, &change);
            self.checkpoint_record_change(id, change);
        }
    }

    fn change_already_kept(&self, id: &str, change: &lumen_provider::FileChange) -> bool {
        let Some(message) = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .filter(|run| run.joined)
            .map(|run| run.message)
        else {
            return false;
        };
        self.turn_checkpoint(id, message)
            .map(|turn| turn.id)
            .and_then(|turn| self.turn_file_texts(turn, &change.path))
            .is_some_and(|(_, after)| same_text(&after, change.after.bytes()))
    }

    fn apply_tool_event(&mut self, id: &str, tool: ToolActivity, buffered: usize) {
        if tool.kind() == ToolKind::Todo {
            self.invalidate_todos();
        }
        if tool.status == ToolStatus::Done && tool.kind() == ToolKind::Edit {
            self.code.diag.auto_pending = true;
        }
        // A replay of a joined turn repeats the calls the run that left already ended, and
        // the ledger has them.
        let kept = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .is_some_and(|run| run.ended_calls.contains(&tool.id));
        let mut ended = None;
        self.with_stream_msg(id, |msg| {
            if msg.tools.is_empty() {
                let lead = msg.text.len() + buffered;
                msg.lead = (lead > 0).then_some(lead);
            }
            let row = record_tool(&mut msg.tools, tool);
            ended = msg.tools.get(row).filter(|_| !kept).cloned();
        });
        if let Some(note) = ended {
            self.evidence_tool(id, &note);
        }
    }

    /// Replace the pinned pending placeholder with the summary the compactor produced. Without
    /// one (the chat was rewound or deleted meanwhile) nothing is written: another row would
    /// lose what it holds.
    pub(crate) fn apply_compacted(&mut self, id: &str, summary: String) {
        if let Some(session) = self
            .chats
            .session_position(id)
            .and_then(|index| self.chats.sessions.get_mut(index))
            && let Some(at) = crate::chat_compact::pending_at(&session.messages)
        {
            session.messages[at].text = summary;
            session.updated = now_secs();
        }
        self.turn_status(
            id,
            StatusMessage::info(lumen_i18n::tr("state.msg.compacted_context")),
        );
    }

    /// A turn that ended leaves no compaction to fill its placeholder. True when one was left.
    pub(crate) fn retire_pending_summaries(&mut self, id: &str) -> bool {
        let Some(session) = self
            .chats
            .session_position(id)
            .and_then(|index| self.chats.sessions.get_mut(index))
        else {
            return false;
        };
        let any = crate::chat_compact::retire_pending(&mut session.messages);
        if any {
            session.updated = now_secs();
        }
        any
    }

    /// Add `usage` to the reply at `slot`, priced for the provider and model that were asked.
    /// `routed` marks a model other than the turn's own, which `asked` then names.
    #[allow(
        clippy::too_many_arguments,
        reason = "the four usage counts are one event's fields"
    )]
    fn apply_usage_event(
        &mut self,
        id: &str,
        slot: Option<(usize, usize)>,
        asked: Option<(String, String)>,
        routed: Option<lumen_provider::Purpose>,
        input_tokens: u64,
        output_tokens: u64,
        cached_input_tokens: u64,
        cost_usd: f64,
    ) {
        let total = input_tokens.saturating_add(output_tokens);
        let model = asked
            .as_ref()
            .map_or_else(|| self.models.model.clone(), |(_, model)| model.clone());
        let provider = asked.as_ref().map_or_else(
            || self.models.provider.clone(),
            |(provider, _)| provider.clone(),
        );
        let priced = if cost_usd > 0.0 {
            cost_usd
        } else {
            asked
                .and_then(|(provider, model)| self.models.providers.find(&provider, &model))
                .or_else(|| self.selected_model())
                .map_or(0.0, |model| {
                    model.model_info().pricing.cost_usd(
                        input_tokens,
                        cached_input_tokens,
                        output_tokens,
                    )
                })
        };
        self.count_spend(total, priced);
        let written = self.take_cache_write(id);
        if let Some(msg) = self.msg_at(slot) {
            msg.tokens = msg.tokens.saturating_add(total);
            msg.cached_tokens = msg.cached_tokens.saturating_add(cached_input_tokens);
            msg.cost_usd += priced;
            crate::cost::add_detail(msg, output_tokens, routed);
        }
        self.spend_warn(id);
        self.record_usage_as(
            id,
            routed.map(|_| model.as_str()),
            input_tokens,
            output_tokens,
            cached_input_tokens,
            priced,
        );
        self.evidence_usage(
            id,
            &model,
            routed.map_or("turn", lumen_provider::Purpose::as_str),
            input_tokens,
            output_tokens,
            cached_input_tokens,
            written,
            priced,
        );
        // The estimate it calibrates against is the context of the chat on screen; another
        // model's request says nothing about it. A turn that called tools sent several requests
        // and reports their sum, and an agent adds a context of its own: neither says what this
        // chat's prompt measures.
        let one_request = self.msg_at(slot).is_some_and(|msg| msg.tools.is_empty())
            && !lumen_provider::provider_traits(&provider).external_agent;
        if routed.is_none() && one_request && self.session_on_screen(id) {
            self.record_token_calibration(input_tokens);
        }
    }

    fn apply_turn_text(&mut self, id: &str, drain: &TurnDrain, elapsed: u32) {
        if drain.thought.is_empty() && drain.delta.is_empty() {
            return;
        }
        self.with_stream_msg(id, |msg| {
            if !drain.thought.is_empty() {
                if !msg.thought.is_empty() {
                    msg.thought.push('\n');
                }
                msg.thought.push_str(&drain.thought);
            }
            if !drain.delta.is_empty() {
                msg.text.push_str(&drain.delta);
            }
            if msg.thought_secs.is_none() {
                msg.thought_secs = Some(elapsed);
            }
        });
    }

    fn apply_turn_error(&mut self, id: &str, error: &Failure, elapsed: u32) -> StatusMessage {
        // The provider that ran the turn, which need not be the one selected now.
        let agent = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .and_then(|run| self.models.providers.find(&run.provider, &run.model))
            .map_or_else(
                || self.provider_agent_label(),
                |spec| spec.provider_label.clone(),
            );
        let shown = crate::errors::friendly_error(error, &agent);
        self.note_usage_limit(id, &agent, error);
        let failed_on = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .filter(|run| !run.provider.is_empty())
            .map(|run| {
                Box::new(lumen_core::session::FailedOn {
                    provider: run.provider.clone(),
                    model: run.model.clone(),
                })
            });
        self.with_stream_msg(id, |msg| {
            if msg.text.trim().is_empty() {
                msg.text = shown;
            } else {
                msg.text.push_str("\n\n");
                msg.text.push_str(&shown);
            }
            msg.error = true;
            msg.failed_on = failed_on;
            // "Thought for Ns" only when the model actually produced reasoning.
            if msg.thought_secs.is_none() && !msg.thought.is_empty() {
                msg.thought_secs = Some(elapsed);
            }
            msg.worked_secs = Some(elapsed);
        });
        StatusMessage::error(lumen_i18n::tr_args(
            "state.msg.error_arg0",
            &[(
                "arg0",
                // Localized before shortening: a cut message matches no template.
                lumen_i18n::Arg::Str(&shorten(
                    &lumen_i18n::error_text::localize(&error.message),
                    60,
                )),
            )],
        ))
    }

    fn apply_turn_done(&mut self, id: &str, text: String, elapsed: u32) -> StatusMessage {
        self.with_stream_msg(id, |msg| {
            if msg.text.trim().is_empty() && !text.is_empty() {
                msg.text = text;
            }
            if msg.thought_secs.is_none() {
                msg.thought_secs = Some(elapsed);
            }
            msg.worked_secs = Some(elapsed);
        });
        StatusMessage::ready()
    }

    /// Close the turn: release the streaming slot, persist, and raise the "turn complete" notice
    /// when it ended well.
    fn finish_turn(&mut self, id: &str, outcome: Result<(), String>, turn_ok: bool, body: &str) {
        let Some(run) = self
            .chat
            .turn
            .chat_mut(id)
            .and_then(|machine| machine.finish(outcome))
        else {
            return;
        };
        self.forget_held_turn(id);
        self.retire_pending_summaries(id);
        self.checkpoint_commit_turn(id);
        self.scm_reread_turn_scope();
        self.flush_agent_sessions();
        // Keep what this turn learned about its agent's models, commands and window.
        self.refresh_model_catalog();
        let turn_session = self
            .chats
            .session_position(id)
            .and_then(|index| self.chats.sessions.get(index))
            .map(|session| (session.id.clone(), session.title.clone()));
        let turn_cwd = run.cwd;
        self.announce_pending_hooks();
        self.save();
        if turn_ok && let Some((session_id, session_title)) = turn_session.as_ref() {
            self.complete_attention_in(
                session_id,
                &turn_cwd,
                &lumen_i18n::tr_args(
                    "state.msg.turn_complete_title",
                    &[(
                        "title",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(shorten(session_title, 42)),
                        )),
                    )],
                ),
                body,
                "turn",
            );
            self.save();
        } else if !turn_ok {
            let title = turn_session.as_ref().map_or_else(
                || lumen_i18n::tr("state.msg.turn_failed"),
                |(_, session_title)| {
                    lumen_i18n::tr_args(
                        "state.msg.turn_failed_title",
                        &[(
                            "title",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(shorten(session_title, 42)),
                            )),
                        )],
                    )
                },
            );
            let session_id = turn_session.map(|(id, _)| id).unwrap_or_default();
            self.record_error_in(&session_id, &turn_cwd, &title, body);
            self.save();
        }
    }
}

/// Whether a file holding `bytes` holds the text `recorded` of a checkpoint.
fn same_text(recorded: &str, bytes: Option<&[u8]>) -> bool {
    bytes
        .and_then(|bytes| lumen_common::text_encoding::decode(bytes).ok())
        .is_some_and(|(text, _)| text == recorded)
}

/// Add a tool event to a message's rows. A call that has an id updates its own row; one without
/// is matched by name and arguments.
fn record_tool(tools: &mut Vec<ToolNote>, tool: ToolActivity) -> usize {
    let existing = tools.iter().position(|row| {
        if tool.id.is_empty() {
            row.id.is_empty() && row.name == tool.name && row.detail == tool.detail
        } else {
            row.id == tool.id
        }
    });
    if let Some((index, row)) = existing.and_then(|index| Some((index, tools.get_mut(index)?))) {
        row.status = tool.status.to_string();
        // Arguments arrive while the call runs; a finished event's detail only previews the
        // result, so it never replaces them.
        if !tool.detail.is_empty() && (row.detail.is_empty() || tool.status == ToolStatus::Running)
        {
            row.detail = tool.detail;
        }
        if !tool.result.is_empty() {
            row.result = tool.result;
        }
        index
    } else {
        tools.push(ToolNote {
            id: tool.id,
            parent: tool.parent,
            name: tool.name,
            detail: tool.detail,
            status: tool.status.to_string(),
            result: tool.result,
        });
        tools.len() - 1
    }
}

#[cfg(test)]
mod tool_row_tests {
    use super::*;

    fn event(id: &str, parent: &str, detail: &str, status: ToolStatus) -> ToolActivity {
        ToolActivity {
            id: id.to_owned(),
            parent: parent.to_owned(),
            name: "Read".to_owned(),
            detail: detail.to_owned(),
            status,
            result: String::new(),
        }
    }

    #[test]
    fn a_replayed_change_to_a_marked_file_matches_its_recorded_text() {
        use lumen_common::text_encoding::{Encoding, encode};
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let bytes = encode("two\n", encoding);
            assert!(same_text("two\n", Some(&bytes)), "{encoding:?}");
            assert!(!same_text("one\n", Some(&bytes)), "{encoding:?}");
        }
        assert!(!same_text("", None));
    }

    #[test]
    fn a_call_keeps_one_row_under_its_parent_from_start_to_finish() {
        let mut rows = Vec::new();
        record_tool(&mut rows, event("a", "task", "", ToolStatus::Running));
        record_tool(&mut rows, event("a", "task", "a.rs", ToolStatus::Running));
        record_tool(&mut rows, event("a", "task", "fn main", ToolStatus::Done));
        // The same arguments in another call are another row.
        record_tool(&mut rows, event("b", "", "a.rs", ToolStatus::Running));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (
                rows[0].detail.as_str(),
                rows[0].status.as_str(),
                rows[0].parent.as_str()
            ),
            ("a.rs", "done", "task")
        );
    }
}
