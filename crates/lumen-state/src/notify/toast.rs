//! The in-app toast stack and the approval cards on it.

use super::*;

/// Cards an info toast (turn, agent, job, test) stays before it fades.
/// Toasts kept at once; the oldest auto-dismissing card goes first.
pub(super) const TOAST_MAX: usize = 6;

pub(super) const TOAST_TTL: Duration = Duration::from_secs(4);

/// The test card fades a little sooner; it is only a confirmation.
pub(super) const TEST_TOAST_TTL: Duration = Duration::from_secs(5);

/// Kind of an in-app toast card and the inbox/resource event it mirrors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToastKind {
    Turn,
    Agent,
    Approval,
    Error,
    Job,
    Test,
    /// A session was deleted; the card offers to bring it back.
    Deleted,
}

impl ToastKind {
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Turn => "turn",
            Self::Agent => "agent",
            Self::Approval => "approval",
            Self::Error => "error",
            Self::Job => "job",
            Self::Test => "test",
            Self::Deleted => "deleted",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Turn => "Turn complete",
            Self::Agent => "Agent finished",
            Self::Approval => "Approval needed",
            Self::Error => "Error",
            Self::Job => "Background job",
            Self::Test => "Notification",
            Self::Deleted => "Session deleted",
        }
    }

    pub fn from_kind(kind: &str) -> Self {
        match kind {
            "turn" => Self::Turn,
            "agent" => Self::Agent,
            "approval" => Self::Approval,
            "error" => Self::Error,
            "job" => Self::Job,
            _ => Self::Test,
        }
    }

    /// Approval cards wait for the user; errors linger for a minute, the rest fade on their own.
    pub const fn sticky(self) -> bool {
        matches!(self, Self::Approval)
    }

    pub const fn ttl(self) -> Option<Duration> {
        match self {
            Self::Approval => None,
            Self::Error => Some(Duration::from_secs(60)),
            Self::Turn | Self::Agent | Self::Job => Some(TOAST_TTL),
            Self::Test => Some(TEST_TOAST_TTL),
            Self::Deleted => Some(crate::session_undo::UNDO_WINDOW),
        }
    }

    /// Repeated completions from the same workspace collapse into one card with a count.
    pub(super) const fn groupable(self) -> bool {
        matches!(self, Self::Turn | Self::Agent | Self::Job)
    }
}

/// One card in the toast stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub session_id: String,
    /// Approval this card can approve, when it mirrors a pending tool call.
    pub approval_id: Option<u64>,
    pub created_at: Instant,
    pub expires_at: Option<Instant>,
    /// How many same-kind events from the same session this card represents.
    pub count: u32,
    /// Time left when the pointer paused the card on its stack (hover pause).
    pub paused_remaining: Option<Duration>,
}

impl Toast {
    pub fn is_expired(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|at| at <= now)
    }
}

impl NotifyState {
    pub(crate) fn drop_toasts(&mut self, kind: ToastKind) {
        self.toasts.retain(|toast| toast.kind != kind);
    }

    pub(crate) fn trim_toasts(&mut self) {
        while self.toasts.len() > TOAST_MAX {
            let index = self
                .toasts
                .iter()
                .rposition(|toast| !toast.kind.sticky())
                .unwrap_or_else(|| self.toasts.len() - 1);
            self.toasts.remove(index);
        }
    }

    pub(crate) fn remove_approval_toasts(&mut self, approval_id: u64) {
        self.toasts
            .retain(|toast| toast.approval_id != Some(approval_id));
    }
}

impl State {
    // ---- In-app toasts ----

    pub fn toasts(&self) -> &[Toast] {
        &self.attention.notify.toasts
    }

