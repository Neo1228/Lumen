//! The "Getting started" checklist: eleven milestones (nine setup steps and two usage
//! milestones) that make the app useful for parallel agent work. The optional choices the
//! first-run flow leaves to the OS or to defaults are listed here. A milestone is checked from
//! what the app can see (a configured integration, a second repository, a skill) or from an
//! event (a model was chosen, the browser opened, two agents ran at once). Once done it stays
//! done: the set is saved in the data dir so removing a skill later does not undo the progress.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use super::dialog::NavOverlay;
use crate::State;
use crate::settings::SettingsPane;

const FILE: &str = "setup-guide.json";
const MAX_BYTES: u64 = 64 * 1024;
/// How often the derived milestones are re-read.
const CHECK_EVERY: Duration = Duration::from_secs(3);

/// One checklist entry, in the order the dialog lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupMilestone {
    Notifications,
    DefaultAgent,
    Appearance,
    AgentSurface,
    Skills,
    Integrations,
    CodeHosts,
    WorkspaceSetup,
    MultipleRepos,
    TwoTasks,
    Browser,
}

impl SetupMilestone {
    pub const ALL: [Self; 11] = [
        Self::DefaultAgent,
        Self::Notifications,
        Self::Appearance,
        Self::AgentSurface,
        Self::Skills,
        Self::Integrations,
        Self::CodeHosts,
        Self::WorkspaceSetup,
        Self::MultipleRepos,
        Self::TwoTasks,
        Self::Browser,
    ];

    /// Stable id: the saved file and the catalog keys use it.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::DefaultAgent => "default_agent",
            Self::Appearance => "appearance",
            Self::AgentSurface => "agent_surface",
            Self::CodeHosts => "code_hosts",
            Self::Skills => "skills",
            Self::Integrations => "integrations",
            Self::WorkspaceSetup => "workspace_setup",
            Self::MultipleRepos => "multiple_repos",
            Self::TwoTasks => "two_tasks",
            Self::Browser => "browser",
        }
    }

    /// Catalog id of the step's `title`, `desc` or `action` text.
    #[must_use]
    pub fn text_id(self, part: &str) -> String {
        let prefix = match self {
            Self::Appearance | Self::AgentSurface | Self::CodeHosts => "sidebar_home.setup",
            _ => "setup",
        };
        format!("{prefix}.{}.{part}", self.slug())
    }

    /// 1-based position in the list.
    pub fn number(self) -> usize {
        Self::ALL
            .iter()
            .position(|candidate| *candidate == self)
            .map_or(1, |index| index + 1)
    }

    /// All but the last two are setup steps; those are usage milestones.
    pub fn is_setup(self) -> bool {
        self.number() <= SETUP_COUNT
    }

    /// What the detail page's button does.
    pub fn action(self) -> SetupAction {
        match self {
            Self::Notifications => SetupAction::OpenNotifications,
            Self::DefaultAgent => SetupAction::ChooseModel,
            Self::Appearance => SetupAction::OpenAppearance,
            Self::AgentSurface => SetupAction::OpenAgentSurface,
            Self::CodeHosts => SetupAction::OpenCodeHosts,
            Self::Skills => SetupAction::OpenSkills,
            Self::Integrations => SetupAction::OpenIntegrations,
            Self::WorkspaceSetup => SetupAction::OpenRepoSettings,
            Self::MultipleRepos => SetupAction::AddProject,
            Self::TwoTasks => SetupAction::NewWorkspace,
            Self::Browser => SetupAction::OpenBrowser,
        }
    }

    fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.slug() == slug)
    }
}

const SETUP_COUNT: usize = 9;

/// The button of a milestone's detail page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    OpenNotifications,
    ChooseModel,
    OpenAppearance,
    OpenAgentSurface,
    OpenCodeHosts,
    OpenSkills,
    OpenIntegrations,
    OpenRepoSettings,
    AddProject,
    NewWorkspace,
    OpenBrowser,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    done: BTreeSet<String>,
}

