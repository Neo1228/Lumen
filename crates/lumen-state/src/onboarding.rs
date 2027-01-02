//! First-run setup flow: provider check, project folder and approval mode.
//!
//! The flow shows once (the `onboarding.json` marker in the data directory records it) and can
//! be reopened from the command palette at any time. Language and theme follow the OS; the other
//! optional choices live in the "Getting started" checklist (`workspaces/setup_guide.rs`).

use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use crate::cli_accounts::CliKind;
use crate::{SettingsPane, State};

/// Marker file in the data directory.
pub(crate) const FILE: &str = "onboarding.json";
/// Left by a command that used the data directory before the desktop app did: whoever came first,
/// the desktop app still finds a new installation.
const NEW_INSTALL_FILE: &str = "new-install";
const MAX_BYTES: u64 = 4096;
const FIELD_LIMIT: usize = 400;

/// Steps of the first-run flow, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnboardingStep {
    #[default]
    Provider,
    Folder,
    Approval,
}

impl OnboardingStep {
    pub const ALL: [Self; 3] = [Self::Provider, Self::Folder, Self::Approval];

    pub const fn index(self) -> usize {
        match self {
            Self::Provider => 0,
            Self::Folder => 1,
            Self::Approval => 2,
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
    KEY_ENV.iter().copied().find(|name| {
        lumen_common::proc::login_env::var_os(name).is_some_and(|value| !value.is_empty())
    })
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
    /// The card is out of the way so a sign-in terminal or the key form can be used.
    away: bool,
    step: OnboardingStep,
    pub(crate) folder: TextField,
    folder_error: Option<String>,
    /// Claude and Codex logins found by the last probe; `None` before it ran.
    signed_in: [Option<bool>; 2],
    /// The "Skip onboarding?" confirmation is showing in the footer.
    skip_confirm: bool,
    /// Data directory the `seen` marker was loaded from.
    dir: PathBuf,
}

impl OnboardingState {
    /// Read the marker for `data_dir`; a missing or damaged marker means "not seen yet".
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let saved: Saved = lumen_common::store_file::load_json_capped(&path, MAX_BYTES);
        Self {
            seen: saved.seen,
            active: false,
            away: false,
            step: OnboardingStep::Provider,
            folder: folder_field(""),
            folder_error: None,
            signed_in: [None; 2],
            skip_confirm: false,
            dir: data_dir.to_path_buf(),
        }
    }

    fn save(&self) {
        let _ = fs::create_dir_all(&self.dir);
        let saved = Saved { seen: self.seen };
        let text = serde_json::to_string(&saved).unwrap_or_else(|_| "{\"seen\":true}".to_owned());
        let _ = lumen_core::fsutil::write_atomic(&self.dir.join(FILE), text);
    }

    pub(crate) const fn cli_signed_in(&self, kind: CliKind) -> Option<bool> {
        self.signed_in[kind as usize]
    }

    pub(crate) const fn set_cli_signed_in(&mut self, kind: CliKind, signed_in: bool) {
        self.signed_in[kind as usize] = Some(signed_in);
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

    /// True while the skip confirmation replaces the footer buttons.
    #[must_use]
    pub fn skip_confirming(&self) -> bool {
        self.skip_confirm
    }

    #[must_use]
    pub fn folder_error(&self) -> Option<&str> {
        self.folder_error.as_deref()
    }
}

impl State {
    /// The folder chosen in the system chooser replaces whatever the field held.
    pub(crate) fn onboarding_folder_picked(&mut self, path: &str) {
        self.app.onboarding.folder = folder_field(path);
        self.app.onboarding.folder_error = None;
    }
}

fn folder_field(text: &str) -> TextField {
    let mut field = TextField::with_text(Lines::Single, text).with_limit(FIELD_LIMIT);
    field.move_doc_end(false);
    field
}

/// What the folder step starts with: the launch folder, unless it could not be a project (a
/// Finder launch starts at the file-system root).
fn project_prefill(cwd: &Path) -> String {
    if crate::workspaces::is_project_root(cwd) {
        cwd.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

fn expand_path(raw: &str, cwd: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return lumen_common::host::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(tail) = trimmed.strip_prefix("~/")
        && let Some(home) = lumen_common::host::home_dir()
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
        &self.app.onboarding
    }

    /// True while the first-run card covers the workspace.
    #[must_use]
    pub fn onboarding_visible(&self) -> bool {
        self.app.onboarding.active && !self.app.onboarding.away && self.app.crash_report.is_none()
    }

    /// True while the flow is open but aside, offering the way back.
    #[must_use]
    pub fn onboarding_away(&self) -> bool {
        self.app.onboarding.active && self.app.onboarding.away && self.app.crash_report.is_none()
    }

    /// Put the card aside without ending the flow.
    pub(crate) fn onboarding_step_aside(&mut self) {
        if self.app.onboarding.active {
            self.app.onboarding.away = true;
        }
    }

    /// Back from the terminal or the key form: look again and show the card.
    pub fn onboarding_return(&mut self) {
        if !self.app.onboarding.active {
            return;
        }
        self.app.onboarding.away = false;
        self.layout.pending_focus_key = Some("onboarding.next".to_owned());
        self.connections_check_again();
    }

    pub(crate) fn new_install_marker(&self) -> PathBuf {
        self.host.data_dir.join(NEW_INSTALL_FILE)
    }

    /// Before a command's first save makes the folder look used.
    pub(crate) fn mark_new_install(&self) {
        let marker = self.new_install_marker();
        if self.host.headless && self.host.new_install && !marker.exists() {
            // Without it the sandbox default of a new installation is not set: as before.
            let _ = fs::create_dir_all(&self.host.data_dir);
            let _ = fs::write(marker, "");
        }
    }

    /// Arm the card on first run: the marker is absent, this is the desktop app, and the
    /// seed-data flag is not requesting fixture scenes.
    pub(crate) fn arm_first_run_onboarding(&mut self) {
        let headless = std::env::args()
            .any(|arg| matches!(arg.as_str(), "--scene" | "--script" | "--snap" | "--tree"));
        if headless {
            return;
        }
        let new_install = std::mem::take(&mut self.host.new_install);
        let _ = fs::remove_file(self.new_install_marker());
        if self.app.onboarding.seen
            || self.host.sample_data
            || self.app.onboarding.dir != self.host.data_dir
        {
            return;
        }
        if new_install {
            self.sandbox_new_install();
        }
        self.open_onboarding();
    }

    /// Open the onboarding card (first run or from the command palette).
    pub fn open_onboarding(&mut self) {
        self.app.onboarding.step = OnboardingStep::Provider;
        self.app.onboarding.folder = folder_field(&project_prefill(&self.ws.cwd));
        self.app.onboarding.folder_error = None;
        self.app.onboarding.active = true;
        self.app.onboarding.away = false;
        self.app.onboarding.skip_confirm = false;
        self.palette.close();
        // Enter presses the focused control, so the step's own button has the focus.
        self.layout.pending_focus_key = Some("onboarding.next".to_owned());
        self.connections_probe();
    }

    /// Close the card and remember that it ran.
    pub fn onboarding_finish(&mut self) {
        self.app.onboarding.active = false;
        self.app.onboarding.skip_confirm = false;
        if !self.app.onboarding.seen {
            self.app.onboarding.seen = true;
        }
        self.app.onboarding.save();
    }

    pub fn onboarding_skip(&mut self) {
        self.onboarding_finish();
    }

    /// Skip asks first: the footer swaps to "Skip onboarding?" with Skip and keep-going buttons.
    pub fn onboarding_request_skip(&mut self) {
        self.app.onboarding.skip_confirm = true;
        self.layout.pending_focus_key = Some("onboarding.keep_going".to_owned());
    }

    /// "No, keep going": back to the step.
    pub fn onboarding_cancel_skip(&mut self) {
        self.app.onboarding.skip_confirm = false;
        self.layout.pending_focus_key = Some("onboarding.skip".to_owned());
    }

    /// Advance one step; finishing the last step closes the card.
    pub fn onboarding_next(&mut self) {
        match self.app.onboarding.step.next() {
            Some(next) => self.onboarding_go(next),
            None => self.onboarding_finish(),
        }
    }

    pub fn onboarding_back(&mut self) {
        if let Some(previous) = self.app.onboarding.step.previous() {
            self.onboarding_go(previous);
        }
    }

    /// Jump to a step directly (clamped to the flow).
    pub fn onboarding_go(&mut self, step: OnboardingStep) {
        self.app.onboarding.step = step;
        self.app.onboarding.skip_confirm = false;
        self.app.onboarding.folder_error = None;
        self.layout.pending_focus_key = Some(if step == OnboardingStep::Folder {
            "onboarding.folder".to_owned()
        } else {
            "onboarding.next".to_owned()
        });
        if step == OnboardingStep::Folder {
            self.app.onboarding.folder = folder_field(&project_prefill(&self.ws.cwd));
        }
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
                Some(name) => {
                    lumen_i18n::tr_with("korean.msg.found_in_environment", &[("name", &name)])
                }
                None => lumen_i18n::tr("korean.browser.provider_ready"),
            },
            Some(spec) if !spec.note.trim().is_empty() => spec.note.clone(),
            Some(_) => lumen_i18n::tr("korean.msg.provider_is_not_configured"),
            None => lumen_i18n::tr("korean.msg.no_provider_selected"),
        };
        ProviderCheck {
            provider,
            model,
            ready,
            detail,
            env_key,
        }
    }

    /// Open the folder typed in the folder step as a project and go to the next step.
    pub fn onboarding_open_folder(&mut self) {
        let raw = self.app.onboarding.folder.text().trim().to_owned();
        if raw.is_empty() {
            self.app.onboarding.folder_error =
                Some(lumen_i18n::tr("korean.msg.enter_a_folder_path"));
            return;
        }
        let target = expand_path(&raw, &self.ws.cwd);
        if !target.is_dir() {
            self.app.onboarding.folder_error = Some(lumen_i18n::tr_with(
                "korean.msg.not_a_folder",
                &[("target", &target.display())],
            ));
            return;
        }
        if !crate::workspaces::is_project_root(&target) {
            self.app.onboarding.folder_error =
                Some(lumen_i18n::tr("state_fix.project.home_or_root"));
            return;
        }
        let before = self.ws.cwd.clone();
        self.set_workspace(&target);
        if self.ws.cwd == before && lumen_common::paths::canonicalize(&target).ok() != Some(before)
        {
            self.app.onboarding.folder_error = Some(lumen_i18n::tr(
                "korean.msg.could_not_open_that_folder_save_or_disca",
            ));
            return;
        }
        self.remember_folder_project(&target);
        self.onboarding_next();
    }

    /// Open the accounts pane, where keys and sign-ins are added; the flow waits beside it.
    pub fn onboarding_open_settings(&mut self) {
        self.onboarding_step_aside();
        self.show_settings_pane(SettingsPane::Accounts);
    }

    fn edit_onboarding_folder(&mut self, key: &KeyInput) {
        let before = self.app.onboarding.folder.revision();
        crate::composer_field::field::edit_field_key(&mut self.app.onboarding.folder, key);
        if self.app.onboarding.folder.revision() != before {
            self.app.onboarding.folder_error = None;
        }
    }

    /// Keys while the onboarding card is open: text edits the folder field, Enter advances (or
    /// opens the folder on the folder step), Left/Right move between steps, Escape asks before
    /// skipping (the same confirmation as the Skip button). Tab and Shift+Tab stay with the
    /// focus system for normal traversal; every key is consumed while the card is modal.
    pub fn onboarding_key(&mut self, key: &KeyInput) -> bool {
        if !self.app.onboarding.active || self.app.onboarding.away {
            return false;
        }
        if self.app.onboarding.skip_confirm {
            // The confirmation takes every key: Escape and Enter keep going, never skip.
            if matches!(key, KeyInput::Escape | KeyInput::Enter) {
                self.onboarding_cancel_skip();
            }
            return true;
        }
        match key {
            KeyInput::Escape => self.onboarding_request_skip(),
            KeyInput::Enter => {
                if self.app.onboarding.step == OnboardingStep::Folder {
                    self.onboarding_open_folder();
                } else {
                    self.onboarding_next();
                }
            }
            KeyInput::Tab | KeyInput::BackTab => {}
            KeyInput::Left if self.app.onboarding.step != OnboardingStep::Folder => {
                self.onboarding_back();
            }
            KeyInput::Right if self.app.onboarding.step != OnboardingStep::Folder => {
                self.onboarding_next();
            }
            _ if self.app.onboarding.step == OnboardingStep::Folder => {
                self.edit_onboarding_folder(key);
            }
            _ => {}
        }
        true
    }

    /// True while a modal dialog or confirmation owns the keyboard.
    pub fn modal_open(&self) -> bool {
        self.app.crash_report.is_some()
            || self.platform_modal_open()
            || (self.app.onboarding.active && !self.app.onboarding.away)
            || self.app.overlay_dialogs.any_open()
            || self.agent_status_consent_pending()
            || self.agent_command_prompt().is_some()
            || self.remote_panel().is_some()
            || self.side_confirm_open()
    }

    /// Route a key to the active modal dialog; true when one consumed it. The order is the
    /// paint order, topmost first.
    pub fn modal_key(&mut self, key: &KeyInput) -> bool {
        if self.agent_status_consent_pending() {
            match key {
                KeyInput::Escape => self.agent_status_cancel_consent(),
                KeyInput::Enter => self.agent_status_confirm_hooks(),
                _ => {}
            }
            return true;
        }
        if self.agent_command_prompt().is_some() {
            match key {
                KeyInput::Escape => self.agent_command_cancel(),
                KeyInput::Enter => self.agent_command_confirm(),
                _ => {}
            }
            return true;
        }
        if self.platform_modal_open() {
            return self.platform_modal_key(key);
        }
        if self.app.overlay_dialogs.any_open() {
            return self.overlay_modal_key(key);
        }
        if self.app.crash_report.is_some() {
            return self.crash_key(key);
        }
        if self.onboarding_key(key) {
            return true;
        }
        // An SSH question is painted over the remote panel, so Escape declines it first; its
        // field takes every other key.
        if self.askpass_prompt().is_some() && matches!(key, KeyInput::Escape) {
            self.askpass_answer(false);
            return true;
        }
        // The remote host dialog's fields take their own text; Escape closes it.
        if self.remote_panel().is_some() {
            if matches!(key, KeyInput::Escape) {
                self.remote_panel_close();
            }
            return true;
        }
        // Dialogs that take no other keys of their own: Escape closes them.
        if matches!(key, KeyInput::Escape) && self.close_plain_dialog() {
            return true;
        }
        self.side_confirm_key(key)
    }

    /// Close the topmost of the settings and skills dialogs that only Escape leaves.
    fn close_plain_dialog(&mut self) -> bool {
        if self.pane_prefs().remote_dialog_open {
            self.settings_remote_dialog_close();
        } else if !self.pane_prefs().browser_dialog.is_empty() {
            self.browser_dialog_close();
        } else if self.settings_ui().mcp().catalog_open() {
            self.mcp_catalog_close();
        } else if self.skills_share_path_open().is_some() {
            self.skills_close_share();
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    fn temp_dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-onboarding", name)
    }

    #[test]
    fn marker_round_trips_and_first_run_arms_once() {
        let dir = temp_dir("marker");
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data.clone());
        state.arm_first_run_onboarding();
        assert!(state.onboarding_visible());
        assert_eq!(state.onboarding().step(), OnboardingStep::Provider);
        for expected in &OnboardingStep::ALL[1..] {
            state.onboarding_next();
            assert_eq!(state.onboarding().step(), *expected);
        }
        state.onboarding_next();
        assert!(!state.onboarding_visible());
        assert!(state.onboarding().seen());
        assert!(data.join(FILE).is_file());
        let mut again = State::new_with_data_dir(data);
        again.arm_first_run_onboarding();
        assert!(!again.onboarding_visible());
        again.open_onboarding();
        assert!(again.onboarding_visible());
        again.onboarding_skip();
        assert!(!again.onboarding_visible());
        let _ = fs::remove_dir_all(&dir);
    }

    /// The command line may be the first to use a data folder; the sandbox default of a new
    /// installation then still waits for the desktop app, which settles it once.
    #[test]
    fn a_folder_the_command_line_used_first_is_still_a_new_installation() {
        use lumen_common::sandbox::{Level, enforces_ask_to_leave, has_choice};
        let dir = temp_dir("cli-first");
        for session_only in [true, false] {
            let data = dir.join(format!("data-{session_only}"));
            for _ in 0..2 {
                let mut cli = State::headless_with_data_dir(data.clone());
                cli.set_session_only_writer(session_only);
                cli.new_session();
                cli.save();
                cli.flush_saves();
            }
            assert!(data.join(lumen_core::paths::SESSIONS_FILE).exists());
            assert!(!has_choice(&data), "the command line settles nothing");
            // The marker itself: where the sandbox cannot be had the default says nothing.
            let marked = |data: &Path| {
                State::headless(data.to_path_buf(), crate::HeadlessRun::NoAgent)
                    .host
                    .new_install
            };
            assert!(marked(&data), "{session_only}: the folder says it is new");
            let mut desktop = State::new_with_data_dir(data.clone());
            desktop.arm_first_run_onboarding();
            let confined = desktop.command_sandbox_choice().0 == Level::Workspace;
            assert_eq!(confined, enforces_ask_to_leave(), "{session_only}");
            desktop.set_command_sandbox_choice((Level::Off, false));
            desktop.save();
            desktop.flush_saves();
            drop(desktop);
            assert!(
                !marked(&data),
                "{session_only}: the first start took it out"
            );
            // The marker is gone with the first start, and with it the default.
            fs::remove_file(data.join("command-sandbox.json")).expect("the stored choice");
            let mut again = State::new_with_data_dir(data);
            again.arm_first_run_onboarding();
            assert_eq!(
                again.command_sandbox_choice().0,
                Level::Off,
                "{session_only}"
            );
        }
    }

    /// A store without the marker was made by an earlier release: nothing changes there.
    #[test]
    fn a_folder_an_earlier_release_used_is_not_a_new_installation() {
        let dir = temp_dir("old-install");
        let data = dir.join("data");
        fs::create_dir_all(&data).expect("data dir");
        fs::write(
            data.join(lumen_core::paths::SESSIONS_FILE),
            include_str!("tests/golden/store_v4.json"),
        )
        .expect("store");
        let mut state = State::new_with_data_dir(data.clone());
        state.arm_first_run_onboarding();
        assert!(!lumen_common::sandbox::has_choice(&data));
    }

    #[test]
    fn progress_saved_by_the_long_flow_stays_seen() {
        let dir = temp_dir("long-flow");
        let data = dir.join("data");
        fs::create_dir_all(&data).expect("data dir");
        fs::write(data.join(FILE), "{\"seen\":true}").expect("marker");
        let mut state = State::new_with_data_dir(data);
        state.arm_first_run_onboarding();
        assert!(!state.onboarding_visible() && state.onboarding().seen());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn steps_are_at_most_three_and_link_both_ways() {
        assert!(OnboardingStep::ALL.len() <= 3);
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
    fn skip_button_confirms_and_keys_only_cancel_the_confirmation() {
        let dir = lumen_common::testutil::temp_dir("onboard-skip");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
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