    /// Add (or group into) a toast card and return its id.
    pub fn push_toast(
        &mut self,
        kind: ToastKind,
        title: &str,
        body: &str,
        session_id: &str,
        approval_id: Option<u64>,
    ) -> u64 {
        let body = &lumen_i18n::error_text::localize(body);
        let now = self.store.clock.now();
        let expires_at = kind.ttl().map(|ttl| now + ttl);
        if kind.groupable()
            && let Some(index) = self.attention.notify.toasts.iter().position(|toast| {
                toast.kind == kind
                    && toast.session_id == session_id
                    && toast.approval_id == approval_id
            })
        {
            let mut toast = self.attention.notify.toasts.remove(index);
            toast.count = toast.count.saturating_add(1);
            toast.title = title.to_owned();
            toast.body = body.to_owned();
            toast.created_at = now;
            toast.expires_at = expires_at;
            let id = toast.id;
            self.attention.notify.toasts.insert(0, toast);
            return id;
        }
        let id = self.attention.notify.next_toast_id;
        self.attention.notify.next_toast_id = self.attention.notify.next_toast_id.saturating_add(1);
        self.attention.notify.toasts.insert(
            0,
            Toast {
                id,
                kind,
                title: title.to_owned(),
                body: body.to_owned(),
                session_id: session_id.to_owned(),
                approval_id,
                created_at: now,
                expires_at,
                count: 1,
                paused_remaining: None,
            },
        );
        self.attention.notify.trim_toasts();
        id
    }

    pub fn dismiss_toast(&mut self, id: u64) -> bool {
        let before = self.attention.notify.toasts.len();
        self.attention.notify.toasts.retain(|toast| toast.id != id);
        self.attention.notify.toasts.len() != before
    }

    /// Jump to the session a toast came from and close the card.
    pub fn open_toast(&mut self, id: u64) -> bool {
        let Some(index) = self
            .attention
            .notify
            .toasts
            .iter()
            .position(|toast| toast.id == id)
        else {
            return false;
        };
        let session_id = self.attention.notify.toasts.remove(index).session_id;
        if session_id.is_empty() {
            self.open_inbox();
            return true;
        }
        if !self.open_notice_target(&session_id) {
            self.open_inbox();
            self.report_missing_target();
        }
        true
    }

    /// Approve the tool call behind an approval toast (when one is pending) and close it.
    pub fn approve_toast(&mut self, id: u64) -> bool {
        let Some(index) = self
            .attention
            .notify
            .toasts
            .iter()
            .position(|toast| toast.id == id)
        else {
            return false;
        };
        // A toast shows one shortened line: only a request it shows whole is allowed from it.
        if let Some(approval_id) = self.attention.notify.toasts[index].approval_id
            && !self.approval_fits_a_notice(approval_id)
        {
            return self.open_toast(id);
        }
        // The card stays: a click that may have been aimed at another toast answers nothing.
        if let Some(approval_id) = self.attention.notify.toasts[index].approval_id
            && !self.approval_armed(approval_id)
        {
            self.ask_to_look_again();
            return false;
        }
        let toast = self.attention.notify.toasts.remove(index);
        if let Some(approval_id) = toast.approval_id {
            self.decide_approval(approval_id, ApprovalDecision::Approve);
        }
        true
    }

    pub fn clear_toasts(&mut self) {
        self.attention.notify.toasts.clear();
    }

    /// Drop expired info cards. True when a card disappeared.
    pub(crate) fn tick_toasts(&mut self) -> bool {
        self.flush_held_pushes();
        self.sync_launcher_badge();
        let clicked = self.take_notification_click();
        let now = self.store.clock.now();
        let hovered = self.hovered_toast();
        let mut changed = clicked;
        for toast in &mut self.attention.notify.toasts {
            if hovered == Some(toast.id) {
                // Pause the countdown while the card or one of its actions is under the pointer.
                if toast.paused_remaining.is_none()
                    && let Some(at) = toast.expires_at
                {
                    toast.paused_remaining = Some(at.saturating_duration_since(now));
                    toast.expires_at = None;
                    changed = true;
                }
            } else if let Some(remaining) = toast.paused_remaining.take() {
                toast.expires_at = Some(now + remaining);
                changed = true;
            }
        }
        let before = self.attention.notify.toasts.len();
        self.attention
            .notify
            .toasts
            .retain(|toast| !toast.is_expired(now));
        changed || self.attention.notify.toasts.len() != before
    }

    /// Headless snapshots: a toast that was on screen when the scene was built stays on screen,
    /// however long a loaded machine takes to land the jobs before the snapshot.
    pub(crate) fn hold_toasts_for_snapshot(&mut self) {
        let until = self.store.clock.now() + Duration::from_secs(600);
        for toast in &mut self.attention.notify.toasts {
            if toast.expires_at.is_some() {
                toast.expires_at = Some(until);
            }
        }
    }

