//! Whether and how a notification leaves the app: quiet hours, desktop banners, phone pushes and the dock badge.

use super::*;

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

/// Without input for this long, a focused window counts as unattended and phones are told.
pub(crate) const PRESENCE_IDLE: Duration = Duration::from_secs(60);

/// Phone notices kept while waiting for the window to fall idle.
pub(super) const HELD_PUSHES: usize = 5;

/// A notice for phones that the person may still be looking at on screen.
#[derive(Debug)]
pub(super) struct HeldPush {
    pub(super) at: Instant,
    pub(super) title: String,
    pub(super) body: String,
    pub(super) session: Option<String>,
}

/// Minutes east of UTC on this machine now.
pub(crate) fn local_utc_offset_minutes() -> i32 {
    local_utc_offset_minutes_at(i64::try_from(now_secs()).unwrap_or(i64::MAX))
}

/// Minutes east of UTC the clock of this machine shows at `unix` (DST depends on the date).
pub(crate) fn local_utc_offset_minutes_at(unix: i64) -> i32 {
    clock::local_offset_minutes_at(unix)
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

pub(super) fn describe_last_delivery(last: &LastDelivery) -> String {
    // No system tells Lumen whether a banner appeared, so this never says "sent".
    let outcome = if last.delivered && last.failed.load(Ordering::SeqCst) {
        lumen_i18n::tr("settings_a.notify.last_failed")
    } else if last.delivered {
        lumen_i18n::tr("settings_a.notify.last_handed")
    } else if let Some(block) = last.blocked {
        lumen_i18n::tr_with(
            "korean.msg.suppressed",
            &[("reason", &lumen_i18n::tr_source(block.label()))],
        )
    } else {
        "suppressed".to_owned()
    };
    format!("{} · {outcome}", last.kind)
}

/// The name a person reads for a tool id (`run_command` → "Run command"), as the approval card
/// shows it. Unknown ids read as their words.
pub(super) fn tool_display_name(name: &str) -> String {
    let id = format!("tool.name.{name}");
    let known = lumen_i18n::tr(&id);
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
    pub(crate) fn spawn_desktop_worker(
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
        std::thread::spawn(lumen_i18n::inherit(move || {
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

    pub(super) fn send_banner(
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
    pub(super) fn announce_waiting_summary(&mut self, decision: DeliveryDecision, now: u64) {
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
        let title = lumen_i18n::tr_args(
            "chat_agents.banner.many",
            &[("n", lumen_i18n::Arg::Usize(waiting))],
        );
        self.push_to_phones("approval", decision, &title, "", None);
        self.send_banner("approval", decision, &title, "");
    }

    /// The person pressed, typed, scrolled or moved the pointer in this window.
    pub(crate) fn note_user_input(&mut self) {
        self.attention.notify.last_input = Some(self.store.clock.now());
    }

    /// Nobody has used the window for [`PRESENCE_IDLE`].
    pub(super) fn user_idle(&self) -> bool {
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
    pub(super) fn flush_held_pushes(&mut self) {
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

    pub(super) fn send_push(&mut self, title: String, body: String, session: Option<String>) {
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
    pub(super) fn take_notification_click(&mut self) -> bool {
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
    pub(super) fn sync_launcher_badge(&mut self) {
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
}
