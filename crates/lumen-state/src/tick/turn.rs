//! Draining a chat turn's provider events into the streaming message.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use lumen_core::session::ToolStatus;
use lumen_core::timeutil::now_secs;
use lumen_provider::{ChatEvent, ToolActivity};

use crate::State;
use crate::approvals::MAIN_TURN_OWNER;
use crate::model::ToolNote;
use crate::status::StatusMessage;
use crate::util::shorten;

/// What one tick learned from the turn's channel. Status, tool and usage events are applied as they
/// arrive; text is batched so the streaming message is touched once per tick.
#[derive(Default)]
struct TurnDrain {
    changed: bool,
    finished: bool,
    thought: String,
    delta: String,
    done: Option<String>,
    error: Option<String>,
}

impl State {
    /// Follow the approval gate, apply every event the provider queued since the last tick and
    /// wind down a stopped turn. True when anything changed.
    pub(super) fn poll_turn_events(&mut self) -> bool {
        let waiting = self.approval.gate.has_pending(MAIN_TURN_OWNER);
        let parked = self.turn.sync_approval(waiting);
        if !self.turn.busy() {
            return self.turn.poll_stopping(self.store.clock.now()) || parked;
        }
        let parked = self.turn.tick_second(Instant::now()) || parked;
        let Some(rx) = self.turn.take_rx() else {
            return parked;
        };
        let drain = self.drain_turn_events(&rx);
        if drain.changed {
            self.turn.provider_spoke();
        }
        let elapsed = self.elapsed_secs();
        self.apply_turn_text(&drain, elapsed);
        let outcome = drain.error.clone().map_or(Ok(()), Err);
        let turn_ok = drain.error.is_none() && drain.done.is_some();
        let goal_reply = drain.done.clone().filter(|_| turn_ok);
        if let Some(error) = drain.error {
            self.apply_turn_error(&error, elapsed);
        } else if let Some(text) = drain.done {
            self.apply_turn_done(text, elapsed);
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
            self.finish_turn(outcome, turn_ok);
        } else {
            self.turn.restore_rx(rx);
        }
        drain.changed || parked
    }

    /// What a running turn is doing: whole seconds so far and the step in progress (the tool
    /// call that is running, `name detail`), if any.
    pub fn turn_activity(&self) -> Option<(u64, Option<String>)> {
        if !self.turn.busy() {
            return None;
        }
        let secs = self.store.clock.since(self.turn.started()?).as_secs();
        let step = self
            .turn
            .slot()
            .and_then(|(session, message)| self.sessions.get(session)?.messages.get(message))
            .and_then(|msg| {
                msg.tools
                    .iter()
                    .rev()
                    .find(|tool| tool.status == ToolStatus::Running.to_string())
            })
            .map(|tool| {
                let detail = tool.detail.lines().next().unwrap_or_default();
                shorten(format!("{} {detail}", tool.name).trim(), 100)
            });
        Some((secs, step))
    }