    /// Announce newly pending tool approvals once and drop cards whose call was answered.
    pub(crate) fn sync_approval_notifications(&mut self) -> bool {
        let pending = self.pending_approvals();
        let ids: HashSet<u64> = pending.iter().map(|item| item.id).collect();
        self.attention
            .notify
            .seen_approvals
            .retain(|id| ids.contains(id));
        let fresh: Vec<Arc<PendingApproval>> = pending
            .into_iter()
            .filter(|item| !self.attention.notify.seen_approvals.contains(&item.id))
            .collect();
        for item in &fresh {
            self.attention.notify.seen_approvals.insert(item.id);
        }
        self.settle_answered_approvals(&ids);
        let before = self.attention.notify.toasts.len();
        self.attention.notify.toasts.retain(|toast| {
            toast
                .approval_id
                .is_none_or(|approval_id| ids.contains(&approval_id))
        });
        let mut changed = self.attention.notify.toasts.len() != before;
        for item in fresh {
            self.record_approval_needed(&item);
            changed = true;
        }
        changed
    }

    /// An answered request no longer counts: its inbox entry is read.
    pub(super) fn settle_answered_approvals(&mut self, pending: &HashSet<u64>) {
        let notify = &mut self.attention.notify;
        let mut answered = Vec::new();
        notify.approval_inbox.retain(|entry, notice| {
            let keep = pending.contains(&notice.approval_id);
            if !keep {
                answered.push((*entry, notice.session.clone()));
            }
            keep
        });
        for (entry, session) in answered {
            if let Some(entry) = self
                .attention
                .inbox
                .iter_mut()
                .find(|item| item.id == entry)
            {
                entry.read = true;
            }
            if !notify
                .approval_inbox
                .values()
                .any(|notice| notice.session == session)
            {
                notify.approval_banner_sessions.remove(&session);
            }
        }
    }

