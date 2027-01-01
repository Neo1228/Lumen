use super::*;

/// Tool-approval gate and plugin-hook completion channel.
pub(crate) struct ApprovalState {
    pub(crate) gate: Arc<ApprovalGate>,
    pub(crate) last_pending: usize,
    pub(crate) hook_tx: std::sync::mpsc::Sender<String>,
    pub(crate) hook_rx: std::sync::mpsc::Receiver<String>,
    pub(crate) hooks_running: Arc<std::sync::atomic::AtomicUsize>,
    /// Who `decide_approval` answers for while a phone's secret is being taken in.
    pub(super) answering: Option<&'static str>,
    /// The chat of each waiting request, for the ledger row of one that runs out of time.
    pub(super) asked_in: HashMap<u64, String>,
    /// Per-approval card UI state: denied hunk ids and diff layout choice.
    pub(crate) ui: ApprovalUi,
    /// Resumable sessions of external agent backends.
    pub(crate) agent_sessions: crate::agent_backend::AgentSessions,
}

impl State {
    /// True when the user toggled hunk `hunk_id` of approval `id` to denied.
    pub fn approval_hunk_denied(&self, id: u64, hunk_id: &str) -> bool {
        self.chat
            .approval
            .ui
            .denied
            .get(&id)
            .is_some_and(|denied| denied.contains(hunk_id))
    }

    /// Mark one preview hunk approved or denied.
    pub fn set_approval_hunk_denied(&mut self, id: u64, hunk_id: &str, denied: bool) {
        let entry = self.chat.approval.ui.denied.entry(id).or_default();
        if denied {
            entry.insert(hunk_id.to_owned());
        } else {
            entry.remove(hunk_id);
        }
        if entry.is_empty() {
            self.chat.approval.ui.denied.remove(&id);
        }
    }

    /// Approve or deny every hunk of one preview file (used by per-file buttons).
    pub fn set_approval_file(&mut self, id: u64, hunk_ids: &[String], approve: bool) {
        if hunk_ids.is_empty() {
            return;
        }
        let entry = self.chat.approval.ui.denied.entry(id).or_default();
        for hunk in hunk_ids {
            if approve {
                entry.remove(hunk);
            } else {
                entry.insert(hunk.clone());
            }
        }
        if entry.is_empty() {
            self.chat.approval.ui.denied.remove(&id);
        }
    }

    /// Split (`true`) or inline (`false`) layout of the approval diff card.
    pub fn approval_layout_split(&self, id: u64) -> bool {
        self.chat
            .approval
            .ui
            .layouts
            .get(&id)
            .copied()
            .unwrap_or(false)
    }

    /// Whether the card of `id` shows a choice for each file and hunk.
    pub fn approval_chooses_parts(&self, id: u64) -> bool {
        self.chat.approval.ui.choosing.contains(&id)
    }

    /// Show or hide the choices. What was skipped stays skipped.
    pub fn toggle_approval_parts(&mut self, id: u64) {
        let choosing = &mut self.chat.approval.ui.choosing;
        if !choosing.remove(&id) {
            choosing.insert(id);
        }
    }

    /// How many hunks of the diff of `id` Allow would approve, and how many it has.
    pub fn approval_parts_kept(&self, id: u64) -> (usize, usize) {
        let pending = self.chat.approval.gate.pending();
        let hunks: Vec<String> = pending
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.diff())
            .into_iter()
            .flat_map(|preview| &preview.files)
            .flat_map(|file| &file.hunks)
            .map(|hunk| hunk.id.clone())
            .collect();
        let kept = hunks
            .iter()
            .filter(|hunk| !self.approval_hunk_denied(id, hunk))
            .count();
        (kept, hunks.len())
    }

    pub fn toggle_approval_layout(&mut self, id: u64) {
        let entry = self.chat.approval.ui.layouts.entry(id).or_insert(false);
        *entry = !*entry;
    }

    /// Approve every hunk not toggled off; a partial selection becomes `ApproveHunks`.
    pub fn approve_selected_approval(&mut self, id: u64) {
        let pending = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let mut selected = Vec::new();
        let mut total = 0usize;
        let mut has_preview = false;
        // A file that cannot be shown has no hunk to skip: skipping every other hunk, or having
        // none at all, still leaves it to be allowed.
        let mut unseen = false;
        if let Some(item) = &pending
            && let Some(preview) = item.diff()
        {
            has_preview = true;
            for file in &preview.files {
                unseen |= file.unseen.is_some();
                for hunk in &file.hunks {
                    total += 1;
                    if !self.approval_hunk_denied(id, &hunk.id) {
                        selected.push(hunk.id.clone());
                    }
                }
            }
        }
        let decision = if selected.is_empty() && !unseen && (has_preview || total > 0) {
            ApprovalDecision::Deny
        } else if selected.len() == total {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::ApproveHunks(selected)
        };
        self.decide_approval(id, decision);
    }
}
