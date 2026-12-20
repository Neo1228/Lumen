//! First-run setup flow: welcome, provider check, approval mode and open folder.
//!
//! The flow shows once (the `onboarding.json` marker in the data directory records it) and can
//! be reopened from the command palette at any time. Language follows the Settings page language.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use crate::approvals::ApprovalMode;
use crate::{SettingsPane, State};

/// Marker file in the data directory.
pub(crate) const FILE: &str = "onboarding.json";
const MAX_BYTES: u64 = 4096;
const FIELD_LIMIT: usize = 400;

/// Steps of the first-run flow, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnboardingStep {
    #[default]
    Welcome,
    Language,
    Theme,
    Provider,
    Notifications,
    Integrations,
    AgentSurface,
    Approval,
    Folder,
}

impl OnboardingStep {
    pub const ALL: [Self; 9] = [
        Self::Welcome,
        Self::Language,
        Self::Theme,
        Self::Provider,
        Self::Notifications,
        Self::Integrations,
        Self::AgentSurface,
        Self::Approval,
        Self::Folder,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Welcome => 0,
            Self::Language => 1,
            Self::Theme => 2,
            Self::Provider => 3,
            Self::Notifications => 4,
            Self::Integrations => 5,
            Self::AgentSurface => 6,
            Self::Approval => 7,
            Self::Folder => 8,
        }
    }

    pub const fn next(self) -> Option<Self> {
        let at = self.index() + 1;
        if at < Self::ALL.len() {
            Some(Self::ALL[at])
        } else {
            None
        }
    }

    pub const fn previous(self) -> Option<Self> {
        match self.index().checked_sub(1) {
            Some(at) => Some(Self::ALL[at]),
            None => None,
        }
    }
}

/// What the integrations step found on this machine. Probed when the step opens, never while
/// drawing: each check scans `PATH` or reads the stored credentials.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IntegrationProbe {
    git: bool,
    github_cli: bool,
    linear: bool,
}

/// What the provider step reports: the selected provider and whether it can run right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCheck {
    pub provider: String,
    pub model: String,
    pub ready: bool,
    /// Why it is not ready, or a short confirmation.
    pub detail: String,
    /// Environment variable that holds a key, when one is set.
    pub env_key: Option<&'static str>,
}

/// Provider API-key variables the check looks for, in priority order.
const KEY_ENV: [&str; 5] = [
    "OPENGATEWAY_API_KEY",
    "OPENGATEWAY_API_KEYS",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
];

fn env_key() -> Option<&'static str> {
    KEY_ENV
        .iter()
        .copied()
        .find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    seen: bool,
}

#[derive(Debug)]
pub struct OnboardingState {
    seen: bool,
    active: bool,
    step: OnboardingStep,
    pub(crate) folder: TextField,
    folder_error: Option<String>,
    /// The "Skip onboarding?" confirmation is showing in the footer.
    skip_confirm: bool,
    /// Result of the last integrations probe.
    integrations: IntegrationProbe,
    /// Data directory the `seen` marker was loaded from.
    dir: PathBuf,
}

impl OnboardingState {
    /// Read the marker for `data_dir`; a missing or damaged marker means "not seen yet".
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let seen = fs::metadata(&path)
            .ok()
            .filter(|meta| meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read_to_string(&path).ok())
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .is_some_and(|saved| saved.seen);
        Self {
            seen,
            active: false,
            step: OnboardingStep::Welcome,
            folder: folder_field(""),
            folder_error: None,
            skip_confirm: false,
            integrations: IntegrationProbe::default(),
            dir: data_dir.to_path_buf(),
        }
    }

    fn save(&self) {
        let _ = fs::create_dir_all(&self.dir);
        let text = serde_json::to_string(&Saved { seen: self.seen })
            .unwrap_or_else(|_| "{\"seen\":true}".to_owned());
        let _ = lumen_core::fsutil::write_atomic(&self.dir.join(FILE), text);
    }

    #[must_use]
    pub const fn seen(&self) -> bool {
        self.seen
    }

    #[must_use]
    pub const fn active(&self) -> bool {
        self.active
    }

    #[must_use]
    pub const fn step(&self) -> OnboardingStep {
        self.step
    }

    #[must_use]
    pub fn folder_text(&self) -> &str {
        self.folder.text()
    }

    /// True while the skip confirmation replaces the footer buttons.
    #[must_use]
    pub fn skip_confirming(&self) -> bool {
        self.skip_confirm
    }

    /// `git` is on `PATH` (the last probe).
    #[must_use]
    pub const fn has_git(&self) -> bool {
        self.integrations.git
    }

    /// The GitHub CLI is on `PATH` (the last probe).
    #[must_use]
    pub const fn has_github_cli(&self) -> bool {
        self.integrations.github_cli
    }

    /// A Linear key is configured (the last probe).
    #[must_use]
    pub const fn has_linear(&self) -> bool {
        self.integrations.linear
    }

    #[must_use]
    pub fn folder_error(&self) -> Option<&str> {
        self.folder_error.as_deref()
    }
}