    pub(super) fn record_approval_needed(&mut self, pending: &PendingApproval) {
        let session_id = self
            .approval_session(pending)
            .unwrap_or_else(|| self.active_session_id());
        let cwd = self.approval_cwd(pending);
        let title = lumen_i18n::tr_args(
            "state.msg.approval_needed_tool",
            &[(
                "tool",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tool_display_name(&pending.tool))),
            )],
        );
        let body = shorten(&pending.detail, 120);
        self.push_inbox(&title, &body, "approval", &session_id);
        self.push_toast(
            ToastKind::Approval,
            &title,
            &body,
            &session_id,
            Some(pending.id),
        );
        if let Some(entry) = self.attention.inbox.first() {
            let notice = ApprovalNotice {
                approval_id: pending.id,
                session: session_id.clone(),
                cwd: cwd.clone(),
            };
            self.attention
                .notify
                .approval_inbox
                .insert(entry.id, notice);
        }
        // A banner can show on a locked or shared screen: the command stays in the app.
        let place = crate::attention::folder_name(&cwd);
        let _ = self.dispatch_scoped("approval", &cwd, &title, &place, false, &session_id);
    }

    /// Raise an error toast, inbox entry and (when allowed) desktop banner.
    pub(crate) fn record_error(&mut self, title: &str, body: &str) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let cwd = self.ws.cwd.clone();
        self.record_error_in(&session_id, &cwd, title, body);
    }

    /// [`State::record_error`] for work that belongs to `session_id` in `cwd`, whatever is on
    /// screen.
    pub(crate) fn record_error_in(
        &mut self,
        session_id: &str,
        cwd: &Path,
        title: &str,
        body: &str,
    ) {
        self.push_inbox(title, body, "error", session_id);
        self.push_toast(ToastKind::Error, title, body, session_id, None);
        let _ = self.dispatch_desktop("error", cwd, title, body, false);
    }

    /// Raise a background-job completion toast and its inbox entry.
    pub(crate) fn record_job_done(&mut self, title: &str, body: &str) {
        let cwd = self.ws.cwd.clone();
        self.record_job_done_in(&cwd, title, body);
    }

    /// [`State::record_job_done`] for work that belongs to `cwd`.
    pub(crate) fn record_job_done_in(&mut self, cwd: &Path, title: &str, body: &str) {
        let session_id = self.active_session_id();
        self.record_job_at(&session_id, cwd, title, body);
    }

    /// [`Self::record_job_done_in`] for a job with a place of its own to open (a pull request).
    pub(crate) fn record_job_at(&mut self, target: &str, cwd: &Path, title: &str, body: &str) {
        self.push_inbox(title, body, "job", target);
        self.push_toast(ToastKind::Job, title, body, target, None);
        let _ = self.dispatch_desktop("job", cwd, title, body, false);
    }

    // ---- Inbox filters and actions ----

    pub fn inbox_filter(&self) -> InboxFilter {
        self.attention.notify.inbox_filter
    }

    pub fn set_inbox_filter(&mut self, filter: InboxFilter) {
        self.attention.notify.inbox_filter = filter;
        self.layout.inbox_scroll = 0;
    }

    /// The entry selected in the Activity detail pane.
    pub fn inbox_selected_entry(&self) -> Option<&InboxEntry> {
        let id = self.attention.notify.inbox_selected?;
        self.attention.inbox.iter().find(|entry| entry.id == id)
    }

    /// Select an entry for the Activity detail pane and mark it read.
    pub fn select_inbox_detail(&mut self, id: u64) {
        self.attention.notify.inbox_selected = Some(id);
        if let Some(entry) = self.attention.inbox.iter_mut().find(|entry| entry.id == id)
            && !entry.read
        {
            entry.read = true;
            self.save();
        }
    }

    /// Clear the Activity filter search field.
    pub fn inbox_clear_search(&mut self) {
        self.settings_set_text(crate::SettingsField::InboxSearch, "");
    }

    /// Open the selected Activity entry's chat session.
    pub fn inbox_open_selected(&mut self) {
        let Some(id) = self.attention.notify.inbox_selected else {
            return;
        };
        if let Some(index) = self.attention.inbox.iter().position(|entry| entry.id == id) {
            self.select_inbox_entry(index);
        }
    }

    /// Send a quick reply to the selected Activity entry.
    pub fn inbox_quick_reply(&mut self, text: &str) {
        let title = self
            .attention
            .notify
            .inbox_selected
            .and_then(|id| self.attention.inbox.iter().find(|entry| entry.id == id))
            .map(|entry| entry.title.clone())
            .unwrap_or_default();
        if !title.is_empty() {
            self.settings_note(lumen_i18n::tr_with(
                "korean.msg.reply_sent",
                &[("text", &text)],
            ));
        }
    }

    /// Send the Activity reply field to the selected entry.
    pub fn inbox_send_reply(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(crate::SettingsField::InboxReply)
            .trim()
            .to_owned();
        if text.is_empty() {
            return;
        }
        self.inbox_quick_reply(&text);
        self.settings_set_text(crate::SettingsField::InboxReply, "");
        self.settings_blur();
    }

    /// Inbox entries matching the active filter, with their index in the full inbox.
    pub fn inbox_filtered(&self) -> Vec<(usize, &InboxEntry)> {
        let filter = self.attention.notify.inbox_filter;
        // A filter never hides what still waits for you: an unread request with a call pending.
        let waiting = !self.pending_approvals().is_empty();
        self.attention
            .inbox
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                filter.matches(entry) || (waiting && entry.kind == "approval" && !entry.read)
            })
            .collect()
    }

    /// Remove every read entry; returns how many were removed.
    pub fn clear_read_inbox(&mut self) -> usize {
        let before = self.attention.inbox.len();
        self.attention.inbox.retain(|entry| !entry.read);
        let removed = before - self.attention.inbox.len();
        if removed > 0 {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.read_notifications_cleared"));
            self.save();
        }
        removed
    }

    /// Build the deterministic toasts scene: approval, grouped agents, job and error cards.
    pub(crate) fn scene_toasts(&mut self) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        self.push_toast(
            ToastKind::Agent,
            "Worker #2 done",
            "Implemented the fix and verified targeted tests.",
            &session_id,
            None,
        );
        self.push_toast(
            ToastKind::Agent,
            "Reviewer #1 done",
            "Found one regression risk in the reconnect loop.",
            &session_id,
            None,
        );
        self.push_toast(
            ToastKind::Job,
            "Copy finished",
            "Duplicated notes to archive · 12 items.",
            &session_id,
            None,
        );
        self.push_toast(
            ToastKind::Error,
            "Background command failed",
            "git push could not reach the remote.",
            &session_id,
            None,
        );
        // Approval is raised last so it is the front card of the folded Sonner-style stack.
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "cargo test --offline --workspace".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        let _ = self.sync_approval_notifications();
    }
}
