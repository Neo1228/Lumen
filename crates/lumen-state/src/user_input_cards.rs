//! The secret and manual-step cards of the built-in agent: the masked field, sending its value
//! to the waiting call, and the values a paired phone sends.

use lumen_common::secrets::Secret;
use lumen_provider::{ApprovalDecision, ApprovalKind, SecretAsk};

use crate::State;
use crate::status::StatusMessage;

/// Character the field shows instead of each typed character.
const MASK_CHAR: char = '•';

/// What the value becomes after the masked field showed `shown`: masks at either end stand for
/// the characters kept there, everything between them was just typed or pasted.
fn edited(value: &str, shown: &str) -> String {
    let count = value.chars().count();
    let shown_count = shown.chars().count();
    let head = shown
        .chars()
        .take_while(|ch| *ch == MASK_CHAR)
        .count()
        .min(count);
    let tail = shown
        .chars()
        .rev()
        .take_while(|ch| *ch == MASK_CHAR)
        .count()
        .min(count - head)
        .min(shown_count - head);
    let typed = shown.chars().skip(head).take(shown_count - head - tail);
    value
        .chars()
        .take(head)
        .chain(typed)
        .chain(value.chars().skip(count - tail))
        .collect()
}

/// The fewest characters a secret needs: shorter ones cannot be masked in output.
pub const MIN_SECRET_CHARS: usize = 4;

/// Key of the masked field of request `id`.
#[must_use]
pub fn secret_field_key(id: u64) -> String {
    format!("approval.secret.{id}")
}

impl State {
    /// This session cannot take a typed secret: every request for one is answered with `why`.
    pub fn refuse_secrets(&self, why: &'static str) {
        let _ = self.chat.approval.gate.no_secrets.set(why);
    }

    /// What secret card `id` asks for; `None` when it is not one.
    #[must_use]
    pub fn approval_secret(&self, id: u64) -> Option<SecretAsk> {
        match self.chat.approval.gate.extra(id).kind {
            ApprovalKind::Secret(ask) => Some(ask),
            _ => None,
        }
    }

    /// The instructions of manual-step card `id`; `None` when it is not one.
    #[must_use]
    pub fn approval_step(&self, id: u64) -> Option<String> {
        match self.chat.approval.gate.extra(id).kind {
            ApprovalKind::ManualStep { instructions } => Some(instructions),
            _ => None,
        }
    }

    fn typed_secret(&self, id: u64) -> &str {
        self.chat
            .approval
            .ui
            .secret
            .as_ref()
            .filter(|(typed_for, _)| *typed_for == id)
            .map_or("", |(_, value)| value.expose())
    }

    /// Text of the masked field of card `id`: one mask per typed character.
    #[must_use]
    pub fn secret_field_shown(&self, id: u64) -> String {
        self.typed_secret(id).chars().map(|_| MASK_CHAR).collect()
    }

    /// The masked field of card `id` now shows `shown`.
    pub fn secret_field_edit(&mut self, id: u64, shown: &str) {
        let value = Secret::new(edited(self.typed_secret(id), shown));
        self.chat.approval.ui.secret = Some((id, value));
    }

    /// Send the typed value to the waiting call.
    pub fn secret_submit(&mut self, id: u64) {
        let value = Secret::new(self.typed_secret(id));
        self.provide_secret(id, value);
    }

    /// Answer secret card `id` with `value`, from the field or from a paired phone.
    pub fn provide_secret(&mut self, id: u64, value: Secret) {
        let Some(ask) = self.approval_secret(id) else {
            self.status = StatusMessage::info(crate::i18n::tr("chat_agents.approval.gone"));
            return;
        };
        if value.expose().chars().count() < MIN_SECRET_CHARS {
            self.status = StatusMessage::info(crate::i18n::tr("chat_agents.secret.too_short"));
            return;
        }
        ask.slot.fill(value);
        self.decide_approval(id, ApprovalDecision::Approve);
    }

    /// What an answer to card `id` means; `None` when the card stays up. A secret card is only
    /// approved with its value in, and words typed beside it are never sent on: they could be
    /// the secret.
    pub(crate) fn user_input_decision(
        &mut self,
        id: u64,
        decision: ApprovalDecision,
    ) -> Option<ApprovalDecision> {
        let declined = || ApprovalDecision::DenyWith("they declined".to_owned());
        match self.chat.approval.gate.extra(id).kind {
            ApprovalKind::Secret(ask) => {
                if !decision.is_approved() {
                    return Some(declined());
                }
                if ask.slot.is_filled() {
                    return Some(ApprovalDecision::Approve);
                }
                self.status =
                    StatusMessage::info(crate::i18n::tr("chat_agents.secret.enter_first"));
                self.layout.pending_focus_key = Some(secret_field_key(id));
                None
            }
            ApprovalKind::ManualStep { .. } => Some(match decision {
                ApprovalDecision::Deny => declined(),
                other => other,
            }),
            _ => Some(decision),
        }
    }

    /// Forget what was typed for card `id`.
    pub(crate) fn drop_typed_secret(&mut self, id: u64) {
        if self
            .chat
            .approval
            .ui
            .secret
            .as_ref()
            .is_some_and(|(typed_for, _)| *typed_for == id)
        {
            self.chat.approval.ui.secret = None;
        }
    }

    /// Focus the field of a new secret card, offer the pending ones to paired phones and take
    /// what they sent. True when something changed.
    pub(crate) fn poll_secret_cards(&mut self) -> bool {
        let visible = self.visible_approvals().first().map(|item| item.id);
        if let Some(id) = visible
            && self.chat.approval.ui.secret_focused != Some(id)
            && self.approval_secret(id).is_some()
        {
            self.chat.approval.ui.secret_focused = Some(id);
            // A half-typed prompt keeps the keyboard.
            if self.composer.draft.is_empty() {
                self.layout.pending_focus_key = Some(secret_field_key(id));
            }
        }
        let pending: Vec<u64> = self
            .chat
            .approval
            .gate
            .pending()
            .iter()
            .map(|item| item.id)
            .collect();
        // A card that left another way (turn stopped, timed out) takes its typed value with it.
        if let Some((id, _)) = &self.chat.approval.ui.secret
            && !pending.contains(id)
        {
            self.chat.approval.ui.secret = None;
        }
        let asking: Vec<u64> = pending
            .into_iter()
            .filter(|id| self.approval_secret(*id).is_some())
            .collect();
        lumen_companion::pwa::offer_secrets(&self.host.data_dir, &asking);
        let mut changed = false;
        for (id, value) in lumen_companion::pwa::take_secrets(&self.host.data_dir) {
            self.provide_secret(id, value);
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
#[path = "tests/user_input_cards.rs"]
mod tests;
