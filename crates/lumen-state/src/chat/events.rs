use super::*;

pub(super) fn stream_events(
    run: impl FnOnce(&mut dyn FnMut(ChatEvent)) + Send + 'static,
) -> mpsc::Receiver<ChatEvent> {
    let (tx, rx) = mpsc::sync_channel::<ChatEvent>(CHAT_EVENT_QUEUE);
    std::thread::spawn(lumen_i18n::inherit(move || {
        let mut finished = false;
        run(&mut |event: ChatEvent| {
            if matches!(event, ChatEvent::Done { .. } | ChatEvent::Error(_)) {
                finished = true;
            }
            let _ = tx.send(event);
            lumen_core::jobs::notify_completion();
        });
        if !finished {
            let _ = tx.send(ChatEvent::Done {
                text: String::new(),
            });
            lumen_core::jobs::notify_completion();
        }
    }));
    rx
}

/// Shown in place of (or after) the partial answer of a turn that never finished.
pub(crate) const INTERRUPTED_NOTE: &str =
    "The app closed while this response was in progress. Use /retry to send the prompt again.";

pub(crate) fn mark_interrupted(msg: &mut Msg) {
    if msg.text.trim().is_empty() {
        msg.text = lumen_i18n::tr_source(INTERRUPTED_NOTE);
    } else {
        msg.text.push_str("\n\n");
        msg.text.push_str(&lumen_i18n::tr_source(INTERRUPTED_NOTE));
    }
    msg.error = true;
}

pub(super) fn title_from_prompt(raw: &str) -> String {
    let line = raw.lines().next().unwrap_or(NEW_SESSION_TITLE).trim();
    if line.is_empty() {
        "Image".into()
    } else {
        shorten(line, 52)
    }
}

impl State {
    /// Stop the turn of the chat on screen and its subagents. Other chats keep running.
    pub fn stop(&mut self) {
        let id = self.active_session_id();
        self.chat.approval.gate.deny_unowned_turns();
        self.halt_goal_check(&id);
        self.stop_chat_turn(&id);
        // A provider that already ended settles at once; a slow one is waited for in `tick`.
        self.cancel_chat_agents(&id);
        let held = self.chat.turn.queue.iter().any(|pending| pending.held);
        self.status = StatusMessage::success(lumen_i18n::tr(if held {
            "state.msg.stopped_queue_held"
        } else {
            "chat.worker.state.stopped"
        }));
        self.save();
    }

    /// Cancel the turn of chat `id`: its approvals are denied and its queued prompts held.
    pub(crate) fn stop_chat_turn(&mut self, id: &str) {
        // A stopped turn is not one to join again.
        if self.hosted_slot(id).is_some() {
            self.forget_held_turn(id);
        }
        let worked = self.elapsed_secs(id);
        // A prompt for no chat in particular belongs to the one on screen.
        let on_screen = self.session_on_screen(id);
        for pending in &mut self.chat.turn.queue {
            if pending.terminal.is_none()
                && pending
                    .session
                    .as_deref()
                    .map_or(on_screen, |session| session == id)
            {
                pending.held = true;
            }
        }
        let position = self.chats.session_position(id);
        let now = self.store.clock.now();
        let mut stopped_message = None;
        if let Some(machine) = self.chat.turn.chat_mut(id) {
            machine.acknowledge();
            if let Some(run) = machine.current() {
                self.chat.approval.gate.deny_owner(Owner::Turn(run.id));
            }
            stopped_message = machine.request_stop(now).map(|stopped| stopped.message);
        }
        self.chat.approval.last_pending = self.chat.approval.gate.pending_count();
        if let Some(message) = stopped_message
            && let Some(msg) = position
                .and_then(|index| self.chats.sessions.get_mut(index))
                .and_then(|session| session.messages.get_mut(message))
        {
            msg.worked_secs = Some(worked);
            if msg.text.trim().is_empty() {
                msg.text = "_Stopped_".into();
            } else {
                msg.text.push_str("\n\n_Stopped_");
            }
        }
        // A provider that already ended settles here; a slow one settles in `tick`, and its
        // checkpoint stays open until then.
        self.wind_down_turn(id, now);
        self.chat.turn.prune();
        let winding_down = self
            .chat
            .turn
            .chat(id)
            .is_some_and(|machine| machine.kind() == PhaseKind::Stopping);
        if !winding_down {
            self.checkpoint_commit_turn(id);
            self.scm_reread_turn_scope();
        }
        self.flush_agent_sessions();
    }

