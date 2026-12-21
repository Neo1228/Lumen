//! Workflow settings: Tasks defaults, the browser address bar, artifact limits and the saved
//! terminal commands. They live in `workflow.json` beside `preferences.json`, so the byte-for-byte
//! preferences schema stays as it is.

use std::path::Path;

use lumen_integrations::forge::MergeMethod;
use serde::{Deserialize, Serialize};

use super::{SettingsField, SettingsUi};
use crate::State;
use crate::forge_pages::{TaskKindFilter, TaskSourceFilter, TaskStateFilter};
use crate::status::StatusMessage;

const FILE: &str = "workflow.json";
/// Larger than any real file; anything bigger is treated as damaged.
const MAX_BYTES: u64 = 256 * 1024;

/// Artifact preview sizes offered in Settings, in KiB.
pub const ARTIFACT_PREVIEW_CHOICES: [u32; 4] = [16, 64, 256, 1024];
/// Artifact list sizes offered in Settings.
pub const ARTIFACT_LIMIT_CHOICES: [u32; 4] = [100, 250, 500, 1000];
const ARTIFACT_PREVIEW_DEFAULT: u32 = 64;
const ARTIFACT_LIMIT_DEFAULT: u32 = 500;

/// The engine the browser address bar searches with when the text is not an address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Brave,
    Kagi,
}

impl SearchEngine {
    pub const ALL: [Self; 5] = [
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Brave,
        Self::Kagi,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Brave => "Brave Search",
            Self::Kagi => "Kagi",
        }
    }

    const fn template(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/search?q=",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
            Self::Bing => "https://www.bing.com/search?q=",
            Self::Brave => "https://search.brave.com/search?q=",
            Self::Kagi => "https://kagi.com/search?q=",
        }
    }

    /// Search URL for `query`, percent-encoded. `None` for text that is empty, has control
    /// characters, or names a scheme (those stay address errors).
    #[must_use]
    pub fn search_url(self, query: &str) -> Option<String> {
        let query = query.trim();
        if query.is_empty() || query.contains("://") || query.chars().any(char::is_control) {
            return None;
        }
        let mut url = String::from(self.template());
        for byte in query.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    url.push(char::from(byte));
                }
                b' ' => url.push('+'),
                _ => url.push_str(&format!("%{byte:02X}")),
            }
        }
        Some(url)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkflowPrefs {
    /// Task source the Tasks page starts on (`all`, `github`, `gitlab`, `linear`, `jira`).
    pub tasks_source: String,
    /// Task type the page starts on (`all`, `issues`, `prs`).
    pub tasks_kind: String,
    /// Task state the page starts on (`open`, `all`).
    pub tasks_state: String,
    /// Merge strategy a pull request page starts on (`merge`, `squash`, `rebase`).
    pub merge_method: String,
    pub search_engine: SearchEngine,
    /// Page the browser opens first; empty opens a blank window.
    pub browser_home: String,
    /// Bytes the artifact preview reads, in KiB.
    pub artifact_preview_kib: u32,
    /// Most artifacts listed.
    pub artifact_limit: u32,
    /// Branch prefix mode for `/worktree new`: `git-username`, `custom` or `none`.
    pub branch_prefix_mode: String,
    /// Branch prefix `/worktree new` puts before the name when no branch is given.
    pub branch_prefix: String,
    /// Where `/worktree new` puts a worktree (`sibling` or `data`).
    pub worktree_location: String,
    /// Minutes between background `git fetch` runs; 0 is off.
    pub fetch_minutes: u32,
    /// Ask for Conventional Commits subject lines in generated commit messages.
    pub commit_style: String,
    /// Extra instructions added to the commit message prompt.
    pub commit_hint: String,
    /// Branch (or ref) `/worktree new` starts new branches from; empty uses the current commit.
    pub default_base: String,
    /// Delete a merged worktree branch when its workspace is removed.
    pub delete_branch_on_remove: bool,
    /// Generate the PR title and description when the PR dialog opens.
    pub pr_generate_on_open: bool,
    /// Custom instructions for the commit message prompt; empty uses the built-in prompt.
    /// `{diff}` inserts the staged diff.
    pub commit_prompt: String,
    /// Feature flag overrides by flag id.
    pub flags: std::collections::BTreeMap<String, bool>,
    /// Saved SSH hosts.
    pub remote_hosts: Vec<super::experimental::RemoteHost>,
    /// When the next background fetch is due (not saved).
    #[serde(skip)]
    pub(crate) fetch_due: Option<std::time::Instant>,
    /// Which surface handles a shortcut both the app and a terminal use: `app-first` or
    /// `terminal-first`.
    pub terminal_shortcut_policy: String,
    /// Case of Jira issue keys in suggested workspace and branch names: `lowercase` or `preserve`.
    pub jira_issue_key_case: String,
    /// Fast-forward the local base branch before a new workspace starts.
    pub update_local_base_branch: bool,
    /// Which Source Control group comes first: `changes-first` or `staged-first`.
    pub source_control_group_order: String,
    /// Compare commits against the branch upstream instead of the repository default.
    pub compare_against_upstream: bool,
    /// Rename a generated branch from the work once an agent starts.
    pub auto_rename_branch_from_work: bool,
    /// How the phone reaches this computer: `automatic` (relay) or `local-only`.
    pub mobile_connection_mode: String,
    /// Network interface used for local mobile pairing.
    pub mobile_network_interface: String,
    /// When the terminal restores the desktop size after leaving mobile: `indefinite`, `60s`,
    /// `5m` or `30m`.
    pub mobile_auto_restore: String,
    /// Show file paths, secret storage counts and environment variable names in Privacy.
    pub show_privacy_details: bool,
    /// Show Source Control AI action buttons.
    pub source_control_ai_enabled: bool,
    /// Command line used when a Source Control AI action runs a custom agent.
    pub source_control_ai_custom_command: String,
    /// Per-action recipe overrides: action id -> command template / CLI arguments.
    pub source_control_ai_templates: std::collections::BTreeMap<String, String>,
    pub source_control_ai_args: std::collections::BTreeMap<String, String>,
    /// The action card currently open for editing in the Git pane.
    pub source_control_ai_action: String,
    /// Prefer repository pull request templates when no description is set.
    pub pr_use_template: bool,
    /// Open a hosted review in the browser after creation.
    pub pr_open_after_create: bool,
    /// How often pull requests and checks refresh: `default`, `reduced` or `off`.
    pub pr_auto_refresh: String,
    /// Offer to import cookies from another browser on sign-in pages.
    pub browser_suggest_sign_in_import: bool,
    /// Run Chrome extensions from local browser profiles.
    pub browser_extensions_enabled: bool,
    /// Emulator device opened by default: `automatic` or `ask`.
    pub mobile_emulator_default_device: String,
    /// Repository roots hidden from the sidebar.
    pub hidden_repositories: Vec<String>,
}

