//! The "Getting started" checklist: eight milestones (six setup steps and two usage
//! milestones) that make the app useful for parallel agent work. A milestone is checked from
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
    Skills,
    Integrations,
    WorkspaceSetup,
    MultipleRepos,
    TwoTasks,
    Browser,
}

impl SetupMilestone {
    pub const ALL: [Self; 8] = [
        Self::Notifications,
        Self::DefaultAgent,
        Self::Skills,
        Self::Integrations,
        Self::WorkspaceSetup,
        Self::MultipleRepos,
        Self::TwoTasks,
        Self::Browser,
    ];

    /// Stable id: the saved file and the catalog keys (`setup.<slug>.title`) use it.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::DefaultAgent => "default_agent",
            Self::Skills => "skills",
            Self::Integrations => "integrations",
            Self::WorkspaceSetup => "workspace_setup",
            Self::MultipleRepos => "multiple_repos",
            Self::TwoTasks => "two_tasks",
            Self::Browser => "browser",
        }
    }

    /// 1-based position in the list.
    pub fn number(self) -> usize {
        Self::ALL
            .iter()
            .position(|candidate| *candidate == self)
            .map_or(1, |index| index + 1)
    }

    /// The first six are setup steps, the last two usage milestones.
    pub fn is_setup(self) -> bool {
        self.number() <= SETUP_COUNT
    }

    /// What the detail page's button does.
    pub fn action(self) -> SetupAction {
        match self {
            Self::Notifications => SetupAction::OpenNotifications,
            Self::DefaultAgent => SetupAction::ChooseModel,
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

const SETUP_COUNT: usize = 6;

/// The button of a milestone's detail page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    OpenNotifications,
    ChooseModel,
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
        if !self.nav.setup.loaded {
            self.nav.setup.loaded = true;
            let mut done = load(&self.nav.dir);
            done.extend(self.nav.setup.done.iter().copied());
            self.nav.setup.done = done;
        }
    }

    /// Mark a milestone done for good.
    fn setup_mark(&mut self, milestone: SetupMilestone) {
        self.setup_load();
        if self.nav.setup.done.insert(milestone) {
            save(&self.nav.dir, &self.nav.setup.done);
        }
    }

    /// A project was added (the add dialog or a scan): re-read the repository milestone.
    pub(crate) fn setup_note_repo_added(&mut self) {
        self.nav.setup.checked = None;
    }

    /// The person chose a model: the default-agent step is done.
    pub(crate) fn setup_note_model_chosen(&mut self) {
        self.setup_mark(SetupMilestone::DefaultAgent);
    }

    /// The browser panel opened.
    pub(crate) fn setup_note_browser_used(&mut self) {
        self.setup_mark(SetupMilestone::Browser);
    }

    fn setup_mcp_count(&self) -> usize {
        self.settings_ui.mcp().entries().len()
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
                let prefs = &self.settings_ui.prefs;
                let on = prefs.notify_turn || prefs.notify_agent || prefs.notify_approval;
                (on, String::new())
            }
            SetupMilestone::DefaultAgent => (
                self.onboarding_provider_check().ready,
                format!("{} · {}", self.provider, self.model),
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
                    .nav
                    .list
                    .repos
                    .iter()
                    .find(|repo| self.cwd.starts_with(&repo.root))
                    .map_or_else(|| self.cwd.clone(), |repo| repo.root.clone());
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
                let repos = self.nav.list.repos.len();
                (repos >= 2, repos.to_string())
            }
            SetupMilestone::TwoTasks => {
                let running = self.setup_running_agents();
                (running >= 2, running.to_string())
            }
            SetupMilestone::Browser => (self.browser_ui.open, String::new()),
        }
    }

    /// Re-read the milestones the app can see; throttled, called from the nav poll.
    pub(super) fn poll_setup_guide(&mut self) -> bool {
        self.setup_load();
        let open = self.nav.overlay == NavOverlay::SetupGuide;
        if !open
            && self
                .nav
                .setup
                .checked
                .is_some_and(|at| at.elapsed() < CHECK_EVERY * 10)
        {
            return false;
        }
        if self
            .nav
            .setup
            .checked
            .is_some_and(|at| at.elapsed() < CHECK_EVERY)
        {
            return false;
        }
        self.nav.setup.checked = Some(Instant::now());
        let before = self.nav.setup.done.len();
        for milestone in SetupMilestone::ALL {
            if !self.nav.setup.done.contains(&milestone) && self.setup_probe(milestone).0 {
                self.nav.setup.done.insert(milestone);
            }
        }
        let changed = self.nav.setup.done.len() != before;
        if changed {
            save(&self.nav.dir, &self.nav.setup.done);
        }
        changed
    }

    /// Done count and total for the sidebar's ring (every milestone counts once).
    pub fn setup_guide_progress(&self) -> (usize, usize) {
        let saved = if self.nav.setup.loaded {
            self.nav.setup.done.len()
        } else {
            load(&self.nav.dir).len()
        };
        (saved, SetupMilestone::ALL.len())
    }

    /// Open the "Getting started" dialog on its first unfinished step.
    pub fn open_setup_guide(&mut self) {
        self.setup_load();
        self.nav.setup.checked = None;
        let _ = self.poll_setup_guide();
        self.nav.setup.selected = SetupMilestone::ALL
            .into_iter()
            .find(|m| !self.nav.setup.done.contains(m))
            .unwrap_or(SetupMilestone::Notifications);
        self.nav.overlay = NavOverlay::SetupGuide;
    }

    pub fn setup_guide_select(&mut self, milestone: SetupMilestone) {
        self.nav.setup.selected = milestone;
    }

    fn setup_guide_step(&mut self, delta: i32) {
        let at = self.nav.setup.selected.number() as i32 - 1;
        let next = (at + delta).clamp(0, SetupMilestone::ALL.len() as i32 - 1) as usize;
        self.nav.setup.selected = SetupMilestone::ALL[next];
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn setup_guide_view(&self) -> Option<SetupGuideView> {
        if self.nav.overlay != NavOverlay::SetupGuide {
            return None;
        }
        let setup = &self.nav.setup;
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
        match milestone.action() {
            SetupAction::OpenNotifications => self.show_settings_pane(SettingsPane::Notifications),
            SetupAction::ChooseModel => self.set_picker(crate::types::PickerKind::Models),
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
        self.nav.list.prefs.checklist_hidden = false;
        self.save_nav_prefs();
    }

    pub(super) fn setup_guide_key(&mut self, key: &KeyInput) {
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Up => self.setup_guide_step(-1),
            KeyInput::Down | KeyInput::Tab => self.setup_guide_step(1),
            KeyInput::BackTab => self.setup_guide_step(-1),
            KeyInput::Enter => {
                let selected = self.nav.setup.selected;
                self.setup_guide_act(selected);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lumen-setup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn there_are_six_setup_steps_and_two_milestones() {
        let setup = SetupMilestone::ALL.iter().filter(|m| m.is_setup()).count();
        assert_eq!((setup, SetupMilestone::ALL.len() - setup), (6, 2));
        let slugs: BTreeSet<&str> = SetupMilestone::ALL.iter().map(|m| m.slug()).collect();
        assert_eq!(slugs.len(), 8, "slugs are unique");
        for milestone in SetupMilestone::ALL {
            assert_eq!(SetupMilestone::from_slug(milestone.slug()), Some(milestone));
        }
    }

    #[test]
    fn done_milestones_are_saved_and_unknown_ones_ignored() {
        let dir = scratch("save");
        let mut done = BTreeSet::new();
        done.insert(SetupMilestone::Browser);
        done.insert(SetupMilestone::Skills);
        save(&dir, &done);
        assert_eq!(load(&dir), done);
        assert!(std::fs::write(file(&dir), r#"{"done":["browser","from_the_future"]}"#).is_ok());
        assert_eq!(
            load(&dir),
            BTreeSet::from([SetupMilestone::Browser]),
            "an id this version does not know is dropped"
        );
        assert!(std::fs::write(file(&dir), "{not json").is_ok());
        assert!(load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn events_stick_and_the_dialog_walks_the_steps() {
        let dir = scratch("state");
        let mut state = State::new_with_data_dir(dir.clone());
        state.setup_note_browser_used();
        state.open_setup_guide();
        let view = state
            .setup_guide_view()
            .unwrap_or_else(|| panic!("setup view"));
        assert_eq!(view.steps.len(), 8);
        assert!(
            view.steps
                .iter()
                .any(|step| step.milestone == SetupMilestone::Browser && step.done)
        );
        assert_eq!(view.milestones, (1, 2));
        state.handle_key(KeyInput::Down);
        assert_ne!(
            state.setup_guide_view().map(|v| v.selected),
            Some(view.selected),
            "Down moves to the next step"
        );
        state.handle_key(KeyInput::Escape);
        assert!(state.setup_guide_view().is_none());
        // A new state over the same data dir remembers the browser milestone.
        let again = State::new_with_data_dir(dir.clone());
        assert!(again.setup_guide_progress().0 >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
