use super::*;

/// The surface an answer came from, as the ledger names it.
pub(crate) fn surface(by: &str) -> &'static str {
    [
        "local",
        "phone",
        "remote",
        "chat",
        "app",
        "coordinator",
        "timeout",
        "cancelled",
    ]
    .into_iter()
    .find(|known| *known == by)
    .unwrap_or("other")
}

/// Allow ordinary file edits, the calls that carry a diff; ask for everything else, and for
/// an edit that deletes a file or touches a secret or a path outside the workspace.
pub(super) fn accept_edits_hook(gate: Arc<ApprovalGate>, owner: Owner) -> ApprovalHook {
    Arc::new(move |request| {
        // Every file is screened; a cut diff with no rest to read is for a person.
        let whole = request.preview.as_ref().and_then(ApprovalPreview::complete);
        // A binary or very large file is for a person: there is nothing to screen.
        let ordinary_edit = request.kind == ApprovalKind::Tool
            && !request.context.explicit
            && whole.is_some_and(|whole| whole.files.iter().all(|file| file.unseen.is_none()))
            && classify_request(&request.tool, &request.detail, whole, &request.context).is_none();
        if ordinary_edit {
            gate.note_auto(Some(owner), None, &request, "accept_edits");
            ApprovalDecision::Approve
        } else {
            gate.request_unless_contained(owner, request)
        }
    })
}

#[derive(Default)]
pub(crate) struct ApprovalUi {
    pub(crate) denied: HashMap<u64, HashSet<String>>,
    pub(crate) layouts: HashMap<u64, bool>,
    /// Diff cards that show a choice for each file and hunk.
    pub(crate) choosing: HashSet<u64>,
    /// Question-card progress per pending request.
    pub(crate) questions: HashMap<u64, crate::agent_backend::QuestionUi>,
    /// Words typed on the reply line of an approval or plan card.
    pub(crate) replies: HashMap<u64, String>,
    /// Long requests being read, and those a card cannot show whole.
    pub(crate) readings: crate::approval_reading::Readings,
    /// A single-choice pick waiting to move its question card on: card id and due time.
    pub(crate) advance: Option<(u64, Instant)>,
    /// What is typed in the masked field, and for which card.
    pub(crate) secret: Option<(u64, lumen_common::secrets::Secret)>,
    /// The secret card whose field was last given the keyboard.
    pub(crate) secret_focused: Option<u64>,
}

impl ApprovalState {
    pub(crate) fn new() -> Self {
        // Unbounded: one short line per hook process that failed.
        let (hook_tx, hook_rx) = std::sync::mpsc::channel();
        Self {
            gate: Arc::new(ApprovalGate::new()),
            last_pending: 0,
            hook_tx,
            hook_rx,
            hooks_running: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            answering: None,
            asked_in: HashMap::new(),
            ui: ApprovalUi::default(),
            agent_sessions: crate::agent_backend::AgentSessions::default(),
        }
    }
}

impl State {
    /// The hook a provider turn gets. Every mode yields a hook (`Auto` installs an explicit
    /// approve-all hook), because a missing hook denies mutating tools. The default mode is `Ask`.
    pub(crate) fn approval_hook(&self, owner: Owner) -> Option<ApprovalHook> {
        self.approval_hook_for(owner, "")
    }

    /// [`Self::approval_hook`] for a turn on `provider`. Built-in and external agent backends
    /// follow the same rules: questions and plan reviews always go to the user, and `Auto`
    /// only approves the tool calls.
    pub(crate) fn approval_hook_for(&self, owner: Owner, _provider: &str) -> Option<ApprovalHook> {
        let gate = Arc::clone(&self.chat.approval.gate);
        gate.data_dir.get_or_init(|| self.host.data_dir.clone());
        if self.models.mode == lumen_provider::HarnessMode::AcceptEdits
            && self.chat.approval_mode == ApprovalMode::Ask
        {
            return Some(accept_edits_hook(gate, owner));
        }
        let unattended = self.chat.unattended;
        Some(match self.chat.approval_mode {
            // A gate hook or a change to a protected file is for a person, also in Auto mode.
            ApprovalMode::Auto => Arc::new(move |request| match request.kind {
                ApprovalKind::Tool if !request.context.explicit => {
                    gate.note_auto(Some(owner), None, &request, "auto_mode");
                    ApprovalDecision::Approve
                }
                _ => gate.request(owner, request),
            }),
            ApprovalMode::Deny => Arc::new(move |request| match request.kind {
                ApprovalKind::Tool => ApprovalDecision::Deny,
                _ if unattended => ApprovalDecision::Deny,
                _ => gate.request(owner, request),
            }),
            ApprovalMode::Ask => {
                Arc::new(move |request| gate.request_unless_contained(owner, request))
            }
        })
    }

    pub(crate) fn poll_companion_approvals(&mut self) -> bool {
        // Before the phone's answers are read: they may name a bot's or a worker's request.
        let mut changed = self.sync_attention();
        changed |= self.orchestration_note_waits();
        changed |= self.record_time_outs();
        changed |= self.record_auto_approvals();
        self.publish_chat_cards();
        // Only answers to this process's requests: another window's stay queued for it.
        let gate = Arc::clone(&self.chat.approval.gate);
        let decisions =
            lumen_companion::pwa::take_approvals_where(&self.host.data_dir, |id| gate.numbered(id));
        // A secret a phone typed answers its card, and the record says the phone did.
        self.chat.approval.answering = Some("phone");
        changed |= self.poll_secret_cards();
        self.chat.approval.answering = None;
        for (id, decision) in decisions {
            if self
                .answer_external(id, decision == "approve", "phone")
                .is_some()
            {
                changed = true;
                continue;
            }
            let pending = self
                .pending_approvals()
                .iter()
                .any(|approval| approval.id == id);
            if !pending {
                self.status = StatusMessage::info(lumen_i18n::tr("chat_agents.approval.gone"));
                changed = true;
                continue;
            }
            let decision = match decision.as_str() {
                "approve" => ApprovalDecision::Approve,
                _ => ApprovalDecision::Deny,
            };
            // A phone sends a secret with its value, never as a bare approval.
            if decision.is_approved() && self.approval_secret(id).is_some() {
                lumen_companion::pwa::release_approval(&self.host.data_dir, id);
                continue;
            }
            self.decide_approval_from(id, decision, "phone");
            changed = true;
        }
        changed
    }
}