/// Background fetch intervals offered in Settings, in minutes (0 is off).
pub const FETCH_MINUTES_CHOICES: [u32; 5] = [0, 5, 15, 30, 60];
const BRANCH_PREFIX_DEFAULT: &str = "wt/";
const COMMIT_HINT_MAX: usize = 300;

impl Default for WorkflowPrefs {
    fn default() -> Self {
        Self {
            tasks_source: "all".to_owned(),
            tasks_kind: "all".to_owned(),
            tasks_state: "open".to_owned(),
            merge_method: "merge".to_owned(),
            search_engine: SearchEngine::Google,
            browser_home: String::new(),
            artifact_preview_kib: ARTIFACT_PREVIEW_DEFAULT,
            artifact_limit: ARTIFACT_LIMIT_DEFAULT,
            branch_prefix_mode: "custom".to_owned(),
            branch_prefix: BRANCH_PREFIX_DEFAULT.to_owned(),
            worktree_location: "sibling".to_owned(),
            fetch_minutes: 0,
            commit_style: "plain".to_owned(),
            commit_hint: String::new(),
            default_base: String::new(),
            delete_branch_on_remove: true,
            pr_generate_on_open: true,
            commit_prompt: String::new(),
            flags: std::collections::BTreeMap::new(),
            remote_hosts: Vec::new(),
            fetch_due: None,
            terminal_shortcut_policy: "app-first".to_owned(),
            jira_issue_key_case: "lowercase".to_owned(),
            update_local_base_branch: false,
            source_control_group_order: "changes-first".to_owned(),
            compare_against_upstream: false,
            auto_rename_branch_from_work: true,
            mobile_connection_mode: "automatic".to_owned(),
            mobile_network_interface: "any".to_owned(),
            mobile_auto_restore: "indefinite".to_owned(),
            show_privacy_details: false,
            source_control_ai_enabled: true,
            source_control_ai_custom_command: String::new(),
            source_control_ai_templates: std::collections::BTreeMap::new(),
            source_control_ai_args: std::collections::BTreeMap::new(),
            source_control_ai_action: "commitMessage".to_owned(),
            pr_use_template: true,
            pr_open_after_create: false,
            pr_auto_refresh: "default".to_owned(),
            browser_suggest_sign_in_import: true,
            browser_extensions_enabled: true,
            mobile_emulator_default_device: "automatic".to_owned(),
            hidden_repositories: Vec::new(),
        }
    }
}

