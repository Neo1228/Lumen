//! App-wide settings, keys, updates, platform services and dialogs.

use std::path::Path;

use super::deep_links::DeepLinkState;
use crate::crash::CrashReport;
use crate::keymap;
use crate::onboarding::OnboardingState;
use crate::overlay_dialogs::OverlayDialogs;
use crate::platform;
use crate::settings::SettingsUi;
use crate::updates;

/// App-wide settings, keys, updates, platform services and dialogs.
pub(crate) struct AppShell {
    pub(crate) theme_dark: bool,
    /// Settings page navigation, search, preferences and the state of its panes.
    pub(crate) settings_ui: SettingsUi,
    /// First-run onboarding card and its seen marker.
    pub(crate) onboarding: OnboardingState,
    /// Update check state for the About pane.
    pub(crate) updates: updates::UpdatesState,
    /// Platform services: updater flow, telemetry, crash dialog, local IPC.
    pub(crate) platform: platform::PlatformState,
    /// Product dialogs: shortcut sheet, what's new, update, trust, confirm, export, notifications,
    /// large paste.
    pub(crate) overlay_dialogs: OverlayDialogs,
    /// Crash record left by the previous run, shown on this start until dismissed.
    pub(crate) crash_report: Option<CrashReport>,
    /// This window started in safe mode; the banner says so.
    pub(crate) safe_mode: bool,
    /// The banner offers "Restart normally" (the first window only).
    pub(crate) restart_offered: bool,
    /// What deep links left for their pages.
    pub(crate) deep_links: DeepLinkState,
    /// Keymap, shortcut recording, closed-tab stack and UI zoom.
    pub(crate) keys: keymap::KeyState,
}

impl AppShell {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            theme_dark: true,
            settings_ui: SettingsUi::new(data_dir),
            onboarding: OnboardingState::load(data_dir),
            updates: updates::UpdatesState::load(data_dir),
            platform: platform::PlatformState::new(data_dir),
            overlay_dialogs: OverlayDialogs::load(data_dir),
            crash_report: None,
            safe_mode: lumen_common::safe_mode::active(),
            restart_offered: crate::safe_mode::first_window(),
            deep_links: DeepLinkState::default(),
            keys: keymap::KeyState::load(data_dir),
        }
    }
}