#[derive(Debug)]
pub(crate) struct SetupState {
    done: BTreeSet<SetupMilestone>,
    selected: SetupMilestone,
    checked: Option<Instant>,
    loaded: bool,
}

impl Default for SetupState {
    fn default() -> Self {
        Self {
            done: BTreeSet::new(),
            selected: SetupMilestone::Notifications,
            checked: None,
            loaded: false,
        }
    }
}

fn file(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

fn load(dir: &Path) -> BTreeSet<SetupMilestone> {
    let path = file(dir);
    if !std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_BYTES) {
        return BTreeSet::new();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
        .map(|saved| {
            saved
                .done
                .iter()
                .filter_map(|slug| SetupMilestone::from_slug(slug))
                .collect()
        })
        .unwrap_or_default()
}

fn save(dir: &Path, done: &BTreeSet<SetupMilestone>) {
    let saved = Saved {
        done: done.iter().map(|m| m.slug().to_owned()).collect(),
    };
    if let Ok(text) = serde_json::to_string_pretty(&saved)
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = lumen_core::fsutil::write_atomic(&file(dir), text);
    }
}

/// One row of the left list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetupStepView {
    pub milestone: SetupMilestone,
    pub number: usize,
    pub done: bool,
    pub selected: bool,
}

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupGuideView {
    pub steps: Vec<SetupStepView>,
    pub selected: SetupMilestone,
    pub selected_done: bool,
    /// Done and total of the setup group and of the milestone group.
    pub setup: (usize, usize),
    pub milestones: (usize, usize),
    /// What the app sees for the selected step: a model name, a count, a state word.
    pub value: String,
    pub action: SetupAction,
    /// The sidebar row is hidden (the dialog offers to bring it back).
    pub hidden: bool,
}

impl State {
    fn setup_load(&mut self) {
        if !self.ws.nav.setup.loaded {
            self.ws.nav.setup.loaded = true;
            let mut done = load(&self.ws.nav.dir);
            done.extend(self.ws.nav.setup.done.iter().copied());
            self.ws.nav.setup.done = done;
        }
    }

    /// Mark a milestone done for good.
    fn setup_mark(&mut self, milestone: SetupMilestone) {
        self.setup_load();
        if self.ws.nav.setup.done.insert(milestone) {
            save(&self.ws.nav.dir, &self.ws.nav.setup.done);
        }
    }

    /// A project was added (the add dialog or a scan): re-read the repository milestone.
    pub(crate) fn setup_note_repo_added(&mut self) {
        self.ws.nav.setup.checked = None;
    }

    /// The person chose a model that can answer: the default-agent step is done.
    pub(crate) fn setup_note_model_chosen(&mut self) {
        if self.onboarding_provider_check().ready {
            self.setup_mark(SetupMilestone::DefaultAgent);
        }
    }

    /// The browser panel opened.
    pub(crate) fn setup_note_browser_used(&mut self) {
        self.setup_mark(SetupMilestone::Browser);
    }

    fn setup_mcp_count(&self) -> usize {
        self.app.settings_ui.mcp().entries().len()
    }

    fn setup_running_agents(&self) -> usize {
        self.workspace_list_view()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .flat_map(|row| row.marks.iter())
            .filter(|mark| mark.state == super::AgentMarkState::Working)
            .map(|mark| mark.count)
            .sum()
    }

