//! The panes of the app: settings panes, full pages and inspector tabs. Each is one row here
//! (what the model knows) plus one row in the view's `panes.rs` (what it draws).

use lumen_input::KeyInput;

use crate::State;
use crate::composer_field::field::edit_field_key;
use crate::settings::{SettingsField, SettingsGroup};

/// Declares a closed set of panes: the enum, `ALL` and each variant's spec row. Variants under
/// `unlisted` exist but are not offered as destinations.
macro_rules! panes {
    (
        $(#[$enum_meta:meta])*
        pub enum $name:ident: $spec:ident {
            $($(#[$meta:meta])* $variant:ident => $row:expr,)+
        }
        $(unlisted {
            $($(#[$hidden_meta:meta])* $hidden:ident => $hidden_row:expr,)+
        })?
    ) => {
        $(#[$enum_meta])*
        pub enum $name {
            $($(#[$meta])* $variant,)+
            $($($(#[$hidden_meta])* $hidden,)+)?
        }

        impl $name {
            /// Every listed pane, in the order the UI offers them.
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];

            pub(crate) const fn spec(self) -> &'static $spec {
                match self {
                    $(Self::$variant => {
                        const ROW: $spec = $row;
                        &ROW
                    })+
                    $($(Self::$hidden => {
                        const ROW: $spec = $hidden_row;
                        &ROW
                    })+)?
                }
            }
        }
    };
}

/// What a settings pane declares. Its slug and title live in the i18n pane table.
pub(crate) struct SettingsPaneSpec {
    /// The line under the pane title.
    pub(crate) description: Option<&'static str>,
    pub(crate) group: SettingsGroup,
    /// The command palette's id for opening the pane.
    pub(crate) command_id: &'static str,
    /// Loads what the pane shows when it opens.
    pub(crate) on_open: Option<fn(&mut State)>,
}

panes! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum SettingsPane: SettingsPaneSpec {
        General => SettingsPaneSpec {
            description: None,
            group: SettingsGroup::App,
            command_id: "settings.pane.general",
            on_open: None,
        },
        Appearance => SettingsPaneSpec {
            description: Some("settings_a.appearance.pane_desc"),
            group: SettingsGroup::App,
            command_id: "settings.pane.appearance",
            on_open: None,
        },
        Notifications => SettingsPaneSpec {
            description: Some("Lets the system tell you when an agent or a terminal needs you."),
            group: SettingsGroup::App,
            command_id: "settings.pane.notifications",
            on_open: None,
        },
        Shortcuts => SettingsPaneSpec {
            description: Some(""),
            group: SettingsGroup::App,
            command_id: "settings.pane.shortcuts",
            on_open: None,
        },
        Privacy => SettingsPaneSpec {
            description: Some("Stored secrets, diagnostics and crash reports."),
            group: SettingsGroup::App,
            command_id: "settings.pane.privacy",
            on_open: Some(open_privacy),
        },
        Sharing => SettingsPaneSpec {
            description: Some("Shared links, sharing targets, skills and artifacts."),
            group: SettingsGroup::App,
            command_id: "settings.pane.sharing",
            on_open: Some(open_sharing),
        },
        Usage => SettingsPaneSpec {
            description: Some("Token usage, rate limits and session history from your coding agents."),
            group: SettingsGroup::App,
            command_id: "settings.pane.usage",
            on_open: Some(|s| s.open_agent_history()),
        },
        Agent => SettingsPaneSpec {
            description: Some("ui_polish.pane.agent_desc"),
            group: SettingsGroup::Agents,
            command_id: "settings.pane.agent",
            on_open: Some(open_agent),
        },
        Voice => SettingsPaneSpec {
            description: Some("ui_polish.pane.voice_desc"),
            group: SettingsGroup::Agents,
            command_id: "settings.pane.voice",
            on_open: Some(open_voice),
        },
        Orchestration => SettingsPaneSpec {
            description: Some("ui_polish.pane.orchestration_desc"),
            group: SettingsGroup::Agents,
            command_id: "settings.pane.orchestration",
            on_open: Some(open_orchestration),
        },
        Accounts => SettingsPaneSpec {
            description: Some("settings_a.accounts.pane_desc"),
            group: SettingsGroup::Agents,
            command_id: "settings.pane.accounts",
            on_open: Some(open_accounts),
        },
        Bots => SettingsPaneSpec {
            description: Some("A teammate that keeps its own name, memory and schedule."),
            group: SettingsGroup::Agents,
            command_id: "settings.pane.bots",
            on_open: None,
        },
        Projects => SettingsPaneSpec {
            description: Some("Workspaces cleanup, projects and input behavior."),
            group: SettingsGroup::Workspace,
            command_id: "settings.pane.projects",
            on_open: None,
        },
        Repository => SettingsPaneSpec {
            description: Some("Base branch, setup script and file copies for this repository."),
            group: SettingsGroup::Workspace,
            command_id: "settings.pane.repository",
            on_open: Some(|s| s.refresh_git_facts()),
        },
        Git => SettingsPaneSpec {
            description: Some("Branch naming, base refs, and what Git shows in a chat."),
            group: SettingsGroup::Workspace,
            command_id: "settings.pane.git",
            on_open: Some(open_git),
        },
        Editor => SettingsPaneSpec {
            description: Some("Font, wrapping, keybindings and formatting for files and diffs."),
            group: SettingsGroup::EditorTerminal,
            command_id: "settings.pane.editor",
            on_open: None,
        },
        Terminal => SettingsPaneSpec {
            description: Some("Shells, renderer, sessions, quick commands, and terminal behavior."),
            group: SettingsGroup::EditorTerminal,
            command_id: "settings.pane.terminal",
            on_open: Some(open_terminal),
        },
        Integrations => SettingsPaneSpec {
            description: Some("Link your accounts at GitHub, GitLab, Linear and other code hosts."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.integrations",
            on_open: Some(|s| s.integrations_open()),
        },
        Mcp => SettingsPaneSpec {
            description: Some("MCP servers offered to your agents. A new session picks up what you change here."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.mcp",
            on_open: Some(|s| {
            s.mcp_reload();
        }),
        },
        Plugins => SettingsPaneSpec {
            description: Some("Install and manage plugins."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.plugins",
            on_open: Some(|s| s.settings_set_text(SettingsField::PluginSearch, "")),
        },
        Browser => SettingsPaneSpec {
            description: Some("Home page, link routing, session cookies, and computer use."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.browser",
            on_open: Some(open_browser),
        },
        Remote => SettingsPaneSpec {
            description: Some("Run on another Mac or Linux machine, or over SSH."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.remote",
            on_open: None,
        },
        Mobile => SettingsPaneSpec {
            description: Some("Control terminals and agents from your phone."),
            group: SettingsGroup::Connections,
            command_id: "settings.pane.mobile",
            on_open: Some(open_mobile),
        },
        Advanced => SettingsPaneSpec {
            description: Some("Diagnostics, the data folder, experimental features and low-level options."),
            group: SettingsGroup::Advanced,
            command_id: "settings.pane.advanced",
            on_open: Some(open_advanced),
        },
        About => SettingsPaneSpec {
            description: Some("Version, build and licences."),
            group: SettingsGroup::Advanced,
            command_id: "settings.pane.about",
            on_open: None,
        },
    }
}

fn open_privacy(s: &mut State) {
    s.refresh_data_size();
    s.refresh_secret_status();
    let endpoint = s.telemetry_pane().endpoint;
    s.settings_set_text(SettingsField::TelemetryEndpoint, &endpoint);
    let crash = s.crash_endpoint();
    s.settings_set_text(SettingsField::CrashEndpoint, &crash);
}

fn open_sharing(s: &mut State) {
    s.artifacts_refresh();
    s.refresh_skills();
}

fn open_agent(s: &mut State) {
    s.accounts_reload();
    s.prefill_sandbox_hosts();
}

fn open_voice(s: &mut State) {
    s.refresh_dictation_backends();
    s.app.settings_ui.prefill_dictation_fields();
}

fn open_orchestration(s: &mut State) {
    s.orchestration_refresh();
    s.settings_set_text(SettingsField::OrchestrationPrompt, "");
    s.orchestration_sync_depth_field();
    s.orchestration_recheck();
}

fn open_accounts(s: &mut State) {
    s.settings_set_text(SettingsField::AccountSearch, "");
    s.accounts_reload();
}

fn open_git(s: &mut State) {
    s.refresh_git_facts();
    let prefix = s.app.settings_ui.workflow.branch_prefix.clone();
    let hint = s.app.settings_ui.workflow.commit_hint.clone();
    let prompt = s.app.settings_ui.workflow.commit_prompt.clone();
    s.settings_set_text(SettingsField::GitBranchPrefix, &prefix);
    s.settings_set_text(SettingsField::GitCommitHint, &hint);
    s.settings_set_text(SettingsField::GitCommitPrompt, &prompt);
    let base = s.app.settings_ui.workflow.default_base.clone();
    s.settings_set_text(SettingsField::GitDefaultBase, &base);
}

fn open_terminal(s: &mut State) {
    let shell = s.app.settings_ui.prefs.terminal_shell.clone();
    s.settings_set_text(SettingsField::TerminalShell, &shell);
    let rows = s.app.settings_ui.prefs.terminal_scrollback().to_string();
    s.settings_set_text(SettingsField::TerminalScrollback, &rows);
}

fn open_browser(s: &mut State) {
    let home = s.app.settings_ui.workflow.browser_home.clone();
    s.settings_set_text(SettingsField::BrowserHome, &home);
    let agent = s.pane_prefs().browser_custom_user_agent.clone();
    s.settings_set_text(SettingsField::BrowserUserAgent, &agent);
}

fn open_mobile(s: &mut State) {
    s.mobile_refresh_devices();
    let name = s.pane_prefs().mobile_machine_name.clone();
    s.settings_set_text(SettingsField::MobileMachineName, &name);
    s.emulator_enter_pane();
}

fn open_advanced(s: &mut State) {
    let url = s.pane_prefs().http_proxy_url.clone();
    let bypass = s.pane_prefs().http_proxy_bypass.clone();
    s.settings_set_text(SettingsField::HttpProxyUrl, &url);
    s.settings_set_text(SettingsField::HttpProxyBypass, &bypass);
}

/// What a full page declares.
pub(crate) struct PageSpec {
    pub(crate) title: &'static str,
    pub(crate) subtitle: &'static str,
    /// Stable name used in element keys.
    pub(crate) key: &'static str,
    /// Lays itself out in the centre slot and keeps its own scroll and keys.
    pub(crate) hosts_itself: bool,
    /// What the page's command runs.
    pub(crate) open: fn(&mut State),
    pub(crate) keys: ListKeys,
}

/// The keys a page takes through the page host. Escape always closes it.
pub(crate) struct ListKeys {
    /// Keys the page handles itself, before the shared ones below.
    pub(crate) first: Option<fn(&mut State, &KeyInput) -> bool>,
    /// Typing and Backspace edit this search text.
    pub(crate) search: Option<SearchText>,
    /// Up and Down move the selection; `true` is down.
    pub(crate) step: Option<fn(&mut State, bool)>,
}

/// Reads and writes a page's search text.
pub(crate) type SearchText = (fn(&State) -> String, fn(&mut State, &str));

impl ListKeys {
    const NONE: Self = Self {
        first: None,
        search: None,
        step: None,
    };
}

panes! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum PageKind: PageSpec {
        Stats => PageSpec {
            title: "Usage & cost",
            subtitle: "Tokens and cost by day, model and session",
            key: "stats",
            hosts_itself: false,
            open: State::open_stats_page,
            keys: ListKeys::NONE,
        },
        History => PageSpec {
            title: "Session history",
            subtitle: "Every session across workspaces: search, filter, fork, export, delete",
            key: "history",
            hosts_itself: false,
            open: State::open_history_page,
            keys: ListKeys {
                search: Some((
                    |s| s.history_query().to_owned(),
                    State::history_set_query,
                )),
                step: Some(State::history_focus_step),
                ..ListKeys::NONE
            },
        },
        Artifacts => PageSpec {
            title: "Artifacts",
            subtitle: "Files the agent created or changed in each session",
            key: "artifacts",
            hosts_itself: false,
            open: State::open_artifacts_page,
            keys: ListKeys {
                first: Some(artifacts_field_key),
                step: Some(artifacts_step),
                ..ListKeys::NONE
            },
        },
        Skills => PageSpec {
            title: "Skills",
            subtitle: "Skills and commands from .claude, .agents and .lumen",
            key: "skills",
            hosts_itself: false,
            open: State::open_skills_page,
            keys: ListKeys {
                first: Some(State::skills_page_key),
                search: Some((|s| s.pages.skills.query.clone(), State::skills_set_query)),
                step: Some(skills_step),
            },
        },
        Automations => PageSpec {
            title: "Automations",
            subtitle: "Scheduled prompts, run history and fresh worktrees",
            key: "automations",
            hosts_itself: false,
            open: State::open_automations_page,
            keys: ListKeys {
                first: Some(State::automation_page_key),
                ..ListKeys::NONE
            },
        },
        Dashboard => PageSpec {
            title: "Dashboard",
            subtitle: "Agents grouped by what they need from you",
            key: "dashboard",
            hosts_itself: false,
            open: State::open_dashboard_page,
            keys: ListKeys {
                search: Some((
                    |s| s.dashboard_query().to_owned(),
                    State::dashboard_set_query,
                )),
                ..ListKeys::NONE
            },
        },
        Orchestration => PageSpec {
            title: "Orchestration",
            subtitle: "Task graphs, agent dispatches, gates and messages",
            key: "orchestration",
            hosts_itself: false,
            open: State::open_orchestration_page,
            keys: ListKeys::NONE,
        },
        Mobile => PageSpec {
            title: "Mobile",
            subtitle: "Pair your phone and control Lumen remotely",
            key: "mobile",
            hosts_itself: false,
            open: State::open_mobile_page,
            keys: ListKeys {
                first: Some(State::emulator_screen_key),
                ..ListKeys::NONE
            },
        },
        Evidence => PageSpec {
            title: "Evidence",
            subtitle: "What each turn ran, changed and spent, next to what the reply claimed",
            key: "evidence",
            hosts_itself: false,
            open: State::open_evidence_page,
            keys: ListKeys::NONE,
        },
        Inbox => PageSpec {
            title: "Inbox",
            subtitle: "Turns, approvals and jobs that finished while you were elsewhere",
            key: "inbox",
            hosts_itself: true,
            open: State::open_inbox,
            keys: ListKeys::NONE,
        },
        Tasks => PageSpec {
            title: "Tasks",
            subtitle: "Issues and pull requests from your task sources",
            key: "tasks",
            hosts_itself: true,
            open: State::open_tasks,
            keys: ListKeys::NONE,
        },
        Settings => PageSpec {
            title: "Settings",
            subtitle: "Preferences for Lumen",
            key: "settings",
            hosts_itself: true,
            open: State::show_settings,
            keys: ListKeys::NONE,
        },
    }
    unlisted {
        /// A panel or page a plugin draws, or a plugin's detail.
        Plugin => PageSpec {
            title: "Plugin",
            subtitle: "Drawn by a plugin",
            key: "plugin",
            hosts_itself: false,
            open: open_plugin_page,
            keys: ListKeys::NONE,
        },
    }
}

fn open_plugin_page(s: &mut State) {
    // Opened with a surface (`open_plugin_surface`); without one there is nothing to show.
    if s.plugin_surface_view().is_some() {
        s.route_to_page(PageKind::Plugin);
    }
}

fn artifacts_field_key(s: &mut State, key: &KeyInput) -> bool {
    let edits = matches!(
        key,
        KeyInput::Text(_)
            | KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Left
            | KeyInput::Right
            | KeyInput::Home
            | KeyInput::End
    );
    if edits {
        edit_field_key(&mut s.pages.artifacts.query, key);
        s.artifacts_filter_changed();
    }
    edits
}

fn artifacts_step(s: &mut State, down: bool) {
    if down {
        let count = s.artifacts().len();
        if count > 0 {
            let next = (s.artifacts_selected() + 1).min(count.saturating_sub(1));
            s.artifacts_select(next);
        }
    } else {
        let current = s.artifacts_selected();
        s.artifacts_select(current.saturating_sub(1));
    }
}

fn skills_step(s: &mut State, down: bool) {
    let count = s.skills_visible().len();
    if count > 0 {
        let step = if down { 1 } else { -1 };
        let current = s.pages.skills.selected as isize + step;
        let next = current.clamp(0, count as isize - 1) as usize;
        s.pages.skills.selected = next;
        // Focus follows, so Enter opens the entry and Shift+F10 its menu.
        s.focus_page_row(&format!("skills.item.{next}"));
    }
}

/// What a tab of the right inspector declares.
pub(crate) struct InspectorSpec {
    /// Stable name stored in the session store and used in element keys.
    pub(crate) key: &'static str,
    /// Message id of the tab's name.
    pub(crate) label_id: &'static str,
    /// Whether the activity bar offers the tab.
    pub(crate) available: fn(&State) -> bool,
}

panes! {
    /// A tab of the right inspector's activity bar.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum InspectorTab: InspectorSpec {
        #[default]
        Files => InspectorSpec {
            key: "files",
            label_id: "scm.tab.files",
            available: |_| true,
        },
        /// Past agent CLI sessions of this workspace.
        Agents => InspectorSpec {
            key: "agents",
            label_id: "agents.continue_session",
            available: |_| true,
        },
        SourceControl => InspectorSpec {
            key: "source-control",
            label_id: "scm.tab.source_control",
            available: State::workspace_has_repo,
        },
        Search => InspectorSpec {
            key: "search",
            label_id: "scm.tab.search",
            available: |_| true,
        },
        Notes => InspectorSpec {
            key: "notes",
            label_id: "scm.tab.notes",
            available: |_| true,
        },
        /// Tests found in source, when the folder is a cargo, go or pytest project.
        Tests => InspectorSpec {
            key: "tests",
            label_id: "tests.tab",
            available: State::tests_available,
        },
        /// Panels contributed by plugins.
        Plugins => InspectorSpec {
            key: "plugins",
            label_id: "scm.tab.plugins",
            available: |s| !s.plugin_dock_panels().is_empty(),
        },
    }
}

impl InspectorTab {
    /// Stable name stored in the session store.
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.spec().key
    }

    /// Message id of the tab's name.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        self.spec().label_id
    }

    /// Whether the activity bar offers the tab now.
    #[must_use]
    pub fn available(self, state: &State) -> bool {
        (self.spec().available)(state)
    }

    /// Parse a stored name; unknown values fall back to the default tab.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == value)
    }
}