fn folder_field(text: &str) -> TextField {
    let mut field = TextField::with_text(Lines::Single, text).with_limit(FIELD_LIMIT);
    field.move_doc_end(false);
    field
}

fn expand_path(raw: &str, cwd: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return crate::util::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(tail) = trimmed.strip_prefix("~/")
        && let Some(home) = crate::util::home_dir()
    {
        return home.join(tail);
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

impl State {
    /// The onboarding flow state.
    #[must_use]
    pub fn onboarding(&self) -> &OnboardingState {
        &self.onboarding
    }

    /// True while the first-run card covers the workspace.
    #[must_use]
    pub fn onboarding_visible(&self) -> bool {
        self.onboarding.active && self.crash_report.is_none()
    }

    /// Arm the card on first run: the marker is absent, this is the desktop app, and the
    /// seed-data flag is not requesting fixture scenes.
    pub(crate) fn arm_first_run_onboarding(&mut self) {
        let headless = std::env::args()
            .any(|arg| matches!(arg.as_str(), "--scene" | "--script" | "--snap" | "--tree"));
        if headless
            || self.onboarding.seen
            || self.sample_data
            || self.onboarding.dir != self.data_dir
        {
            return;
        }
        self.open_onboarding();
    }

    /// Open the onboarding card (first run or from the command palette).
    pub fn open_onboarding(&mut self) {
        self.onboarding.step = OnboardingStep::Welcome;
        self.onboarding.folder = folder_field(&self.cwd.to_string_lossy());
        self.onboarding.folder_error = None;
        self.onboarding.active = true;
        self.onboarding.skip_confirm = false;
        self.picker = crate::types::PickerKind::None;
        self.picker_query.clear();
        self.pending_focus_key = Some("onboarding.step.0".to_owned());
    }

    /// Close the card and remember that it ran.
    pub fn onboarding_finish(&mut self) {
        self.onboarding.active = false;
        self.onboarding.skip_confirm = false;
        if !self.onboarding.seen {
            self.onboarding.seen = true;
        }
        self.onboarding.save();
    }

    pub fn onboarding_skip(&mut self) {
        self.onboarding_finish();
    }

    /// Skip asks first: the footer swaps to "Skip onboarding?" with Skip and keep-going buttons.
    pub fn onboarding_request_skip(&mut self) {
        self.onboarding.skip_confirm = true;
        self.pending_focus_key = Some("onboarding.keep_going".to_owned());
    }

    /// "No, keep going": back to the step.
    pub fn onboarding_cancel_skip(&mut self) {
        self.onboarding.skip_confirm = false;
        self.pending_focus_key = Some("onboarding.skip".to_owned());
    }

    /// Advance one step; finishing the last step closes the card.
    pub fn onboarding_next(&mut self) {
        match self.onboarding.step.next() {
            Some(next) => self.onboarding_go(next),
            None => self.onboarding_finish(),
        }
    }

    pub fn onboarding_back(&mut self) {
        if let Some(previous) = self.onboarding.step.previous() {
            self.onboarding_go(previous);
        }
    }

    /// Jump to a step directly (clamped to the flow).
    pub fn onboarding_go(&mut self, step: OnboardingStep) {
        self.onboarding.step = step;
        self.onboarding.skip_confirm = false;
        self.onboarding.folder_error = None;
        self.pending_focus_key = Some(if step == OnboardingStep::Folder {
            "onboarding.folder".to_owned()
        } else {
            format!("onboarding.step.{}", step.index())
        });
        match step {
            OnboardingStep::Folder => {
                let current = self.cwd.to_string_lossy().into_owned();
                self.onboarding.folder = folder_field(&current);
            }
            OnboardingStep::Integrations => self.onboarding_probe_integrations(),
            _ => {}
        }
    }

    /// Look for `git`, the GitHub CLI and a Linear key again ("Re-check" on the step).
    pub fn onboarding_probe_integrations(&mut self) {
        self.onboarding.integrations = IntegrationProbe {
            git: lumen_workspace::open_in::on_path("git"),
            github_cli: lumen_workspace::open_in::on_path("gh"),
            linear: lumen_integrations::forge::linear_configured(),
        };
    }

    /// Theme choice of the appearance step: `0` follows the system, `1` is dark, `2` is light.
    pub fn onboarding_set_theme(&mut self, choice: usize) {
        match choice {
            0 => self.set_theme_follow_system(true),
            1 => self.set_theme(true),
            _ => self.set_theme(false),
        }
    }

    /// The appearance choice in effect now, numbered as [`Self::onboarding_set_theme`].
    #[must_use]
    pub fn onboarding_theme(&self) -> usize {
        if self.settings_ui.prefs.follow_system_theme {
            0
        } else if self.theme_dark {
            1
        } else {
            2
        }
    }

    /// Where new agents open, from the chat-or-terminal step.
    pub fn onboarding_set_surface(&mut self, surface: crate::AgentSurface) {
        self.set_agent_default_surface(surface);
    }

    /// Turn desktop notifications on or off from the notifications step.
    pub fn onboarding_set_notifications(&mut self, on: bool) {
        self.set_notifications(on);
    }

    /// Fire the sample notification of the notifications step.
    pub fn onboarding_send_test_notification(&mut self) {
        self.send_test_notification();
    }

    /// `git` is on `PATH`; probed once per run because the landing asks on every frame.
    #[must_use]
    pub fn git_installed(&self) -> bool {
        static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *FOUND.get_or_init(|| lumen_workspace::open_in::on_path("git"))
    }

    /// Open the Git download page (the landing's "Install Git" link).
    pub fn open_git_download_page(&mut self) {
        let _ = crate::os::open_in_browser("https://git-scm.com/downloads");
    }

    /// Open Settings > Integrations and close the flow.
    pub fn onboarding_open_integrations(&mut self) {
        self.onboarding_finish();
        self.show_settings_pane(SettingsPane::Integrations);
    }

    /// The provider step's status: selected provider/model, readiness and key hint.
    #[must_use]
    pub fn onboarding_provider_check(&self) -> ProviderCheck {
        let provider = self.provider_label();
        let model = self.model_label();
        let env_key = env_key();
        let selected = self.selected_model();
        let ready = selected.is_some_and(|spec| spec.available);
        let detail = match selected {
            Some(_) if ready => match env_key {
                Some(name) => format!("{name} found in environment"),
                None => "Provider ready".to_owned(),
            },
            Some(spec) if !spec.note.trim().is_empty() => spec.note.clone(),
            Some(_) => "Provider is not configured".to_owned(),
            None => "No provider selected".to_owned(),
        };
        ProviderCheck {
            provider,
            model,
            ready,
            detail,
            env_key,
        }
    }

    /// Pick an approval mode from the approval step.
    pub fn onboarding_set_approval(&mut self, mode: ApprovalMode) {
        self.set_approval_mode(mode);
    }

    /// Open the workspace folder typed in the folder step and finish the flow.
    pub fn onboarding_open_folder(&mut self) {
        let raw = self.onboarding.folder.text().trim().to_owned();
        if raw.is_empty() {
            self.onboarding.folder_error = Some("Enter a folder path".to_owned());
            return;
        }
        let target = expand_path(&raw, &self.cwd);
        if !target.is_dir() {
            self.onboarding.folder_error = Some(format!("Not a folder: {}", target.display()));
            return;
        }
        let before = self.cwd.clone();
        self.set_workspace(&target);
        if self.cwd == before && fs::canonicalize(&target).ok() != Some(before.clone()) {
            self.onboarding.folder_error = Some(
                "Could not open that folder (save or discard the editor buffer first)".to_owned(),
            );
            return;
        }
        self.onboarding.folder_error = None;
        self.onboarding_finish();
    }

    /// Close the flow and open the provider settings pane.
    pub fn onboarding_open_settings(&mut self) {
        self.onboarding_finish();
        self.show_settings_pane(SettingsPane::Agent);
    }

    fn edit_onboarding_folder(&mut self, key: &KeyInput) {
        let before = self.onboarding.folder.revision();
        crate::composer_field::field::edit_field_key(&mut self.onboarding.folder, key);
        if self.onboarding.folder.revision() != before {
            self.onboarding.folder_error = None;
        }
    }

    /// Keys while the onboarding card is open: text edits the folder field, Enter advances (or
    /// opens the folder on the last step), Left/Right move between steps, Escape asks before
    /// skipping (the same confirmation as the Skip button). Tab and Shift+Tab stay with the
    /// focus system for normal traversal; every key is consumed while the card is modal.
    pub fn onboarding_key(&mut self, key: &KeyInput) -> bool {
        if !self.onboarding.active {
            return false;
        }
        if self.onboarding.skip_confirm {
            // The confirmation takes every key: Escape and Enter keep going, never skip.
            if matches!(key, KeyInput::Escape | KeyInput::Enter) {
                self.onboarding_cancel_skip();
            }
            return true;
        }
        match key {
            KeyInput::Escape => self.onboarding_request_skip(),
            KeyInput::Enter => {
                if self.onboarding.step == OnboardingStep::Folder {
                    self.onboarding_open_folder();
                } else {
                    self.onboarding_next();
                }
            }
            KeyInput::Tab | KeyInput::BackTab => {}
            KeyInput::Left if self.onboarding.step != OnboardingStep::Folder => {
                self.onboarding_back();
            }
            KeyInput::Right if self.onboarding.step != OnboardingStep::Folder => {
                self.onboarding_next();
            }
            _ if self.onboarding.step == OnboardingStep::Folder => {
                self.edit_onboarding_folder(key);
            }
            _ => {}
        }
        true
    }

    /// True while a modal dialog (crash report or onboarding) owns the keyboard.
    pub fn modal_open(&self) -> bool {
        self.crash_report.is_some()
            || self.platform_modal_open()
            || self.onboarding.active
            || self.tour.open
            || self.overlay_dialogs.any_open()
            || self.agent_status_consent_pending()
            || self.agent_command_prompt().is_some()
    }

    /// Route a key to the active modal dialog; true when one consumed it.
    pub fn modal_key(&mut self, key: &KeyInput) -> bool {
        if self.agent_command_prompt().is_some() {
            match key {
                KeyInput::Escape => self.agent_command_cancel(),
                KeyInput::Enter => self.agent_command_confirm(),
                _ => {}
            }
            return true;
        }
        if self.agent_status_consent_pending() {
            match key {
                KeyInput::Escape => self.agent_status_cancel_consent(),
                KeyInput::Enter => self.agent_status_confirm_hooks(),
                _ => {}
            }
            return true;
        }
        if self.overlay_dialogs.any_open() {
            return self.overlay_modal_key(key);
        }
        if self.tour.open {
            return self.tour_key(key);
        }
        if self.crash_report.is_some() {
            return self.crash_key(key);
        }
        if self.platform_modal_open() {
            return self.platform_modal_key(key);
        }
        self.onboarding_key(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-onboarding", name)
    }

    #[test]
    fn marker_round_trips_and_first_run_arms_once() {
        let dir = temp_dir("marker");
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data.clone());
        state.arm_first_run_onboarding();
        assert!(state.onboarding_visible());
        assert_eq!(state.onboarding().step(), OnboardingStep::Welcome);
        for expected in &OnboardingStep::ALL[1..] {
            state.onboarding_next();
            assert_eq!(state.onboarding().step(), *expected);
        }
        assert_eq!(state.onboarding().step(), OnboardingStep::Folder);
        state.onboarding_next();
        assert!(!state.onboarding_visible());
        assert!(state.onboarding().seen());
        assert!(data.join(FILE).is_file());
        let mut again = State::new_with_data_dir(data.clone());
        again.arm_first_run_onboarding();
        assert!(!again.onboarding_visible());
        again.open_onboarding();
        assert!(again.onboarding_visible());
        assert_eq!(again.onboarding().step(), OnboardingStep::Welcome);
        again.onboarding_skip();
        assert!(!again.onboarding_visible());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn steps_are_numbered_in_order_and_link_both_ways() {
        for (at, step) in OnboardingStep::ALL.iter().enumerate() {
            assert_eq!(step.index(), at);
            assert_eq!(step.next(), OnboardingStep::ALL.get(at + 1).copied());
            assert_eq!(
                step.previous(),
                at.checked_sub(1).map(|prev| OnboardingStep::ALL[prev])
            );
        }
    }

    #[test]
    fn setting_steps_change_the_settings_they_name() {
        let dir = temp_dir("settings-steps");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.open_onboarding();
        for (choice, dark) in [(1, true), (2, false)] {
            state.onboarding_set_theme(choice);
            assert_eq!(state.onboarding_theme(), choice);
            assert_eq!(state.theme_is_dark(), dark);
        }
        state.onboarding_set_theme(0);
        assert_eq!(state.onboarding_theme(), 0);
        for surface in crate::AgentSurface::ALL {
            state.onboarding_set_surface(surface);
            assert_eq!(state.pane_prefs().agent_default_surface, surface);
        }
        state.onboarding_set_notifications(false);
        assert!(!state.notification_status().enabled);
        state.onboarding_set_notifications(true);
        assert!(state.notification_status().enabled);
        // Entering the integrations step probes once; the probe never runs while drawing.
        state.onboarding_go(OnboardingStep::Integrations);
        assert_eq!(
            state.onboarding().has_git(),
            lumen_workspace::open_in::on_path("git")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skip_button_confirms_and_keys_only_cancel_the_confirmation() {
        let dir = std::env::temp_dir().join(format!("lumen-onboard-skip-{}", std::process::id()));
        let mut state = State::new_with_data_dir(dir.clone());
        state.open_onboarding();
        state.onboarding_request_skip();
        assert!(state.onboarding().skip_confirming());
        assert!(state.onboarding_key(&KeyInput::Enter));
        assert!(state.onboarding_visible() && !state.onboarding().skip_confirming());
        state.onboarding_request_skip();
        assert!(state.onboarding_key(&KeyInput::Escape));
        assert!(state.onboarding_visible() && !state.onboarding().skip_confirming());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_step_reports_missing_directories_and_keeps_flow_open() {
        let dir = temp_dir("missing");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        state.open_onboarding();
        state.onboarding_go(OnboardingStep::Folder);
        assert!(state.onboarding_key(&KeyInput::SelectAll));
        assert!(state.onboarding_key(&KeyInput::Backspace));
        for _ in 0..200 {
            state.onboarding_key(&KeyInput::Backspace);
        }
        assert!(state.onboarding_key(&KeyInput::Text("~/definitely-not-here-xyz".to_owned())));
        state.onboarding_open_folder();
        assert!(state.onboarding_visible());
        assert!(state.onboarding().folder_error().is_some());
        assert!(state.onboarding_key(&KeyInput::Escape));
        assert!(state.onboarding_visible() && state.onboarding().skip_confirming());
        assert!(state.onboarding_key(&KeyInput::Escape));
        assert!(state.onboarding_visible() && !state.onboarding().skip_confirming());
        assert!(state.onboarding_key(&KeyInput::Tab));
        assert_eq!(state.onboarding().step(), OnboardingStep::Folder);
        let _ = fs::remove_dir_all(&dir);
    }
}