    /// App exit with turns in flight: keep what already streamed, mark the answers interrupted
    /// (an error row, so the retry action shows) and cancel the provider threads. A turn whose
    /// agent the daemon holds is left running instead, for the next launch to join.
    pub(crate) fn interrupt_turn_for_exit(&mut self) {
        let mut marked = false;
        for id in self.chat.turn.sessions() {
            // A stopped turn's reply is already marked; only what it wrote is still owed.
            let stopping = self
                .chat
                .turn
                .chat(&id)
                .is_some_and(|machine| machine.kind() == PhaseKind::Stopping);
            let hosted = self.hosted_slot(&id);
            // Before the cancel: the driver must not tell a held agent to stop.
            if let Some(slot) = &hosted
                && !stopping
            {
                slot.leave();
            }
            let Some(run) = self.chat.turn.abort(&id) else {
                continue;
            };
            let mut partial = String::new();
            let mut finished = false;
            if let Some(rx) = &run.rx {
                while let Ok(event) = rx.try_recv() {
                    match event {
                        ChatEvent::Delta(delta) if !stopping => partial.push_str(&delta),
                        ChatEvent::FileChange(change) => {
                            self.checkpoint_record_change(&id, change);
                        }
                        ChatEvent::Compacted { summary } => {
                            self.apply_compacted(&id, summary);
                            marked = true;
                        }
                        ChatEvent::Done { .. } => finished = true,
                        _ => {}
                    }
                }
            }
            let kept = !stopping && hosted.as_ref().is_some_and(|slot| slot.held());
            // A held agent that already answered has nothing left to interrupt.
            let answered = finished && hosted.is_some();
            if !kept && let Some(link) = hosted.and_then(|slot| slot.host()) {
                if !answered {
                    link.host.stop(&link.key);
                }
                self.forget_held_turn(&id);
            }
            if !stopping
                && let Some(msg) = self
                    .chats
                    .session_position(&id)
                    .and_then(|index| self.chats.sessions.get_mut(index))
                    .and_then(|session| session.messages.get_mut(run.message))
            {
                msg.text.push_str(&partial);
                if !kept && !answered {
                    mark_interrupted(msg);
                }
                marked = true;
            }
            marked |= self.retire_pending_summaries(&id);
            self.checkpoint_commit_turn(&id);
        }
        self.chat.checkpoints.commit_agents(|_| true);
        // No delete can be taken back once the app is gone.
        self.purge_deleted_chats(false);
        if marked {
            self.save();
        }
    }

    /// After a load: an assistant answer that is still empty belongs to a turn that was cut off
    /// (crash, kill). Mark it so the transcript does not show a prompt with no reply.
    pub(crate) fn repair_interrupted_turns(&mut self, running: &BTreeSet<String>) -> bool {
        let mut changed = false;
        for session in &mut self.chats.sessions {
            // No compaction outlives the process that ran it, a held turn's included: it is
            // done before the agent gets the prompt. Not a change to save by itself, so a
            // second window that only looks does not overwrite a compaction still running.
            crate::chat_compact::retire_pending(&mut session.messages);
            if !running.contains(&session.id)
                && let [.., user, assistant] = session.messages.as_mut_slice()
                && user.role == RoleKind::User
                && assistant.role == RoleKind::Assistant
                && assistant.text.trim().is_empty()
                && !assistant.error
            {
                mark_interrupted(assistant);
                changed = true;
            }
        }
        changed
    }
}