fn source_id(source: TaskSourceFilter) -> &'static str {
    match source {
        TaskSourceFilter::All => "all",
        TaskSourceFilter::GitHub => "github",
        TaskSourceFilter::GitLab => "gitlab",
        TaskSourceFilter::Linear => "linear",
        TaskSourceFilter::Jira => "jira",
    }
}

fn kind_id(kind: TaskKindFilter) -> &'static str {
    match kind {
        TaskKindFilter::All => "all",
        TaskKindFilter::Issues => "issues",
        TaskKindFilter::PullRequests => "prs",
    }
}

fn state_id(state: TaskStateFilter) -> &'static str {
    match state {
        TaskStateFilter::Open => "open",
        TaskStateFilter::All => "all",
    }
}

fn method_id(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "merge",
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "rebase",
    }
}

impl WorkflowPrefs {
    fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                lumen_core::fsutil::preserve_corrupt(&path);
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_atomic(&dir.join(FILE), text).map_err(|err| err.to_string())
    }

    /// Task source the Tasks page starts on.
    #[must_use]
    pub fn task_source(&self) -> TaskSourceFilter {
        TaskSourceFilter::ALL
            .into_iter()
            .find(|source| source_id(*source) == self.tasks_source)
            .unwrap_or_default()
    }

    #[must_use]
    pub fn task_kind(&self) -> TaskKindFilter {
        TaskKindFilter::ALL
            .into_iter()
            .find(|kind| kind_id(*kind) == self.tasks_kind)
            .unwrap_or_default()
    }

    #[must_use]
    pub fn task_state(&self) -> TaskStateFilter {
        if self.tasks_state == "all" {
            TaskStateFilter::All
        } else {
            TaskStateFilter::Open
        }
    }

    #[must_use]
    pub fn merge_method(&self) -> MergeMethod {
        MergeMethod::parse(&self.merge_method).unwrap_or(MergeMethod::Merge)
    }

    /// Prefix put before generated branch names, from the chosen mode.
    #[must_use]
    pub fn branch_prefix_for(&self, git_user: &str) -> String {
        match self.branch_prefix_mode.as_str() {
            "none" => String::new(),
            "git-username" => {
                let user = git_user.trim().to_lowercase().replace(' ', "-");
                if user.is_empty() {
                    String::new()
                } else {
                    format!("{user}/")
                }
            }
            _ => self.branch_prefix.clone(),
        }
    }

    /// Whether generated commit messages ask for Conventional Commits subjects.
    #[must_use]
    pub fn commit_conventional(&self) -> bool {
        self.commit_style == "conventional"
    }

    /// Whether new worktrees go to the data directory instead of next to the repository.
    #[must_use]
    pub fn worktrees_in_data_dir(&self) -> bool {
        self.worktree_location == "data"
    }

    /// Bytes an artifact preview reads, kept to the offered range.
    #[must_use]
    pub fn artifact_preview_bytes(&self) -> u64 {
        u64::from(self.artifact_preview_kib.clamp(4, 4096)) * 1024
    }

    /// Most artifacts listed, kept to a sane range.
    #[must_use]
    pub fn artifact_limit(&self) -> usize {
        self.artifact_limit.clamp(10, 5000) as usize
    }
}

impl SettingsUi {
    pub(crate) fn load_workflow(dir: &Path) -> WorkflowPrefs {
        WorkflowPrefs::load(dir)
    }

    /// Workflow settings (Tasks, browser, artifacts, quick commands).
    #[must_use]
    pub const fn workflow(&self) -> &WorkflowPrefs {
        &self.workflow
    }
}