    fn drain_turn_events(&mut self, rx: &Receiver<ChatEvent>) -> TurnDrain {
        let mut drain = TurnDrain::default();
        loop {
            match rx.try_recv() {
                Ok(ChatEvent::Status(status)) => {
                    self.status = StatusMessage::from(status);
                    drain.changed = true;
                }
                Ok(ChatEvent::Thought(thought)) => {
                    if !drain.thought.is_empty() {
                        drain.thought.push('\n');
                    }
                    drain.thought.push_str(&thought);
                    self.status = StatusMessage::info(crate::i18n::tr("state.msg.thinking"));
                    drain.changed = true;
                }
                Ok(ChatEvent::Delta(delta)) => {
                    drain.delta.push_str(&delta);
                    self.status = StatusMessage::info(crate::i18n::tr("state.msg.streaming"));
                    drain.changed = true;
                }
                Ok(ChatEvent::Tool(tool)) => {
                    self.apply_tool_event(tool);
                    drain.changed = true;
                }
                Ok(ChatEvent::FileChange(change)) => {
                    self.checkpoint_record_change(change);
                    drain.changed = true;
                }
                Ok(ChatEvent::ResponseHeaders(headers)) => {
                    self.record_provider_headers(headers);
                    drain.changed = true;
                }
                Ok(ChatEvent::Compacted { summary }) => {
                    self.apply_compacted(summary);
                    drain.changed = true;
                }
                Ok(ChatEvent::Usage {
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                }) => {
                    self.apply_usage_event(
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
                    drain.error = Some(crate::i18n::tr(
                        "korean.msg.provider_ended_without_a_response",
                    ));
                    drain.finished = true;
                    drain.changed = true;
                    break;
                }
            }
        }
        drain
    }

    fn apply_tool_event(&mut self, tool: ToolActivity) {
        if tool.name == "todo" {
            self.invalidate_todos();
        }
        if tool.status == ToolStatus::Done
            && matches!(
                tool.name.as_str(),
                "write_file" | "replace_in_file" | "apply_patch" | "edit"
            )
        {
            self.diag.auto_pending = true;
        }
        self.with_stream_msg(|msg| record_tool(&mut msg.tools, tool));
    }

    /// Replace the pinned pending placeholder with the summary the compactor produced.
    fn apply_compacted(&mut self, summary: String) {
        let session_index = self
            .turn
            .slot()
            .map(|(index, _)| index)
            .unwrap_or_else(|| self.active_index());
        if let Some(session) = self.sessions.get_mut(session_index) {
            let target = session
                .messages
                .iter()
                .position(crate::chat_compact::is_pending_summary)
                .or_else(|| {
                    session.messages.iter().position(|msg| {
                        msg.role == crate::model::RoleKind::System
                            && crate::model::is_compact_summary(&msg.text)
                    })
                });
            if let Some(index) = target {
                session.messages[index].text = summary;
                session.updated = now_secs();
            }
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.compacted_context"));
    }

    fn apply_usage_event(
        &mut self,
        input_tokens: u64,
        output_tokens: u64,
        cached_input_tokens: u64,
        cost_usd: f64,
    ) {
        let total = input_tokens.saturating_add(output_tokens);
        let priced = if cost_usd > 0.0 {
            cost_usd
        } else {
            self.selected_model().map_or(0.0, |model| {
                model.model_info().pricing.cost_usd(
                    input_tokens,
                    cached_input_tokens,
                    output_tokens,
                )
            })
        };
        self.total_tokens = self.total_tokens.saturating_add(total);
        self.total_cost += priced;
        self.with_stream_msg(|msg| {
            msg.tokens = msg.tokens.saturating_add(total);
            msg.cached_tokens = msg.cached_tokens.saturating_add(cached_input_tokens);
            msg.cost_usd += priced;
        });
        self.record_usage_event(input_tokens, output_tokens, cached_input_tokens, priced);
        self.record_token_calibration(input_tokens);
    }

    fn apply_turn_text(&mut self, drain: &TurnDrain, elapsed: u32) {
        if drain.thought.is_empty() && drain.delta.is_empty() {
            return;
        }
        self.with_stream_msg(|msg| {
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

    fn apply_turn_error(&mut self, error: &str, elapsed: u32) {
        let shown = crate::errors::friendly_error(error, &self.provider_agent_label());
        self.note_usage_limit(error);
        self.with_stream_msg(|msg| {
            if msg.text.trim().is_empty() {
                msg.text = shown;
            } else {
                msg.text.push_str("\n\n");
                msg.text.push_str(&shown);
            }
            msg.error = true;
            // "Thought for Ns" only when the model actually produced reasoning.
            if msg.thought_secs.is_none() && !msg.thought.is_empty() {
                msg.thought_secs = Some(elapsed);
            }
            msg.worked_secs = Some(elapsed);
        });
        self.status = StatusMessage::error(crate::i18n::tr_args(
            "state.msg.error_arg0",
            &[(
                "arg0",
                // Localized before shortening: a cut message matches no template.
                crate::i18n::Arg::Str(&shorten(&crate::error_text::localize(error), 60)),
            )],
        ));
    }

    fn apply_turn_done(&mut self, text: String, elapsed: u32) {
        self.with_stream_msg(|msg| {
            if msg.text.trim().is_empty() && !text.is_empty() {
                msg.text = text;
            }
            if msg.thought_secs.is_none() {
                msg.thought_secs = Some(elapsed);
            }
            msg.worked_secs = Some(elapsed);
        });
        self.status = StatusMessage::ready();
    }

    /// Close the turn: release the streaming slot, persist, and raise the "turn complete" notice
    /// when it ended well.
    fn finish_turn(&mut self, outcome: Result<(), String>, turn_ok: bool) {
        let Some(run) = self.turn.finish(outcome) else {
            return;
        };
        self.checkpoint_commit_turn();
        self.scm_reread_turn_scope();
        self.flush_agent_sessions();
        // Keep what this turn learned about its agent's models, commands and window.
        self.refresh_model_catalog();
        let turn_session = run
            .slot
            .and_then(|(session_index, _)| self.sessions.get(session_index))
            .map(|session| (session.id.clone(), session.title.clone()));
        let turn_cwd = run.cwd;
        let body = shorten(&self.status, 120);
        self.announce_pending_hooks();
        self.save();
        if turn_ok && let Some((session_id, session_title)) = turn_session.as_ref() {
            self.complete_attention_in(
                session_id,
                &turn_cwd,
                &crate::i18n::tr_args(
                    "state.msg.turn_complete_title",
                    &[(
                        "title",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(shorten(session_title, 42)),
                        )),
                    )],
                ),
                &body,
                "turn",
            );
            self.save();
        } else if !turn_ok {
            let title = turn_session.as_ref().map_or_else(
                || crate::i18n::tr("state.msg.turn_failed"),
                |(_, session_title)| {
                    crate::i18n::tr_args(
                        "state.msg.turn_failed_title",
                        &[(
                            "title",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(shorten(session_title, 42)),
                            )),
                        )],
                    )
                },
            );
            let session_id = turn_session.map(|(id, _)| id).unwrap_or_default();
            self.record_error_in(&session_id, &turn_cwd, &title, &body);
            self.save();
        }
    }
}

/// Add a tool event to a message's rows. A call that has an id updates its own row; one without
/// is matched by name and arguments.
fn record_tool(tools: &mut Vec<ToolNote>, tool: ToolActivity) {
    let existing = tools.iter_mut().find(|row| {
        if tool.id.is_empty() {
            row.id.is_empty() && row.name == tool.name && row.detail == tool.detail
        } else {
            row.id == tool.id
        }
    });
    if let Some(row) = existing {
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
    } else {
        tools.push(ToolNote {
            id: tool.id,
            parent: tool.parent,
            name: tool.name,
            detail: tool.detail,
            status: tool.status.to_string(),
            result: tool.result,
        });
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
