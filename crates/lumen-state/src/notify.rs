//! Notification policy, in-app toast stack, quiet hours, inbox filters and desktop status.
//!
//! The inbox keeps the durable record; toasts are the transient in-app card stack. Native desktop
//! banners go through [`os`] only when Lumen is in the background and the user's event, workspace,
//! do-not-disturb and quiet-hours settings allow it. All host processes run on worker threads.

mod os;

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_core::timeutil::now_secs;
#[cfg(target_os = "macos")]
use lumen_platform::notifier;
use lumen_provider::ApprovalDecision;

use crate::State;
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::settings::NotifySound;
use crate::status::StatusMessage;
use crate::types::InboxEntry;
use crate::util::shorten;

/// Whether this machine has a player for notification sounds.
pub(crate) fn sound_supported() -> bool {
    os::sound_supported()
}

/// Cards an info toast (turn, agent, job, test) stays before it fades.
/// Toasts kept at once; the oldest auto-dismissing card goes first.
const TOAST_MAX: usize = 6;
const TOAST_TTL: Duration = Duration::from_secs(4);
/// The test card fades a little sooner; it is only a confirmation.
const TEST_TOAST_TTL: Duration = Duration::from_secs(5);

/// Minutes since midnight for the default quiet-hours window (22:00 to 07:00).
pub const QUIET_HOURS_DEFAULT_START: u16 = 22 * 60;
pub const QUIET_HOURS_DEFAULT_END: u16 = 7 * 60;

/// Inbox filter chips. `All` is the default and keeps row indices unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InboxFilter {
    #[default]
    All,
    Unread,
    Turn,
    Agent,
    Approval,
    Job,
    Error,
}

impl InboxFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Unread,
        Self::Turn,
        Self::Agent,
        Self::Approval,
        Self::Job,
        Self::Error,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Unread => "unread",
            Self::Turn => "turn",
            Self::Agent => "agent",
            Self::Approval => "approval",
            Self::Job => "job",
            Self::Error => "error",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Unread => "Unread",
            Self::Turn => "Turns",
            Self::Agent => "Agents",
            Self::Approval => "Approvals",
            Self::Job => "Jobs",
            Self::Error => "Errors",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL.into_iter().find(|filter| {
            filter.key().eq_ignore_ascii_case(text) || filter.label().eq_ignore_ascii_case(text)
        })
    }

    pub(crate) fn matches(self, entry: &InboxEntry) -> bool {
        match self {
            Self::All => true,
            Self::Unread => !entry.read,
            Self::Turn => entry.kind == "turn",
            Self::Agent => entry.kind == "agent",
            Self::Approval => entry.kind == "approval",
            Self::Job => entry.kind == "job",
            Self::Error => entry.kind == "error",
        }
    }
}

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
    const fn groupable(self) -> bool {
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

/// Why a desktop banner was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryBlock {
    GlobalOff,
    EventOff,
    WorkspaceMuted,
    DoNotDisturb,
    QuietHours,
    WindowFocused,
    Unsupported,
    Cooldown,
}

impl DeliveryBlock {
    pub const fn label(self) -> &'static str {
        match self {
            Self::GlobalOff => "Desktop notifications are off",
            Self::EventOff => "This event is turned off",
            Self::WorkspaceMuted => "This workspace is muted",
            Self::DoNotDisturb => "Do not disturb is on",
            Self::QuietHours => "Quiet hours are active",
            Self::WindowFocused => "Lumen is in the foreground",
            Self::Unsupported => "No native notification backend",
            Self::Cooldown => "A duplicate notification was already shown recently",
        }
    }

    /// Stable machine code for delivery-status consumers.
    pub const fn code(self) -> &'static str {
        match self {
            Self::GlobalOff => "global-off",
            Self::EventOff => "event-off",
            Self::WorkspaceMuted => "workspace-muted",
            Self::DoNotDisturb => "do-not-disturb",
            Self::QuietHours => "quiet-hours",
            Self::WindowFocused => "suppressed-focus",
            Self::Unsupported => "not-supported",
            Self::Cooldown => "cooldown",
        }
    }
}

