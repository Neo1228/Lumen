use super::*;

impl State {
    /// Answer the waiting tool call the card shows (the oldest one).
    pub fn decide_pending_approval(&mut self, approve: bool) {
        let pending = self.visible_approvals();
        let Some(id) = pending.first().map(|item| item.id) else {
            return;
        };
        // Enter answers what the card shows, never a request that has only just replaced it.
        if approve && !self.keys_reach("dock", id) {
            self.ask_to_look_again();
            return;
        }
        if approve && self.approval_secret(id).is_some() {
            self.secret_submit(id);
            return;
        }
        // With hunks skipped on the card, Enter allows the rest, as the card's button does.
        if approve && self.chat.approval.ui.denied.contains_key(&id) {
            self.approve_selected_approval(id);
            return;
        }
        let decision = if approve {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        };
        self.decide_approval(id, decision);
    }

    /// Answer request `id` from a control of this computer. Allowing is refused while part of
    /// the request has not been on screen.
    pub fn decide_approval(&mut self, id: u64, decision: ApprovalDecision) {
        let by = self.chat.approval.answering.unwrap_or("local");
        if by == "local" && decision.is_approved() && !self.approval_armed(id) {
            self.ask_to_look_again();
            return;
        }
        if by == "local" && decision.is_approved() && self.approval_unread(id) {
            self.ask_to_read_first(Some(id));
            return;
        }
        self.decide_approval_from(id, decision, by);
    }

    /// [`Self::decide_approval`] for an answer that did not come from this computer's own
    /// windows: `by` (`phone`, `remote`) is kept with it in the evidence ledger. The first
    /// answer decides; a later or repeated one changes nothing, and where a paired phone's tap
    /// got in first, it is the tap that is applied.
    pub fn decide_approval_from(&mut self, id: u64, decision: ApprovalDecision, by: &'static str) {
        if self
            .answer_external(id, decision.is_approved(), by)
            .is_some()
        {
            return;
        }
        let pending = self
            .chat
            .approval
            .gate
            .pending()
            .iter()
            .any(|item| item.id == id);
        let (mut decision, mut by) = (decision, by);
        let mut overtaken = false;
        if pending
            && let Some(first) = lumen_companion::pwa::claim_approval(
                &self.host.data_dir,
                id,
                decision.is_approved(),
                by,
            )
        {
            by = surface(&first.by);
            if first.allowed != decision.is_approved() {
                overtaken = true;
                decision = if first.allowed {
                    ApprovalDecision::Approve
                } else {
                    ApprovalDecision::Deny
                };
            }
        }
        let Some(decision) = self.user_input_decision(id, decision) else {
            // The card stays up: nothing was answered.
            if pending {
                lumen_companion::pwa::release_approval(&self.host.data_dir, id);
            }
            return;
        };
        // "Always" is not offered for a risky call, so no surface may answer it that way.
        let decision =
            if decision == ApprovalDecision::ApproveAlways && self.approval_risk(id).is_some() {
                ApprovalDecision::Approve
            } else {
                decision
            };
        let asked = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let applied = self.chat.approval.gate.decide(id, decision.clone());
        if applied && let Some(asked) = asked {
            self.record_decision(&asked, &decision, by);
            if by != "local" {
                let session = self.approval_session(&asked);
                self.note_card_resolved(&asked, session, decision.is_approved(), by);
            }
        }
        self.chat.approval.last_pending = self.chat.approval.gate.pending_count();
        self.chat.approval.ui.denied.remove(&id);
        self.chat.approval.ui.layouts.remove(&id);
        self.chat.approval.ui.choosing.remove(&id);
        self.chat.approval.ui.replies.remove(&id);
        self.drop_typed_secret(id);
        self.attention.notify.remove_approval_toasts(id);
        self.status = StatusMessage::from(if applied {
            match decision {
                ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => {
                    lumen_i18n::tr("chat_agents.approval.approved")
                }
                ApprovalDecision::Answers(_) => lumen_i18n::tr("chat_agents.approval.answered"),
                ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => {
                    lumen_i18n::tr("chat_agents.approval.denied")
                }
                ApprovalDecision::ApproveHunks(ids) => lumen_i18n::tr_args(
                    "chat_agents.approval.approved_parts",
                    &[("n", lumen_i18n::Arg::Usize(ids.len()))],
                ),
            }
        } else {
            lumen_i18n::tr("chat_agents.approval.gone")
        });
        if overtaken {
            self.status =
                StatusMessage::info(lumen_i18n::tr("surfaces.approval.answered_elsewhere"));
        }
        self.save();
    }