    /// The value shown beside a step, and whether the app sees the step as done right now.
    fn setup_probe(&self, milestone: SetupMilestone) -> (bool, String) {
        match milestone {
            SetupMilestone::Notifications => {
                let prefs = &self.app.settings_ui.prefs;
                let on = prefs.notify_turn || prefs.notify_agent || prefs.notify_approval;
                (on, String::new())
            }
            SetupMilestone::DefaultAgent => {
                let check = self.onboarding_provider_check();
                let value = if check.ready {
                    format!("{} · {}", check.provider, check.model)
                } else {
                    // Naming a model beside "Not done yet" reads as if it were in use.
                    crate::i18n::tr_args(
                        "sidebar_home.setup.default_agent.not_ready",
                        &[("model", crate::i18n::Arg::Str(&check.model))],
                    )
                };
                (check.ready, value)
            }
            SetupMilestone::Appearance => {
                let prefs = &self.app.settings_ui.prefs;
                let chosen = prefs.lang != crate::Lang::System || !prefs.follow_system_theme;
                (chosen, String::new())
            }
            SetupMilestone::AgentSurface => (false, String::new()),
            SetupMilestone::CodeHosts => (
                lumen_integrations::forge::linear_configured()
                    || lumen_workspace::open_in::on_path("gh"),
                String::new(),
            ),
            SetupMilestone::Skills => {
                let (enabled, total) = self.skills_count_enabled();
                (enabled > 0, format!("{enabled}/{total}"))
            }
            SetupMilestone::Integrations => {
                let mcp = self.setup_mcp_count();
                let forge = usize::from(lumen_integrations::forge::linear_configured())
                    + usize::from(lumen_integrations::forge::jira_configured());
                (mcp + forge > 0, (mcp + forge).to_string())
            }
            SetupMilestone::WorkspaceSetup => {
                let root = self
                    .ws
                    .nav
                    .list
                    .repos
                    .iter()
                    .find(|repo| self.ws.cwd.starts_with(&repo.root))
                    .map_or_else(|| self.ws.cwd.clone(), |repo| repo.root.clone());
                let settings = lumen_workspace::repo_config::load(&root);
                let include = root
                    .join(lumen_core::paths::WORKTREE_INCLUDE_FILE)
                    .is_file();
                let scripted = !settings.setup_script.trim().is_empty();
                (
                    scripted || include || !settings.include_globs.is_empty(),
                    String::new(),
                )
            }
            SetupMilestone::MultipleRepos => {
                let repos = self.ws.nav.list.repos.len();
                (repos >= 2, repos.to_string())
            }
            SetupMilestone::TwoTasks => {
                let running = self.setup_running_agents();
                (running >= 2, running.to_string())
            }
            SetupMilestone::Browser => (self.preview.browser_ui.open, String::new()),
        }
    }

    /// Re-read the milestones the app can see; throttled, called from the nav poll.
    pub(super) fn poll_setup_guide(&mut self) -> bool {
        self.setup_load();
        let open = self.ws.nav.overlay == NavOverlay::SetupGuide;
        if !open
            && self
                .ws
                .nav
                .setup
                .checked
                .is_some_and(|at| at.elapsed() < CHECK_EVERY * 10)
        {
            return false;
        }
        if self
            .ws
            .nav
            .setup
            .checked
            .is_some_and(|at| at.elapsed() < CHECK_EVERY)
        {
            return false;
        }
        self.ws.nav.setup.checked = Some(Instant::now());
        let before = self.ws.nav.setup.done.len();
        for milestone in SetupMilestone::ALL {
            if !self.ws.nav.setup.done.contains(&milestone) && self.setup_probe(milestone).0 {
                self.ws.nav.setup.done.insert(milestone);
            }
        }
        let changed = self.ws.nav.setup.done.len() != before;
        if changed {
            save(&self.ws.nav.dir, &self.ws.nav.setup.done);
        }
        changed
    }

    /// Done count and total for the sidebar's ring (every milestone counts once).
    pub fn setup_guide_progress(&self) -> (usize, usize) {
        let saved = if self.ws.nav.setup.loaded {
            self.ws.nav.setup.done.len()
        } else {
            load(&self.ws.nav.dir).len()
        };
        (saved, SetupMilestone::ALL.len())
    }

    /// Open the "Getting started" dialog on its first unfinished step.
    pub fn open_setup_guide(&mut self) {
        self.setup_load();
        self.ws.nav.setup.checked = None;
        let _ = self.poll_setup_guide();
        self.ws.nav.setup.selected = SetupMilestone::ALL
            .into_iter()
            .find(|m| !self.ws.nav.setup.done.contains(m))
            .unwrap_or(SetupMilestone::Notifications);
        self.ws.nav.overlay = NavOverlay::SetupGuide;
    }

