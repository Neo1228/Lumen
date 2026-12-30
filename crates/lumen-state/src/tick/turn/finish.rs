//! The end of a turn: its last text, its error or completion, and the notice.

use lumen_provider::Failure;

use super::TurnDrain;
use crate::State;
use crate::status::StatusMessage;
use crate::util::shorten;

impl State {
    pub(super) fn apply_turn_text(&mut self, id: &str, drain: &TurnDrain, elapsed: u32) {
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

    pub(super) fn apply_turn_error(
        &mut self,
        id: &str,
        error: &Failure,
        elapsed: u32,
    ) -> StatusMessage {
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

    pub(super) fn apply_turn_done(
        &mut self,
        id: &str,
        text: String,
        elapsed: u32,
    ) -> StatusMessage {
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
    pub(super) fn finish_turn(
        &mut self,
        id: &str,
        outcome: Result<(), String>,
        turn_ok: bool,
        body: &str,
    ) {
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