/// What a desktop notification attempt would do right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryDecision {
    pub desktop: bool,
    pub sound: bool,
    pub blocked: Option<DeliveryBlock>,
}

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
    kind: &'static str,
    delivered: bool,
    blocked: Option<DeliveryBlock>,
    /// Set by the banner worker when no helper took the banner.
    failed: Arc<AtomicBool>,
}

/// Per-state notification data that is not persisted in the store or preferences.
#[derive(Debug)]
pub(crate) struct NotifyState {
    toasts: Vec<Toast>,
    next_toast_id: u64,
    inbox_filter: InboxFilter,
    inbox_selected: Option<u64>,
    /// Approval ids already announced, so a dismissed card is not raised again.
    seen_approvals: HashSet<u64>,
    window_focused: bool,
    /// When the person last used this window, so a focused but unattended one is told apart.
    last_input: Option<Instant>,
    /// Phone notices waiting to see whether the person is still here.
    held_pushes: Vec<HeldPush>,
    /// Phone notices handed to the sender (tests; nothing leaves the machine under them).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) sent_pushes: Vec<(String, Option<String>)>,
    /// Local UTC offset captured at start for the quiet-hours schedule.
    /// Tests pin the wall-clock minutes since midnight here.
    minutes_override: Option<u16>,
    last_delivery: Option<LastDelivery>,
    #[cfg(target_os = "macos")]
    /// A banner was posted through the macOS applet, so a click may arrive.
    click_watch: bool,
    /// Badge count set over IPC, shown instead of the unread count.
    badge_override: Option<usize>,
    /// Last count sent to the Linux launcher badge.
    badge_sent: usize,
    /// Recently announced banners as `(key, unix seconds)` for dedupe and burst cooldowns.
    recent_announcements: Vec<(String, u64)>,
    /// Sessions whose pending request already had its own banner.
    approval_banner_sessions: HashSet<String>,
    /// When the last "several agents need you" banner went out, in unix seconds.
    approval_summary_at: Option<u64>,
    /// Inbox entry of each pending approval, by entry id.
    approval_inbox: std::collections::HashMap<u64, ApprovalNotice>,
    /// The place "go to next agent that needs you" opened last.
    pub(crate) last_waiting: Option<String>,
    /// Banners that passed the policy, as `(title, body)`.
    #[cfg(any(test, feature = "test-support"))]
    banners: Vec<(String, String)>,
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
struct ApprovalNotice {
    approval_id: u64,
    session: String,
    cwd: std::path::PathBuf,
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

/// Without input for this long, a focused window counts as unattended and phones are told.
pub(crate) const PRESENCE_IDLE: Duration = Duration::from_secs(60);
/// Phone notices kept while waiting for the window to fall idle.
const HELD_PUSHES: usize = 5;

/// A notice for phones that the person may still be looking at on screen.
#[derive(Debug)]
struct HeldPush {
    at: Instant,
    title: String,
    body: String,
    session: Option<String>,
}

/// Minutes east of UTC on this machine now.
pub(crate) fn local_utc_offset_minutes() -> i32 {
    local_utc_offset_minutes_at(i64::try_from(now_secs()).unwrap_or(i64::MAX))
}

/// Minutes east of UTC the clock of this machine shows at `unix` (DST depends on the date).
pub(crate) fn local_utc_offset_minutes_at(unix: i64) -> i32 {
    os::local_offset_minutes_at(unix)
}

/// Whether `minutes` since midnight falls inside the quiet window `start..end`.
/// A window that crosses midnight (22:00 to 07:00) wraps through 00:00; `start == end` is off.
pub fn minutes_in_quiet_window(start: u16, end: u16, minutes: u16) -> bool {
    let (start, end, minutes) = (start % 1440, end % 1440, minutes % 1440);
    if start == end {
        return false;
    }
    if start < end {
        minutes >= start && minutes < end
    } else {
        minutes >= start || minutes < end
    }
}

/// Human quiet-hours window, e.g. `22:00 to 07:00`.
pub fn format_quiet_window(start: u16, end: u16) -> String {
    format!(
        "{} to {}",
        format_minutes_of_day(start),
        format_minutes_of_day(end)
    )
}

/// Format minutes since midnight as `HH:MM`.
pub fn format_minutes_of_day(minutes: u16) -> String {
    let minutes = minutes % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Parse `HH:MM` (or bare hours) into minutes since midnight.
pub fn parse_minutes_of_day(text: &str) -> Option<u16> {
    let text = text.trim();
    let (hours, minutes) = match text.split_once(':') {
        Some((hours, minutes)) => (hours.trim(), minutes.trim()),
        None => (text, "0"),
    };
    let hours: u16 = hours.parse().ok()?;
    let minutes: u16 = minutes.parse().ok()?;
    if hours >= 24 || minutes >= 60 {
        return None;
    }
    Some(hours * 60 + minutes)
}

/// Run a desktop banner off the UI thread. `sound` is honored on macOS; other backends play
/// their own default or stay silent.
pub(crate) fn deliver_desktop(title: &str, body: &str, sound: Option<&str>) -> bool {
    os::deliver_desktop(title, body, sound)
}

/// Desktop processes and sounds are skipped under the test harness and test-support feature so
/// tests stay hermetic and silent; policy decisions and toasts still run normally.
pub(crate) fn host_delivery_allowed() -> bool {
    !cfg!(any(test, feature = "test-support"))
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
    /// Keep the notification layer informed of window focus (from the host's focus event).
    pub fn set_window_focused(&mut self, focused: bool) {
        self.attention.notify.window_focused = focused;
        crate::os::note_window_focus(focused);
    }

    pub fn window_focused(&self) -> bool {
        self.attention.notify.window_focused
    }

    /// Pin the wall-clock minutes used by quiet hours (view and state tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_notify_clock_minutes(&mut self, minutes: Option<u16>) {
        self.attention.notify.minutes_override = minutes;
    }

    /// Minutes since local midnight right now (or the pinned test value).
    pub fn local_minutes_now(&self) -> u16 {
        if let Some(minutes) = self.attention.notify.minutes_override {
            return minutes % 1440;
        }
        let utc_minutes = (now_secs() / 60) as i64;
        (utc_minutes + i64::from(local_utc_offset_minutes())).rem_euclid(1440) as u16
    }

    /// Whether the scheduled quiet hours are active right now.
    pub fn quiet_hours_active(&self) -> bool {
        let prefs = &self.app.settings_ui.prefs;
        prefs.quiet_hours
            && minutes_in_quiet_window(prefs.quiet_start, prefs.quiet_end, self.local_minutes_now())
    }

    /// Decide whether a desktop banner for `kind` from `cwd` would be shown. `force_focus`
    /// ignores the foreground rule (the explicit test button). Unread inbox entries and
    /// in-app toasts are independent of this decision.
    pub(crate) fn delivery_decision(
        &self,
        kind: &str,
        cwd: &Path,
        force_focus: bool,
    ) -> DeliveryDecision {
        let prefs = &self.app.settings_ui.prefs;
        let blocked = if !self.attention.notifications {
            Some(DeliveryBlock::GlobalOff)
        } else if !prefs.notifies_kind(kind) {
            Some(DeliveryBlock::EventOff)
        } else if self.is_workspace_muted(cwd)
            || (!prefs.notify_hidden_workspaces
                && crate::workspaces::hidden_kind_for(&self.host.data_dir, cwd).is_some())
        {
            Some(DeliveryBlock::WorkspaceMuted)
        } else if prefs.dnd {
            Some(DeliveryBlock::DoNotDisturb)
        } else if self.quiet_hours_active() {
            Some(DeliveryBlock::QuietHours)
        } else if !force_focus
            && prefs.suppress_when_focused
            && self.attention.notify.window_focused
        {
            Some(DeliveryBlock::WindowFocused)
        } else if !os::desktop_supported() {
            Some(DeliveryBlock::Unsupported)
        } else {
            None
        };
        let sound_choice = prefs.notify_sound
            && prefs.sound_for_kind(kind) != NotifySound::None
            && os::sound_supported();
        DeliveryDecision {
            desktop: blocked.is_none(),
            sound: blocked.is_none() && sound_choice,
            blocked,
        }
    }

    /// Sound choice for `kind` when a delivered banner should play one.
    pub(crate) fn delivery_sound_choice(
        &self,
        kind: &str,
        decision: DeliveryDecision,
    ) -> Option<NotifySound> {
        decision
            .sound
            .then(|| self.app.settings_ui.prefs.sound_for_kind(kind))
            .filter(|sound| *sound != NotifySound::None)
    }

    pub(crate) fn record_delivery(&mut self, kind: &'static str, decision: DeliveryDecision) {
        self.attention.notify.last_delivery = Some(LastDelivery {
            kind,
            delivered: decision.desktop,
            blocked: decision.blocked,
            failed: Arc::default(),
        });
    }

    /// Spawn the host banner on a worker thread so a slow notifier never blocks a frame.
    pub(super) fn spawn_desktop_worker(
        &mut self,
        title: String,
        body: String,
        sound: Option<NotifySound>,
    ) {
        if !host_delivery_allowed() {
            return;
        }
        let running = Arc::clone(&self.chat.approval.hooks_running);
        running.fetch_add(1, Ordering::SeqCst);
        let failed = self
            .attention
            .notify
            .last_delivery
            .as_ref()
            .map(|last| Arc::clone(&last.failed))
            .unwrap_or_default();
        // The banner is silent; the sound is played here so the volume and a custom file apply.
        let sound_file = sound.and_then(|sound| {
            crate::os::notification_sound_path(
                sound,
                &self.app.settings_ui.prefs.notification_custom_file,
            )
        });
        let volume = self.app.settings_ui.prefs.notification_volume;
        // Every caller raises its toast first, so the newest card names what a click opens.
        #[cfg(target_os = "macos")]
        let click = {
            self.attention.notify.click_watch = true;
            let target = self.attention.notify.toasts.first();
            (
                self.host.data_dir.clone(),
                target.map_or_else(String::new, |toast| toast.session_id.clone()),
            )
        };
        std::thread::spawn(crate::i18n::inherit(move || {
            #[cfg(target_os = "macos")]
            let handed = notifier::deliver(&click.0, &click.1, &title, &body)
                || deliver_desktop(&title, &body, None);
            #[cfg(not(target_os = "macos"))]
            let handed = deliver_desktop(&title, &body, None);
            if !handed {
                failed.store(true, Ordering::SeqCst);
            }
            if let Some(path) = sound_file {
                crate::os::play_sound_blocking(&path, volume);
            }
            running.fetch_sub(1, Ordering::SeqCst);
        }));
    }

    /// Play the chosen notification sound on this host (used by the status test action).
    pub fn play_notification_sound(&mut self, kind: &str) {
        let sound = self.app.settings_ui.prefs.sound_for_kind(kind);
        crate::os::play_system_sound(
            sound,
            self.app.settings_ui.prefs.notification_volume,
            &self.app.settings_ui.prefs.notification_custom_file,
        );
    }

    /// Evaluate policy, record it and deliver when allowed.
    pub(crate) fn dispatch_desktop(
        &mut self,
        kind: &'static str,
        cwd: &Path,
        title: &str,
        body: &str,
        force_focus: bool,
    ) -> DeliveryDecision {
        self.dispatch_scoped(kind, cwd, title, body, force_focus, "")
    }

    /// [`Self::dispatch_desktop`] for a banner that belongs to `scope` (a session): the first
    /// approval of a session is never held back by the burst limit, and later ones are summed up.
    pub(crate) fn dispatch_scoped(
        &mut self,
        kind: &'static str,
        cwd: &Path,
        title: &str,
        body: &str,
        force_focus: bool,
        scope: &str,
    ) -> DeliveryDecision {
        let mut decision = self.delivery_decision(kind, cwd, force_focus);
        if decision.desktop {
            let now = now_secs();
            let key = format!("{kind}\u{1f}{scope}\u{1f}{title}\u{1f}{body}");
            self.attention
                .notify
                .recent_announcements
                .retain(|(_, at)| now.saturating_sub(*at) < 60);
            let duplicate = self
                .attention
                .notify
                .recent_announcements
                .iter()
                .any(|(other, at)| *other == key && now.saturating_sub(*at) < 5);
            let burst = self.attention.notify.recent_announcements.len() >= 5;
            let first_of_session = kind == "approval"
                && self
                    .attention
                    .notify
                    .approval_banner_sessions
                    .insert(scope.to_owned());
            if (duplicate || burst) && !first_of_session {
                if burst && kind == "approval" && !duplicate {
                    self.announce_waiting_summary(decision, now);
                }
                decision.desktop = false;
                decision.sound = false;
                decision.blocked = Some(DeliveryBlock::Cooldown);
            } else {
                self.attention.notify.recent_announcements.push((key, now));
            }
        }
        self.record_delivery(kind, decision);
        // The newest toast, raised by the caller, names the session a tapped push opens.
        let session = self
            .attention
            .notify
            .toasts
            .first()
            .map(|toast| toast.session_id.clone())
            // Only a chat can be opened on the phone.
            .filter(|target| !crate::pr_notice::is_pr_target(target));
        self.push_to_phones(kind, decision, title, body, session.as_deref());
        if decision.desktop {
            self.send_banner(kind, decision, title, body);
        }
        decision
    }

    fn send_banner(
        &mut self,
        kind: &'static str,
        decision: DeliveryDecision,
        title: &str,
        body: &str,
    ) {
        #[cfg(any(test, feature = "test-support"))]
        self.attention
            .notify
            .banners
            .push((title.to_owned(), body.to_owned()));
        let sound = self.delivery_sound_choice(kind, decision);
        self.spawn_desktop_worker(title.to_owned(), body.to_owned(), sound);
    }

    /// One "N agents need you" banner a minute stands for the approvals a burst held back.
    fn announce_waiting_summary(&mut self, decision: DeliveryDecision, now: u64) {
        let waiting = self.attention.notify.approval_banner_sessions.len();
        if waiting < 2
            || self
                .attention
                .notify
                .approval_summary_at
                .is_some_and(|at| now.saturating_sub(at) < 60)
        {
            return;
        }
        self.attention.notify.approval_summary_at = Some(now);
        let title = crate::i18n::tr_args(
            "chat_agents.banner.many",
            &[("n", crate::i18n::Arg::Usize(waiting))],
        );
        self.push_to_phones("approval", decision, &title, "", None);
        self.send_banner("approval", decision, &title, "");
    }

    /// The person pressed, typed, scrolled or moved the pointer in this window.
    pub(crate) fn note_user_input(&mut self) {
        self.attention.notify.last_input = Some(self.store.clock.now());
    }

    /// Nobody has used the window for [`PRESENCE_IDLE`].
    fn user_idle(&self) -> bool {
        self.attention
            .notify
            .last_input
            .is_none_or(|at| self.store.clock.since(at) >= PRESENCE_IDLE)
    }

    /// Send the same notice to paired phones that turned notifications on. It follows the
    /// desktop switches, except that being in front only holds it back while the person is
    /// there: an approval goes at once, anything else once the window has been left alone.
    pub(crate) fn push_to_phones(
        &mut self,
        kind: &str,
        decision: DeliveryDecision,
        title: &str,
        body: &str,
        session: Option<&str>,
    ) {
        let now = match decision.blocked {
            None | Some(DeliveryBlock::Unsupported) => true,
            Some(DeliveryBlock::WindowFocused) => kind == "approval" || self.user_idle(),
            Some(_) => return,
        };
        // A toast may name a terminal pane rather than a session.
        let session = session
            .filter(|id| self.chats.sessions.iter().any(|session| session.id == *id))
            .map(str::to_owned);
        if now {
            self.send_push(title.to_owned(), body.to_owned(), session);
            return;
        }
        if self.attention.notify.held_pushes.len() >= HELD_PUSHES {
            self.attention.notify.held_pushes.remove(0);
        }
        self.attention.notify.held_pushes.push(HeldPush {
            at: self.store.clock.now(),
            title: title.to_owned(),
            body: body.to_owned(),
            session,
        });
    }

    /// Send held notices once the window has been left alone; input since then means the
    /// person saw them.
    fn flush_held_pushes(&mut self) {
        if self.attention.notify.held_pushes.is_empty() {
            return;
        }
        if let Some(input) = self.attention.notify.last_input {
            self.attention
                .notify
                .held_pushes
                .retain(|held| held.at >= input);
        }
        if self.user_idle() {
            for held in std::mem::take(&mut self.attention.notify.held_pushes) {
                self.send_push(held.title, held.body, held.session);
            }
        }
    }

    fn send_push(&mut self, title: String, body: String, session: Option<String>) {
        #[cfg(any(test, feature = "test-support"))]
        self.attention
            .notify
            .sent_pushes
            .push((title.clone(), session.clone()));
        if !host_delivery_allowed() {
            return;
        }
        let data_dir = self.host.data_dir.clone();
        std::thread::spawn(move || {
            if let Err(err) =
                lumen_companion::pwa::push_notify(&data_dir, &title, &body, session.as_deref())
            {
                eprintln!("lumen: {err}");
            }
        });
    }

    /// Phone notices sent so far, as (title, session id).
    #[cfg(any(test, feature = "test-support"))]
    pub fn sent_phone_notices(&self) -> &[(String, Option<String>)] {
        &self.attention.notify.sent_pushes
    }

    /// macOS does not say which banner was clicked, and `target` is the newest one's. With
    /// several things waiting, show the list instead of guessing.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn open_clicked_notice(&mut self, target: &str) {
        if self.attention_count() > 1 {
            self.ws.nav.overlay = crate::NavOverlay::Attention;
        } else if !self.open_notice_target(target) {
            self.open_inbox();
        }
    }