    pub fn setup_guide_select(&mut self, milestone: SetupMilestone) {
        self.ws.nav.setup.selected = milestone;
    }

    fn setup_guide_step(&mut self, delta: i32) {
        let at = self.ws.nav.setup.selected.number() as i32 - 1;
        let next = (at + delta).clamp(0, SetupMilestone::ALL.len() as i32 - 1) as usize;
        self.ws.nav.setup.selected = SetupMilestone::ALL[next];
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn setup_guide_view(&self) -> Option<SetupGuideView> {
        if self.ws.nav.overlay != NavOverlay::SetupGuide {
            return None;
        }
        let setup = &self.ws.nav.setup;
        let steps: Vec<SetupStepView> = SetupMilestone::ALL
            .into_iter()
            .map(|milestone| SetupStepView {
                milestone,
                number: milestone.number(),
                done: setup.done.contains(&milestone),
                selected: milestone == setup.selected,
            })
            .collect();
        let count = |group: bool| {
            let items: Vec<&SetupStepView> = steps
                .iter()
                .filter(|step| step.milestone.is_setup() == group)
                .collect();
            (items.iter().filter(|step| step.done).count(), items.len())
        };
        let (_, value) = self.setup_probe(setup.selected);
        Some(SetupGuideView {
            selected_done: setup.done.contains(&setup.selected),
            setup: count(true),
            milestones: count(false),
            steps,
            selected: setup.selected,
            value,
            action: setup.selected.action(),
            hidden: self.checklist_hidden(),
        })
    }

    /// Run the selected step's button.
    pub fn setup_guide_act(&mut self, milestone: SetupMilestone) {
        self.close_nav_overlay();
        // Looking is the whole step here: the default is a valid choice.
        if matches!(
            milestone,
            SetupMilestone::Appearance | SetupMilestone::AgentSurface
        ) {
            self.setup_mark(milestone);
        }
        match milestone.action() {
            SetupAction::OpenNotifications => self.show_settings_pane(SettingsPane::Notifications),
            SetupAction::ChooseModel => {
                if self.onboarding_provider_check().ready {
                    self.set_picker(crate::types::PickerKind::Models);
                } else {
                    // Nothing to choose yet: the first-run card connects a provider.
                    self.open_onboarding();
                }
            }
            SetupAction::OpenAppearance => self.show_settings_pane(SettingsPane::Appearance),
            SetupAction::OpenAgentSurface => self.show_settings_pane(SettingsPane::Agent),
            SetupAction::OpenCodeHosts => self.show_settings_pane(SettingsPane::Integrations),
            SetupAction::OpenSkills => self.open_skills_page(),
            SetupAction::OpenIntegrations => self.show_settings_pane(SettingsPane::Mcp),
            SetupAction::OpenRepoSettings => self.show_settings_pane(SettingsPane::Repository),
            SetupAction::AddProject => self.open_add_repo(),
            SetupAction::NewWorkspace => self.open_new_workspace(),
            SetupAction::OpenBrowser => self.browser_show_panel(),
        }
    }

    /// Show the sidebar row again after "Hide checklist".
    pub fn setup_guide_show_row(&mut self) {
        self.ws.nav.list.prefs.checklist_hidden = false;
        self.save_nav_prefs();
    }

    pub(super) fn setup_guide_key(&mut self, key: &KeyInput) {
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Up => self.setup_guide_step(-1),
            KeyInput::Down | KeyInput::Tab => self.setup_guide_step(1),
            KeyInput::BackTab => self.setup_guide_step(-1),
            KeyInput::Enter => {
                let selected = self.ws.nav.setup.selected;
                self.setup_guide_act(selected);
            }
            _ => {}
        }
    }
}