impl State {
    pub(super) fn save_workflow(&mut self) {
        if let Err(err) = self.settings_ui.workflow.save(&self.data_dir) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_workflow_settings",
                &[("err", crate::i18n::Arg::Str(&err.to_string()))],
            ));
        }
    }

    /// Short note in the status line (for view actions without their own state method).
    pub fn settings_show_note(&mut self, text: &str) {
        self.settings_note(text.to_owned());
    }

    /// Status text in the interface language.
    pub(crate) fn workflow_note(&mut self, en: &str, ko: &str) {
        let text = if self.lang() == crate::Language::En {
            en
        } else {
            ko
        };
        self.settings_note(text);
    }

    // Tasks

    /// Start the Tasks page and pull request page on the saved defaults. Runs before the first
    /// load, so filters the user changed on the page later are left alone.
    pub(crate) fn apply_task_defaults(&mut self) {
        let prefs = &self.settings_ui.workflow;
        let (source, kind, state) = (prefs.task_source(), prefs.task_kind(), prefs.task_state());
        self.forge.tasks.source = source;
        self.forge.tasks.kind = kind;
        self.forge.tasks.state = state;
        // The page shows one tab at a time: a default of "all" opens on pull requests.
        if kind == TaskKindFilter::All {
            self.forge.tasks.kind = TaskKindFilter::PullRequests;
        }
        if source == TaskSourceFilter::All {
            self.forge.tasks.source = TaskSourceFilter::GitHub;
        }
        let tab = self.forge.tasks.tab_kind();
        self.forge.tasks.query = crate::forge_pages::preset_query(tab).to_owned();
        if state == TaskStateFilter::All {
            self.forge.tasks.query = self.forge.tasks.query.replace("is:open", "is:any");
        }
    }

    /// Merge strategy a freshly opened pull request page starts on.
    pub(crate) fn default_merge_method(&self) -> MergeMethod {
        self.settings_ui.workflow.merge_method()
    }

    pub fn settings_set_tasks_source(&mut self, source: TaskSourceFilter) {
        self.settings_ui.workflow.tasks_source = source_id(source).to_owned();
        self.set_tasks_source(source);
        self.save_workflow();
    }

    pub fn settings_set_tasks_kind(&mut self, kind: TaskKindFilter) {
        self.settings_ui.workflow.tasks_kind = kind_id(kind).to_owned();
        self.set_tasks_kind(kind);
        self.save_workflow();
    }

    pub fn settings_set_tasks_state(&mut self, state: TaskStateFilter) {
        self.settings_ui.workflow.tasks_state = state_id(state).to_owned();
        self.set_tasks_state_filter(state);
        self.save_workflow();
    }

    pub fn settings_set_merge_method(&mut self, method: MergeMethod) {
        self.settings_ui.workflow.merge_method = method_id(method).to_owned();
        self.forge.pr.merge_method = method;
        self.save_workflow();
    }

    // Browser

    #[must_use]
    pub fn browser_search_engine(&self) -> SearchEngine {
        self.settings_ui.workflow.search_engine
    }

    pub fn settings_set_search_engine(&mut self, engine: SearchEngine) {
        self.settings_ui.workflow.search_engine = engine;
        self.save_workflow();
    }

    /// Search URL for address-bar text that is not an address.
    pub(crate) fn browser_search_url(&self, text: &str) -> Option<String> {
        self.browser_search_engine().search_url(text)
    }

    /// The page the browser opens first (empty: a blank page).
    #[must_use]
    pub fn browser_home(&self) -> &str {
        &self.settings_ui.workflow.browser_home
    }

    /// Save the home page typed in the field. An empty field clears it; anything else must be a
    /// web address.
    pub fn settings_save_browser_home(&mut self) {
        let raw = self
            .settings_ui
            .text(SettingsField::BrowserHome)
            .trim()
            .to_owned();
        if raw.is_empty() {
            self.settings_ui.workflow.browser_home.clear();
            self.save_workflow();
            self.workflow_note(
                "Browser home page cleared",
                "브라우저 홈페이지를 지웠습니다",
            );
            return;
        }
        match crate::browser::normalize_address(&raw) {
            Ok(url) => {
                self.settings_set_text(SettingsField::BrowserHome, &url);
                self.settings_ui.workflow.browser_home = url;
                self.save_workflow();
                self.workflow_note(
                    "Browser home page saved",
                    "브라우저 홈페이지를 저장했습니다",
                );
            }
            Err(err) => {
                self.status = StatusMessage::error(err);
            }
        }
    }

    /// Open the home page in the browser panel.
    pub fn settings_open_browser_home(&mut self) {
        let home = self.settings_ui.workflow.browser_home.clone();
        if home.is_empty() {
            self.browser_show_panel();
        } else {
            self.browser_navigate_to(&home);
        }
    }

    // Artifacts

    pub fn settings_set_artifact_preview(&mut self, kib: u32) {
        self.settings_ui.workflow.artifact_preview_kib = kib;
        self.save_workflow();
        self.artifacts_refresh();
    }

    pub fn settings_set_artifact_limit(&mut self, limit: u32) {
        self.settings_ui.workflow.artifact_limit = limit;
        self.save_workflow();
        self.artifacts_refresh();
    }

    // Quick commands (the list itself lives in `quick-commands.json`, see `workspaces::quick`)

    /// Add the command typed in the Settings form to the saved list.
    pub fn settings_quick_add(&mut self) {
        let label = self.settings_ui.text(SettingsField::QuickLabel).to_owned();
        let command = self
            .settings_ui
            .text(SettingsField::QuickCommand)
            .trim()
            .to_owned();
        if command.is_empty() {
            self.workflow_note("Enter a command to save", "저장할 명령을 입력하세요");
            return;
        }
        if self.nav.quick.commands.len() >= crate::MAX_QUICK_COMMANDS {
            self.workflow_note(
                "The quick command list is full",
                "빠른 명령 목록이 가득 찼습니다",
            );
            return;
        }
        let before = self.nav.quick.commands.len();
        self.nav.quick.label.set_text(&label);
        self.nav.quick.command.set_text(&command);
        self.nav.quick.scope = crate::QuickScope::Global;
        self.nav.quick.action = crate::QuickAction::Command;
        self.nav.quick.agent.clear();
        self.nav.quick.new_tab = false;
        self.add_quick_command();
        if self.nav.quick.commands.len() > before {
            self.settings_set_text(SettingsField::QuickLabel, "");
            self.settings_set_text(SettingsField::QuickCommand, "");
            self.workflow_note("Quick command saved", "빠른 명령을 저장했습니다");
        }
    }

    /// Whether a saved command presses Enter after typing, for the next one added.
    #[must_use]
    pub fn settings_quick_enter(&self) -> bool {
        self.nav.quick.enter
    }

    pub fn settings_quick_toggle_enter(&mut self) {
        self.quick_manage_toggle_enter();
    }

    /// Type saved command `index` into the terminal from the Settings list.
    pub fn settings_quick_run(&mut self, index: usize) {
        self.run_quick_command(index);
    }
}