    /// Banners that passed the policy, as `(title, body)`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn sent_banners(&self) -> &[(String, String)] {
        &self.attention.notify.banners
    }

    /// Open what a clicked macOS banner named and bring this window forward.
    fn take_notification_click(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        if self.attention.notify.click_watch {
            let path = notifier::click_file(&self.host.data_dir);
            if let Ok(target) = std::fs::read_to_string(&path) {
                let _ = std::fs::remove_file(path);
                self.open_clicked_notice(target.trim());
                self.request_window_command(lumen_input::WindowCommand::Raise);
                return true;
            }
        }
        false
    }

    /// The count for the Dock icon: unread workspaces while the setting is on, or what was
    /// last set over IPC. Zero clears the badge.
    pub fn dock_badge_count(&self) -> usize {
        if let Some(count) = self.attention.notify.badge_override {
            return count;
        }
        let shown = self.app.settings_ui.prefs.dock_unread;
        if shown {
            self.unread_workspace_count()
        } else {
            0
        }
    }

    /// Keep the Linux launcher badge in step; macOS reads [`Self::dock_badge_count`] itself.
    fn sync_launcher_badge(&mut self) {
        let count = self.dock_badge_count();
        if count != self.attention.notify.badge_sent && host_delivery_allowed() {
            self.attention.notify.badge_sent = count;
            if cfg!(all(unix, not(target_os = "macos"))) {
                std::thread::spawn(move || os::set_badge(count));
            }
        }
    }