    /// Note an allow or deny on the reply that asked, so the transcript keeps it.
    pub(super) fn record_decision(
        &mut self,
        asked: &PendingApproval,
        decision: &ApprovalDecision,
        by: &str,
    ) {
        let allowed = match decision {
            ApprovalDecision::Approve
            | ApprovalDecision::ApproveAlways
            | ApprovalDecision::ApproveHunks(_) => true,
            ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => false,
            ApprovalDecision::Answers(_) => return,
        };
        let turn_session = match asked.owner {
            Owner::Turn(id) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Owner::Agent(_) => None,
        };
        let slot = turn_session.and_then(|id| self.turn_slot(&id)).or_else(|| {
            let session = self.active_index();
            let last = self
                .chats
                .sessions
                .get(session)?
                .messages
                .len()
                .checked_sub(1)?;
            Some((session, last))
        });
        self.note_decision(slot, asked, allowed);
        if let Some(id) = slot.and_then(|(session, _)| {
            self.chats
                .sessions
                .get(session)
                .map(|session| session.id.clone())
        }) {
            self.evidence_approval_by(&id, &asked.tool, &asked.detail, allowed, Some(by));
        }
    }

    pub(super) fn note_decision(
        &mut self,
        slot: Option<(usize, usize)>,
        asked: &PendingApproval,
        allowed: bool,
    ) {
        if let Some((session, message)) = slot
            && let Some(msg) = self
                .chats
                .sessions
                .get_mut(session)
                .and_then(|session| session.messages.get_mut(message))
        {
            msg.decisions.push(lumen_core::session::Decision {
                tool: asked.tool.clone(),
                // The card showed all of it; the transcript keeps the start.
                detail: first_line(&asked.detail),
                allowed,
                by: None,
            });
        }
    }

    /// Write the calls allowed without asking into their replies and the ledger, each with what
    /// allowed it. True when there were any.
    pub(super) fn record_auto_approvals(&mut self) -> bool {
        let taken = self.chat.approval.gate.take_auto();
        let found = !taken.is_empty();
        for call in taken {
            let Some(session) = self.auto_session(&call) else {
                continue;
            };
            let slot = self.turn_slot(&session).or_else(|| {
                let index = self.chats.session_position(&session)?;
                let last = self.chats.sessions[index].messages.len().checked_sub(1)?;
                Some((index, last))
            });
            self.record_auto_approved_call(&session, slot, &call.tool, &call.detail, call.by);
        }
        found
    }

    /// Add one call that ran without a card to the per-turn list of the reply at `slot` (the
    /// [`Msg::decisions`](lumen_core::session::Msg) rows that name what allowed them) and to the
    /// ledger.
    pub(crate) fn record_auto_approved_call(
        &mut self,
        session: &str,
        slot: Option<(usize, usize)>,
        tool: &str,
        detail: &str,
        by: &str,
    ) {
        let detail = first_line(detail);
        if let Some(msg) = self.msg_at(slot)
            && msg.decisions.iter().filter(|d| d.by.is_some()).count() < AUTO_KEPT_MAX
        {
            msg.decisions.push(lumen_core::session::Decision {
                tool: tool.to_owned(),
                detail: detail.clone(),
                allowed: true,
                by: Some(by.to_owned()),
            });
        }
        self.evidence_approval_by(session, tool, &detail, true, Some(by));
    }

    /// The chat whose call was allowed without asking.
    pub(super) fn auto_session(&self, call: &AutoApproval) -> Option<String> {
        match call.owner {
            Some(Owner::Turn(id)) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Some(Owner::Agent(id)) => self.fleet.chat_of(id).cloned(),
            // One turn at a time writes a folder.
            None => self
                .chat
                .turn
                .running()
                .find(|(_, run)| call.folder.as_ref() == Some(&run.cwd))
                .map(|(session, _)| session.to_owned()),
        }
        .or_else(|| {
            let active = self.active_session_id();
            (!active.is_empty()).then_some(active)
        })
    }

    /// Nobody answered `asked` in time and it was denied: the transcript and the ledger of the
    /// chat that asked say so.
    pub(super) fn record_time_out(&mut self, asked: &PendingApproval) {
        let session = self
            .chat
            .approval
            .asked_in
            .remove(&asked.id)
            .or_else(|| self.approval_session(asked))
            .unwrap_or_else(|| self.active_session_id());
        let slot = self.turn_slot(&session).or_else(|| {
            let index = self
                .chats
                .sessions
                .iter()
                .position(|known| known.id == session)?;
            let last = self.chats.sessions[index].messages.len().checked_sub(1)?;
            Some((index, last))
        });
        self.note_decision(slot, asked, false);
        self.evidence_approval_by(&session, &asked.tool, &asked.detail, false, Some("timeout"));
        let known = (!session.is_empty()).then(|| session.clone());
        self.note_card_resolved(asked, known, false, "timeout");
        self.save();
    }

    /// Write the requests that ran out of time into the ledger. True when there were any.
    pub(super) fn record_time_outs(&mut self) -> bool {
        // The chat of a waiting request, noted while its turn is still known.
        let waiting = self.chat.approval.gate.pending();
        for item in &waiting {
            if !self.chat.approval.asked_in.contains_key(&item.id)
                && let Some(session) = self.approval_session(item)
            {
                self.chat.approval.asked_in.insert(item.id, session);
            }
        }
        let ran_out = self.chat.approval.gate.take_ran_out();
        for item in &ran_out {
            self.record_time_out(item);
        }
        self.chat
            .approval
            .asked_in
            .retain(|id, _| waiting.iter().any(|item| item.id == *id));
        !ran_out.is_empty()
    }
}