impl State {
    // Git

    /// Folder `/worktree new` puts worktrees in; `None` puts them next to the repository.
    pub(crate) fn worktree_location_dir(&self) -> Option<std::path::PathBuf> {
        if !self.settings_ui.workflow.worktrees_in_data_dir() {
            return None;
        }
        let dir = self.data_dir.join("worktrees");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    pub fn settings_set_worktree_location(&mut self, in_data_dir: bool) {
        self.settings_ui.workflow.worktree_location =
            if in_data_dir { "data" } else { "sibling" }.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_commit_conventional(&mut self, on: bool) {
        self.settings_ui.workflow.commit_style =
            if on { "conventional" } else { "plain" }.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_branch_prefix_mode(&mut self, mode: &str) {
        if !matches!(mode, "git-username" | "custom" | "none") {
            return;
        }
        self.settings_ui.workflow.branch_prefix_mode = mode.to_owned();
        self.save_workflow();
    }

    /// Choice wrapper for the Settings segmented row.
    pub fn settings_set_branch_prefix_mode_choice(&mut self, mode: &'static str) {
        self.settings_set_branch_prefix_mode(mode);
    }

    pub fn settings_set_jira_issue_key_case(&mut self, mode: &'static str) {
        if !matches!(mode, "lowercase" | "preserve") {
            return;
        }
        self.settings_ui.workflow.jira_issue_key_case = mode.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_update_local_base_branch(&mut self, on: bool) {
        self.settings_ui.workflow.update_local_base_branch = on;
        self.save_workflow();
    }

    pub fn settings_set_source_control_group_order(&mut self, order: &'static str) {
        if !matches!(order, "changes-first" | "staged-first") {
            return;
        }
        self.settings_ui.workflow.source_control_group_order = order.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_compare_against_upstream(&mut self, on: bool) {
        self.settings_ui.workflow.compare_against_upstream = on;
        self.save_workflow();
    }

    pub fn settings_set_auto_rename_branch(&mut self, on: bool) {
        self.settings_ui.workflow.auto_rename_branch_from_work = on;
        self.save_workflow();
    }

    pub fn settings_set_terminal_shortcut_policy(&mut self, policy: &'static str) {
        if !matches!(policy, "app-first" | "terminal-first") {
            return;
        }
        self.settings_ui.workflow.terminal_shortcut_policy = policy.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_mobile_connection_mode(&mut self, mode: &'static str) {
        if !matches!(mode, "automatic" | "local-only") {
            return;
        }
        self.settings_ui.workflow.mobile_connection_mode = mode.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_mobile_network_interface(&mut self, interface: &'static str) {
        if !matches!(interface, "any" | "loopback") {
            return;
        }
        self.settings_ui.workflow.mobile_network_interface = interface.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_mobile_auto_restore(&mut self, choice: &'static str) {
        if !matches!(choice, "indefinite" | "60s" | "5m" | "30m") {
            return;
        }
        self.settings_ui.workflow.mobile_auto_restore = choice.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_privacy_details(&mut self, on: bool) {
        self.settings_ui.workflow.show_privacy_details = on;
        self.save_workflow();
    }

    pub fn settings_set_delete_branch_on_remove(&mut self, on: bool) {
        self.settings_ui.workflow.delete_branch_on_remove = on;
        self.save_workflow();
    }

    pub fn settings_set_pr_generate_on_open(&mut self, on: bool) {
        self.settings_ui.workflow.pr_generate_on_open = on;
        self.save_workflow();
    }

    pub fn settings_set_source_control_ai_enabled(&mut self, on: bool) {
        self.settings_ui.workflow.source_control_ai_enabled = on;
        self.save_workflow();
    }

    /// Fill the recipe editor fields for the active Source Control AI action.
    pub fn sc_ai_sync_fields(&mut self) {
        let id = self.settings_ui.workflow.source_control_ai_action.clone();
        let template = self
            .settings_ui
            .workflow
            .source_control_ai_templates
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "{basePrompt}".to_owned());
        let args = self
            .settings_ui
            .workflow
            .source_control_ai_args
            .get(&id)
            .cloned()
            .unwrap_or_default();
        self.settings_set_text(SettingsField::ScAiTemplate, &template);
        self.settings_set_text(SettingsField::ScAiArgs, &args);
    }

    pub fn settings_select_sc_ai_action(&mut self, action: &str) {
        self.settings_ui.workflow.source_control_ai_action = action.to_owned();
        self.settings_blur();
        self.sc_ai_sync_fields();
    }

    pub fn settings_save_sc_ai_recipe(&mut self) {
        let id = self.settings_ui.workflow.source_control_ai_action.clone();
        let template = self
            .settings_ui
            .text(SettingsField::ScAiTemplate)
            .trim()
            .to_owned();
        let args = self
            .settings_ui
            .text(SettingsField::ScAiArgs)
            .trim()
            .to_owned();
        if template.is_empty() || template == "{basePrompt}" {
            self.settings_ui
                .workflow
                .source_control_ai_templates
                .remove(&id);
        } else {
            self.settings_ui
                .workflow
                .source_control_ai_templates
                .insert(id.clone(), template);
        }
        if args.is_empty() {
            self.settings_ui.workflow.source_control_ai_args.remove(&id);
        } else {
            self.settings_ui
                .workflow
                .source_control_ai_args
                .insert(id, args);
        }
        self.save_workflow();
        self.settings_note("Source Control AI recipe saved");
    }

    pub fn settings_reset_sc_ai_recipe(&mut self) {
        let id = self.settings_ui.workflow.source_control_ai_action.clone();
        self.settings_ui
            .workflow
            .source_control_ai_templates
            .remove(&id);
        self.settings_ui.workflow.source_control_ai_args.remove(&id);
        self.save_workflow();
        self.sc_ai_sync_fields();
        self.settings_note("Source Control AI recipe reset");
    }

    pub fn settings_set_pr_use_template(&mut self, on: bool) {
        self.settings_ui.workflow.pr_use_template = on;
        self.save_workflow();
    }

    pub fn settings_set_pr_open_after_create(&mut self, on: bool) {
        self.settings_ui.workflow.pr_open_after_create = on;
        self.save_workflow();
    }

    pub fn settings_set_pr_auto_refresh(&mut self, cadence: &'static str) {
        if !matches!(cadence, "default" | "reduced" | "off") {
            return;
        }
        self.settings_ui.workflow.pr_auto_refresh = cadence.to_owned();
        self.save_workflow();
    }

    pub fn settings_set_browser_suggest_sign_in_import(&mut self, on: bool) {
        self.settings_ui.workflow.browser_suggest_sign_in_import = on;
        self.save_workflow();
    }

    pub fn settings_set_browser_extensions_enabled(&mut self, on: bool) {
        self.settings_ui.workflow.browser_extensions_enabled = on;
        self.save_workflow();
    }

    pub fn settings_hidden_repo(&self) -> bool {
        let git_root = self.settings_ui().git().repo_root().to_owned();
        let key = if git_root.is_empty() {
            self.cwd.to_string_lossy().into_owned()
        } else {
            git_root
        };
        self.settings_ui()
            .workflow
            .hidden_repositories
            .contains(&key)
    }

    pub fn settings_set_hidden_repo(&mut self, hidden: bool) {
        let git_root = self.settings_ui().git().repo_root().to_owned();
        let key = if git_root.is_empty() {
            self.cwd.to_string_lossy().into_owned()
        } else {
            git_root
        };
        let list = &mut self.settings_ui.workflow.hidden_repositories;
        if hidden {
            if !list.contains(&key) {
                list.push(key);
            }
        } else {
            list.retain(|path| path != &key);
        }
        self.save_workflow();
    }

    pub fn settings_set_mobile_emulator_default_device(&mut self, choice: &'static str) {
        if !matches!(choice, "automatic" | "ask") {
            return;
        }
        self.settings_ui.workflow.mobile_emulator_default_device = choice.to_owned();
        self.save_workflow();
    }

    /// Save the custom commit message prompt typed in the field.
    pub fn settings_save_commit_prompt(&mut self) {
        let prompt: String = self
            .settings_ui
            .text(SettingsField::GitCommitPrompt)
            .trim()
            .chars()
            .take(1000)
            .collect();
        self.settings_ui.workflow.commit_prompt = prompt;
        self.save_workflow();
        self.workflow_note("Commit prompt saved", "커밋 프롬프트를 저장했습니다");
    }

    pub fn settings_set_fetch_minutes(&mut self, minutes: u32) {
        self.settings_ui.workflow.fetch_minutes = minutes;
        self.settings_ui.workflow.fetch_due = None;
        self.save_workflow();
    }

    /// Save the branch prefix typed in the field; it must make a valid branch name.
    pub fn settings_save_branch_prefix(&mut self) {
        let raw = self
            .settings_ui
            .text(SettingsField::GitBranchPrefix)
            .trim()
            .to_owned();
        if raw.is_empty() || lumen_core::branch::BranchName::parse(&format!("{raw}x")).is_ok() {
            self.settings_ui.workflow.branch_prefix = raw;
            self.save_workflow();
            self.workflow_note("Branch prefix saved", "브랜치 접두사를 저장했습니다");
        } else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.not_a_valid_branch_prefix"));
        }
    }

    /// Save the extra commit message instructions typed in the field.
    pub fn settings_save_commit_hint(&mut self) {
        let hint: String = self
            .settings_ui
            .text(SettingsField::GitCommitHint)
            .trim()
            .chars()
            .take(COMMIT_HINT_MAX)
            .collect();
        self.settings_ui.workflow.commit_hint = hint;
        self.save_workflow();
        self.workflow_note("Commit instructions saved", "커밋 지침을 저장했습니다");
    }

    /// Run the background fetch when its interval has passed. True when it started one.
    pub(crate) fn poll_auto_fetch(&mut self) -> bool {
        let minutes = self.settings_ui.workflow.fetch_minutes;
        if minutes == 0 || self.scm_snapshot().is_none() {
            return false;
        }
        let now = self.store.clock.now();
        let step = std::time::Duration::from_secs(u64::from(minutes) * 60);
        match self.settings_ui.workflow.fetch_due {
            None => {
                self.settings_ui.workflow.fetch_due = Some(now + step);
                false
            }
            Some(due) if now >= due => {
                self.settings_ui.workflow.fetch_due = Some(now + step);
                self.scm_fetch();
                true
            }
            Some(_) => false,
        }
    }
}