    /// Capabilities and live state of notifications for the settings status card.
    pub fn notification_status(&self) -> NotificationStatus {
        let prefs = &self.app.settings_ui.prefs;
        let decision = self.delivery_decision("turn", &self.ws.cwd, false);
        let (badge_supported, badge_note) = os::badge_support();
        NotificationStatus {
            platform: os::platform(),
            backend: os::backend(),
            desktop_supported: os::desktop_supported(),
            tool_available: os::tool_available(),
            sound_supported: os::sound_supported(),
            badge_supported,
            badge_note,
            badge_count: self.badge_count(),
            permission_note: os::permission_note(),
            enabled: self.attention.notifications,
            turn_enabled: prefs.notify_turn,
            agent_enabled: prefs.notify_agent,
            approval_enabled: prefs.notify_approval,
            error_enabled: prefs.notify_error,
            job_enabled: prefs.notify_job,
            sound_enabled: prefs.notify_sound,
            dnd: prefs.dnd,
            quiet_hours: prefs.quiet_hours,
            quiet_hours_active: self.quiet_hours_active(),
            quiet_window: format_quiet_window(prefs.quiet_start, prefs.quiet_end),
            workspace_muted: self.workspace_muted(),
            window_focused: self.attention.notify.window_focused,
            desktop_ready: decision.desktop,
            blocked_by: decision.blocked,
            last_delivery: self
                .attention
                .notify
                .last_delivery
                .as_ref()
                .map(describe_last_delivery),
        }
    }

