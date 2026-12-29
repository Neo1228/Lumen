//! Notification state owned by `State`.

use super::*;

/// What the Notifications settings card and the status tests read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationStatus {
    pub platform: &'static str,
    pub backend: &'static str,
    pub desktop_supported: bool,
    pub tool_available: bool,
    pub sound_supported: bool,
    pub badge_supported: bool,
    pub badge_note: &'static str,
    pub badge_count: usize,
    pub permission_note: &'static str,
    pub enabled: bool,
    pub turn_enabled: bool,
    pub agent_enabled: bool,
    pub approval_enabled: bool,
    pub error_enabled: bool,
    pub job_enabled: bool,
    pub sound_enabled: bool,
    pub dnd: bool,
    pub quiet_hours: bool,
    pub quiet_hours_active: bool,
    pub quiet_window: String,
    pub workspace_muted: bool,
    pub window_focused: bool,
    pub desktop_ready: bool,
    pub blocked_by: Option<DeliveryBlock>,
    pub last_delivery: Option<String>,
}

/// One recorded delivery decision, for the status card.
#[derive(Clone, Debug)]
pub(crate) struct LastDelivery {
    pub(super) kind: &'static str,
    pub(super) delivered: bool,
    pub(super) blocked: Option<DeliveryBlock>,
    /// Set by the banner worker when no helper took the banner.
    pub(super) failed: Arc<AtomicBool>,
}

/// Per-state notification data that is not persisted in the store or preferences.
#[derive(Debug)]
pub(crate) struct NotifyState {
    pub(super) toasts: Vec<Toast>,
    pub(super) next_toast_id: u64,
    pub(super) inbox_filter: InboxFilter,
    pub(super) inbox_selected: Option<u64>,
    /// Approval ids already announced, so a dismissed card is not raised again.
    pub(super) seen_approvals: HashSet<u64>,
    pub(super) window_focused: bool,
    /// When the person last used this window, so a focused but unattended one is told apart.
    pub(super) last_input: Option<Instant>,
    /// Phone notices waiting to see whether the person is still here.
    pub(super) held_pushes: Vec<HeldPush>,
    /// Phone notices handed to the sender (tests; nothing leaves the machine under them).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) sent_pushes: Vec<(String, Option<String>)>,
    /// Local UTC offset captured at start for the quiet-hours schedule.
    /// Tests pin the wall-clock minutes since midnight here.
    pub(super) minutes_override: Option<u16>,
    pub(super) last_delivery: Option<LastDelivery>,
    #[cfg(target_os = "macos")]
    /// A banner was posted through the macOS applet, so a click may arrive.
    pub(super) click_watch: bool,
    /// Badge count set over IPC, shown instead of the unread count.
    pub(super) badge_override: Option<usize>,
    /// Last count sent to the Linux launcher badge.
    pub(super) badge_sent: usize,
    /// Recently announced banners as `(key, unix seconds)` for dedupe and burst cooldowns.
    pub(super) recent_announcements: Vec<(String, u64)>,
    /// Sessions whose pending request already had its own banner.
    pub(super) approval_banner_sessions: HashSet<String>,
    /// When the last "several agents need you" banner went out, in unix seconds.
    pub(super) approval_summary_at: Option<u64>,
    /// Inbox entry of each pending approval, by entry id.
    pub(super) approval_inbox: std::collections::HashMap<u64, ApprovalNotice>,
    /// The place "go to next agent that needs you" opened last.
    pub(crate) last_waiting: Option<String>,
    /// Banners that passed the policy, as `(title, body)`.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) banners: Vec<(String, String)>,
    /// Performance notice schedule and what was already shown this run.
    pub(crate) perf: crate::perf_notices::PerfNotices,
}

impl NotifyState {
    pub(crate) fn new() -> Self {
        Self {
            toasts: Vec::new(),
            next_toast_id: 1,
            inbox_filter: InboxFilter::All,
            inbox_selected: None,
            seen_approvals: HashSet::new(),
            window_focused: true,
            last_input: None,
            held_pushes: Vec::new(),
            #[cfg(any(test, feature = "test-support"))]
            sent_pushes: Vec::new(),
            minutes_override: None,
            last_delivery: None,
            #[cfg(target_os = "macos")]
            click_watch: false,
            badge_override: None,
            badge_sent: 0,
            recent_announcements: Vec::new(),
            approval_banner_sessions: HashSet::new(),
            approval_summary_at: None,
            approval_inbox: std::collections::HashMap::new(),
            last_waiting: None,
            #[cfg(any(test, feature = "test-support"))]
            banners: Vec::new(),
            perf: crate::perf_notices::PerfNotices::default(),
        }
    }
}

/// What an approval's inbox entry belongs to.
#[derive(Debug)]
pub(super) struct ApprovalNotice {
    pub(super) approval_id: u64,
    pub(super) session: String,
    pub(super) cwd: std::path::PathBuf,
}

impl NotifyState {
    /// Session the pending approval `approval_id` was announced under.
    pub(crate) fn approval_session(&self, approval_id: u64) -> Option<String> {
        self.approval_inbox
            .values()
            .find(|notice| notice.approval_id == approval_id)
            .map(|notice| notice.session.clone())
            .filter(|session| !session.is_empty())
    }

    /// Workspace of the pending approval behind inbox entry `entry_id`.
    pub(crate) fn approval_entry_workspace(&self, entry_id: u64) -> Option<&Path> {
        self.approval_inbox
            .get(&entry_id)
            .map(|notice| notice.cwd.as_path())
    }
}
