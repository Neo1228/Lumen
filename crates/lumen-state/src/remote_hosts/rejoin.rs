//! What a remote turn keeps when its link drops: the answers the host has not confirmed, and
//! when to reach the turn again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use lumen_provider::{ApprovalDecision, ApprovalHook, ApprovalRequest, Withdrawal};
use serde_json::Value;

use super::{RemoteLink, backoff};

/// Answers sent to the host and not yet closed by it: the `approve` or `deny` request of each.
pub(super) type Answers = BTreeMap<u64, (&'static str, Value)>;

/// A card's approval id and what the user chose.
type Decided = (u64, ApprovalDecision);

/// The host's open approvals of one turn, across the connections that follow it.
pub(super) struct Asks {
    /// Raises each card on a thread of its own, so the link is read while it is up. Without it
    /// the caller's hook answers in line.
    hook: Option<ApprovalHook>,
    /// Cards on screen.
    waiting: BTreeMap<u64, Withdrawal>,
    /// Kept until the host closes them: the link an answer went over may have been dead.
    answered: Answers,
    /// Requests with a file no card draws: a yes to one says it was given without viewing.
    unseen: BTreeSet<u64>,
    decided: (Sender<Decided>, Receiver<Decided>),
}

impl Asks {
    pub(super) fn new(hook: Option<ApprovalHook>, answered: Answers) -> Self {
        Self {
            hook,
            waiting: BTreeMap::new(),
            answered,
            unseen: BTreeSet::new(),
            // Unbounded: one decision per approval card.
            decided: mpsc::channel(),
        }
    }

    /// Send the unconfirmed answers again, on a connection that just attached.
    pub(super) fn resend(&self, link: &mut RemoteLink) {
        for (op, body) in self.answered.values() {
            let _ = link.send(op, body.clone());
        }
    }

    /// The host asks for approval `id`; `inline` answers when there is no card thread.
    pub(super) fn ask(
        &mut self,
        link: &mut RemoteLink,
        id: u64,
        mut request: ApprovalRequest,
        inline: &dyn Fn(ApprovalRequest) -> ApprovalDecision,
        cancel: &AtomicBool,
    ) {
        if let Some((op, body)) = self.answered.get(&id) {
            let _ = link.send(op, body.clone());
            return;
        }
        if self.waiting.contains_key(&id) {
            return;
        }
        self.note_unseen(id, &request);
        let Some(hook) = self.hook.as_ref().map(Arc::clone) else {
            let decision = inline(request);
            self.answer(link, id, &decision, cancel);
            return;
        };
        let mark = Withdrawal::default();
        request.context.withdrawn = Some(mark.clone());
        self.waiting.insert(id, mark);
        let decided = self.decided.0.clone();
        std::thread::spawn(lumen_i18n::inherit(move || {
            let decision = hook(request);
            let _ = decided.send((id, decision));
        }));
    }

    fn note_unseen(&mut self, id: u64, request: &ApprovalRequest) {
        if request
            .preview
            .as_ref()
            .and_then(|preview| preview.complete())
            .is_some_and(|preview| preview.files.iter().any(|file| file.unseen.is_some()))
        {
            self.unseen.insert(id);
        }
    }

    /// The request that answers `id`. The card here lets one with a file it cannot draw through
    /// only after its own acknowledgement, which the host is told of.
    fn reply_to(&self, id: u64, decision: &ApprovalDecision) -> (&'static str, Value) {
        let (op, mut body) = super::chat::decision_request(id, decision);
        if decision.is_approved() && self.unseen.contains(&id) {
            body["without_viewing"] = true.into();
        }
        (op, body)
    }

    /// Send what the user decided since the last look.
    pub(super) fn collect(&mut self, link: &mut RemoteLink, cancel: &AtomicBool) {
        while let Ok((id, decision)) = self.decided.1.try_recv() {
            // A card the host closed meanwhile has nobody waiting for its answer.
            if self.waiting.remove(&id).is_some() {
                self.answer(link, id, &decision, cancel);
            }
        }
    }

    fn answer(
        &mut self,
        link: &mut RemoteLink,
        id: u64,
        decision: &ApprovalDecision,
        cancel: &AtomicBool,
    ) {
        // Stop answers every card with a denial; its `stop` request ends the turn.
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let (op, body) = self.reply_to(id, decision);
        let _ = link.send(op, body.clone());
        self.answered.insert(id, (op, body));
    }

    /// The host is done with `id`: answered here, elsewhere, or given up on.
    pub(super) fn close(&mut self, id: u64) {
        if let Some(mark) = self.waiting.remove(&id) {
            mark.withdraw();
        }
        self.answered.remove(&id);
    }

    /// Take down the cards still up, and hand back what the host has not confirmed.
    pub(super) fn finish(mut self) -> Answers {
        for mark in std::mem::take(&mut self.waiting).into_values() {
            mark.withdraw();
        }
        self.answered
    }
}

/// A turn being reached again: its link is opened before anything on screen changes.
#[derive(Debug)]
pub(super) struct Joining {
    pub turn: String,
    pub session: String,
    pub link: Receiver<Result<RemoteLink, String>>,
}

/// What outlives the worker of a remote turn, by the host's id of the turn.
#[derive(Debug, Default)]
pub(super) struct TurnMemory {
    pub answers: BTreeMap<String, Answers>,
    pub joining: Option<Joining>,
    /// Turns that could not be reached: when to try again, and how often that failed.
    pub retry: BTreeMap<String, (Instant, u32)>,
}

impl TurnMemory {
    /// `turn` was not reached: wait longer each time before the next try.
    pub(super) fn later(&mut self, turn: &str) {
        let failed = self.retry.get(turn).map_or(0, |(_, failed)| *failed);
        self.retry.insert(
            turn.to_owned(),
            (Instant::now() + backoff(failed), failed.saturating_add(1)),
        );
    }

    /// Whether `turn` may be tried now.
    pub(super) fn due(&self, turn: &str) -> bool {
        self.retry
            .get(turn)
            .is_none_or(|(at, _)| *at <= Instant::now())
    }

    /// The turn ended: nothing is left to deliver or retry.
    pub(super) fn forget(&mut self, turn: &str) {
        self.answers.remove(turn);
        self.retry.remove(turn);
    }
}

#[cfg(test)]
mod unseen_tests {
    use lumen_provider::{ApprovalPreview, ChangeKind, PreviewFile, Unseen, UnseenWhy};

    use super::*;

    #[test]
    fn a_yes_relayed_for_unviewed_content_says_so() {
        let mut request = ApprovalRequest::tool("write_file", "write_file logo.png");
        request.preview = Some(ApprovalPreview {
            files: vec![PreviewFile {
                path: "logo.png".into(),
                kind: ChangeKind::Modified,
                base_hash: None,
                added: 0,
                removed: 0,
                hunks: Vec::new(),
                unseen: Some(Box::new(Unseen {
                    why: UnseenWhy::Binary,
                    media: "image/png".into(),
                    before: None,
                    after: None,
                })),
            }],
            ..Default::default()
        });
        let mut asks = Asks::new(None, Answers::new());
        asks.note_unseen(9, &request);
        asks.note_unseen(10, &ApprovalRequest::tool("run_command", "ls"));

        let said = |id, decision| asks.reply_to(id, &decision).1["without_viewing"] == true;
        assert!(said(9, ApprovalDecision::Approve));
        assert!(!said(9, ApprovalDecision::Deny));
        assert!(!said(10, ApprovalDecision::Approve));
    }
}