    /// Unread count a dock/taskbar badge would show; 0 when nothing waits.
    pub fn badge_count(&self) -> usize {
        self.unread_count()
    }

    /// Ask the OS to set the dock/taskbar badge to `count`; returns false where unsupported.
    pub fn set_badge_count(&mut self, count: usize) -> bool {
        self.attention.notify.badge_override = Some(count);
        cfg!(target_os = "macos") || os::set_badge(count)
    }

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
        let body = &crate::error_text::localize(body);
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
    fn settle_answered_approvals(&mut self, pending: &HashSet<u64>) {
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

    fn record_approval_needed(&mut self, pending: &PendingApproval) {
        let session_id = self
            .approval_session(pending)
            .unwrap_or_else(|| self.active_session_id());
        let cwd = self.approval_cwd(pending);
        let title = crate::i18n::tr_args(
            "state.msg.approval_needed_tool",
            &[(
                "tool",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&tool_display_name(&pending.tool))),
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
            self.settings_note(crate::i18n::tr_with(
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
                StatusMessage::info(crate::i18n::tr("state.msg.read_notifications_cleared"));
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

fn describe_last_delivery(last: &LastDelivery) -> String {
    // No system tells Lumen whether a banner appeared, so this never says "sent".
    let outcome = if last.delivered && last.failed.load(Ordering::SeqCst) {
        crate::i18n::tr("settings_a.notify.last_failed")
    } else if last.delivered {
        crate::i18n::tr("settings_a.notify.last_handed")
    } else if let Some(block) = last.blocked {
        crate::i18n::tr_with(
            "korean.msg.suppressed",
            &[("reason", &crate::i18n::tr_source(block.label()))],
        )
    } else {
        "suppressed".to_owned()
    };
    format!("{} · {outcome}", last.kind)
}

/// The name a person reads for a tool id (`run_command` → "Run command"), as the approval card
/// shows it. Unknown ids read as their words.
fn tool_display_name(name: &str) -> String {
    let id = format!("tool.name.{name}");
    let known = crate::i18n::tr(&id);
    if known != id {
        return known.to_string();
    }
    let words = name.replace(['_', '-'], " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tool_name_tests {
    #[test]
    fn notifications_name_tools_in_words_not_ids() {
        assert_eq!(super::tool_display_name("my_own_tool"), "My own tool");
        assert_ne!(super::tool_display_name("run_command"), "run_command");
        assert_ne!(
            super::tool_display_name("replace_in_file"),
            "replace_in_file"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_window_handles_same_day_and_midnight_wrap() {
        assert!(minutes_in_quiet_window(22 * 60, 7 * 60, 23 * 60));
        assert!(minutes_in_quiet_window(22 * 60, 7 * 60, 6 * 60));
        assert!(!minutes_in_quiet_window(22 * 60, 7 * 60, 12 * 60));
        assert!(minutes_in_quiet_window(9 * 60, 17 * 60, 9 * 60));
        assert!(!minutes_in_quiet_window(9 * 60, 17 * 60, 17 * 60));
        assert!(!minutes_in_quiet_window(600, 600, 600));
    }

    #[test]
    fn minutes_of_day_format_and_parse() {
        assert_eq!(format_minutes_of_day(22 * 60), "22:00");
        assert_eq!(format_minutes_of_day(7 * 60 + 5), "07:05");
        assert_eq!(parse_minutes_of_day("22:00"), Some(1320));
        assert_eq!(parse_minutes_of_day("7:05"), Some(425));
        assert_eq!(parse_minutes_of_day("7"), Some(420));
        assert_eq!(parse_minutes_of_day("24:00"), None);
        assert_eq!(parse_minutes_of_day("12:60"), None);
    }

    #[test]
    fn a_banner_handed_to_the_system_is_never_reported_as_sent() {
        let dir = lumen_core::testutil::TestDir::new("notify-unconfirmed");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.attention.notifications = true;
        state.send_test_notification();
        let status = state.notification_status();
        if status.desktop_supported {
            assert_eq!(
                status.last_delivery.as_deref(),
                Some("test · handed to the system, not confirmed")
            );
        }
        assert!(!status.last_delivery.unwrap_or_default().contains("sent"));
    }
}
