//! The pane preferences record and its defaults.

use super::*;

/// What an agent CLI may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentPermission {
    /// The CLI's own prompts (no flag).
    #[default]
    Ask,
    /// Edits are approved, commands still ask.
    Auto,
    /// Nothing asks: the CLI's "yolo" flag.
    Full,
}

impl AgentPermission {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Auto, Self::Full];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::Full => "full",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.id() == id)
    }
}

pub(super) const fn catalog_permission(mode: AgentPermission) -> lumen_agents::launch::Permission {
    match mode {
        AgentPermission::Ask => lumen_agents::launch::Permission::Manual,
        AgentPermission::Auto => lumen_agents::launch::Permission::Auto,
        AgentPermission::Full => lumen_agents::launch::Permission::Yolo,
    }
}

/// True when the CLI has a launch flag for `mode` (Ask is always available).
#[must_use]
pub fn supports_permission(agent: &str, mode: AgentPermission) -> bool {
    lumen_agents::spec(agent).is_some_and(|spec| {
        lumen_agents::launch::supports_permission(spec, catalog_permission(mode))
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanePrefs {
    /// Agent CLI id the catalog marks as default; empty picks the first enabled one found.
    pub default_agent: String,
    /// Permission every agent CLI launches with.
    pub permission: AgentPermission,
    /// Per-agent permission, by catalog id.
    pub permission_overrides: BTreeMap<String, AgentPermission>,
    /// Where agents open unless one has its own choice: terminal tab or chat.
    pub agent_default_surface: crate::agent_surface::AgentSurface,
    /// Per-agent surface, by catalog id.
    pub agent_surfaces: BTreeMap<String, crate::agent_surface::AgentSurface>,
    /// Agent CLIs hidden from launch.
    pub disabled_agents: BTreeSet<String>,
    /// Pre-accept the "trust this folder" prompt of Claude and Codex for launched folders.
    pub trust_folders: bool,
    /// Stop idle, finished agent tabs after `hibernate_idle_minutes` and resume the same
    /// conversation when the tab is shown again.
    pub hibernate_agents: bool,
    /// Idle minutes before a finished agent tab hibernates (1 to 1440).
    pub hibernate_idle_minutes: u32,
    /// Look up newer releases of the installed agent CLIs once a day and say when one is out.
    pub check_agent_updates: bool,
    /// Re-send the prompt of a turn that was cut off by closing the app.
    pub resume_running_chats: bool,
    /// Send "continue" when a usage limit lifts.
    pub continue_after_limit: bool,
    /// Switch to the next provider profile when a usage limit is hit.
    pub auto_switch_account: bool,
    /// `gh pr create --draft`.
    pub pr_draft: bool,
    /// New branch name: `{name}`, `{date}`, `{user}`; empty uses the branch prefix.
    pub branch_template: String,
    /// Show the Automations button in the rail.
    pub show_automations_button: bool,
    /// Show the Tasks button in the rail.
    pub show_tasks_button: bool,
    /// Rail visibility for the remaining destinations and the auto-hide preference.
    pub show_artifacts_button: bool,
    pub show_skills_button: bool,
    pub show_plugins_button: bool,
    pub show_mobile_button: bool,
    pub rail_auto_hide: bool,
    /// Show the app name in the title bar.
    pub show_titlebar_app_name: bool,
    /// Show the status bar.
    pub status_bar_visible: bool,
    /// Status bar: usage display Used/Remaining and indicator visibility.
    pub status_usage_remaining: bool,
    pub status_show_usage: bool,
    pub status_show_resources: bool,
    /// The floating terminal exists: its shortcut, toolbar toggle and status bar button work.
    pub floating_terminal_enabled: bool,
    /// Show the floating terminal toggle in the status bar.
    pub floating_terminal_status_button: bool,
    pub appearance_reduce_effects: bool,
    // --- Settings panes A: terminal, browser, mobile, share, plugins ---
    pub terminal_shell_mode: String,
    pub terminal_contrast: u8,
    pub terminal_bold_bright: bool,
    pub terminal_inline_images: bool,
    pub terminal_image_previews: bool,
    pub terminal_scroll_normal_x100: u16,
    pub terminal_scroll_tui_x100: u16,
    pub terminal_scrollback_custom: bool,
    pub http_proxy_url: String,
    pub http_proxy_bypass: String,
    /// Settings file only: leave the post-quantum key exchange out of TLS connections, for a
    /// network that drops the larger first message.
    pub tls_disable_post_quantum: bool,
    pub mcp_share_process: bool,
    /// Send large sets of MCP tool definitions only as the model asks for them.
    pub mcp_defer_tools: bool,
    pub terminal_scroll_on_input: bool,
    pub terminal_right_click_paste: bool,
    pub terminal_focus_follows_mouse: bool,
    pub terminal_trim_indent_copy: bool,
    pub terminal_allow_osc52: bool,
    pub terminal_predict_remote: u8,
    pub terminal_predicted_style: u8,
    pub terminal_save_history: bool,
    pub terminal_option_as_alt: u8,
    pub terminal_jis_yen: bool,
    pub browser_agent_use: bool,
    /// Agents may control the desktop through helper processes.
    pub computer_use: bool,
    /// Ask for approval before each mutating desktop action.
    pub computer_ask_each_action: bool,
    /// Kill-switch chord that stops computer use while held/pressed in Lumen.
    pub computer_kill_chord: String,
    pub browser_zoom: u8,
    pub browser_memory_saver: bool,
    pub browser_memory_minutes: u8,
    pub browser_user_agent: u8,
    pub browser_link_routing: u8,
    pub browser_modifier_shift: bool,
    pub browser_open_background: bool,
    pub browser_open_placement: u8,
    pub browser_plain_click: u8,
    pub browser_middle_click: u8,
    pub browser_localhost_labels: bool,
    pub browser_profile_new_tabs: u8,
    /// User agent sent when `browser_user_agent` is Custom.
    pub browser_custom_user_agent: String,
    /// Browser settings modal: "", "profile", "cookies" or "permissions".
    pub browser_dialog: String,
    pub browser_dialog_error: String,
    /// Whether the Add remote host dialog is open.
    pub remote_dialog_open: bool,
    pub browser_remote_workspaces: u8,
    pub browser_ssh_workspaces: u8,
    pub mobile_machine_name: String,
    pub mobile_emulator_enabled: bool,
    /// Which device an attach without a name picks: 0 last used, 1 ask every time, 2 the
    /// specific device in `mobile_emulator_device`.
    pub mobile_emulator_open: u8,
    /// Simulator UDID or AVD name used when `mobile_emulator_open` is 2.
    pub mobile_emulator_device: String,
    /// Skills: let the Lumen CLI and agents publish skill links.
    pub share_allow_publish: bool,
    /// Sharing pane: destination index into `DestinationKind::ALL`.
    pub share_destination: u8,
    /// Artifacts: allow publishing public artifact links (UI, CLI and agents).
    pub share_publish_links: bool,
    /// A chat that has cost this much waits for another send; 0 turns the pause off.
    pub session_spend_limit_cents: u32,
    /// The same for what all chats cost on one local day.
    pub daily_spend_limit_cents: u32,
    /// Appearance theme slots, editor themes and interface font.
    /// Browser tab: show device presets and the console/network log.
    pub browser_devtools: bool,
    /// Browser tab: the open-pages list is folded away.
    pub browser_pages_hidden: bool,
    pub theme_light_slot: String,
    pub theme_dark_slot: String,
    pub app_font_family: String,
    /// Usage pane: show the Usage Analytics summary.
    pub usage_analytics: bool,
    /// Keep the local record of what each chat's turns ran, changed and spent.
    pub evidence_ledger: bool,
    /// `provider/model` for exploration subagents; empty keeps the chat's model.
    pub explore_model: String,
    /// `provider/model` for context summaries and commit messages; empty keeps the chat's model.
    pub side_model: String,
    pub plugin_filter: String,
    pub plugin_sort: String,
    pub task_show_github: bool,
    pub task_show_gitlab: bool,
    pub task_show_linear: bool,
    pub task_show_jira: bool,
    /// Drop spoken filler words from dictated text.
    pub remove_fillers: bool,
    /// End non-empty files with a line break on save.
    pub final_newline: bool,
    /// Strip spaces and tabs at line ends on save.
    pub trim_trailing_whitespace: bool,
    /// Write unsaved buffers when a message is sent, so the agent reads what is on screen.
    pub save_before_turn: bool,
    /// The file as this window last saw it; other windows write it too.
    #[serde(skip)]
    pub(crate) file: lumen_core::fsutil::SharedFile,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: lumen_core::lenient::Extra,
}

impl Default for PanePrefs {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            default_agent: String::new(),
            permission: AgentPermission::Ask,
            permission_overrides: BTreeMap::new(),
            agent_default_surface: crate::agent_surface::AgentSurface::Terminal,
            agent_surfaces: BTreeMap::new(),
            disabled_agents: BTreeSet::new(),
            trust_folders: false,
            hibernate_agents: false,
            hibernate_idle_minutes: 30,
            check_agent_updates: true,
            resume_running_chats: true,
            continue_after_limit: false,
            auto_switch_account: false,
            pr_draft: false,
            branch_template: String::new(),
            show_automations_button: true,
            show_tasks_button: true,
            show_artifacts_button: true,
            show_skills_button: true,
            show_plugins_button: true,
            show_mobile_button: true,
            rail_auto_hide: false,
            show_titlebar_app_name: true,
            status_bar_visible: true,
            status_usage_remaining: false,
            status_show_usage: true,
            status_show_resources: true,
            floating_terminal_enabled: true,
            floating_terminal_status_button: true,
            appearance_reduce_effects: false,
            terminal_shell_mode: "system".to_owned(),
            terminal_contrast: 0,
            terminal_bold_bright: true,
            terminal_inline_images: true,
            terminal_image_previews: true,
            terminal_scroll_normal_x100: 115,
            terminal_scroll_tui_x100: 100,
            terminal_scrollback_custom: false,
            http_proxy_url: String::new(),
            http_proxy_bypass: String::new(),
            tls_disable_post_quantum: false,
            mcp_share_process: true,
            mcp_defer_tools: true,
            terminal_scroll_on_input: true,
            terminal_right_click_paste: false,
            terminal_focus_follows_mouse: false,
            terminal_trim_indent_copy: true,
            terminal_allow_osc52: true,
            terminal_predict_remote: 0,
            terminal_predicted_style: 0,
            terminal_save_history: true,
            terminal_option_as_alt: 0,
            terminal_jis_yen: false,
            browser_agent_use: true,
            computer_use: false,
            computer_ask_each_action: true,
            computer_kill_chord: lumen_computer::DEFAULT_KILL_CHORD.to_owned(),
            browser_zoom: 3,
            browser_memory_saver: true,
            browser_memory_minutes: 3,
            browser_user_agent: 0,
            browser_link_routing: 1,
            browser_modifier_shift: false,
            browser_open_background: false,
            browser_open_placement: 0,
            browser_plain_click: 0,
            browser_middle_click: 1,
            browser_localhost_labels: false,
            browser_profile_new_tabs: 0,
            browser_custom_user_agent: String::new(),
            browser_dialog: String::new(),
            browser_dialog_error: String::new(),
            remote_dialog_open: false,
            browser_remote_workspaces: 1,
            browser_ssh_workspaces: 1,
            mobile_machine_name: String::new(),
            mobile_emulator_enabled: true,
            mobile_emulator_open: 0,
            mobile_emulator_device: String::new(),
            share_allow_publish: false,
            share_destination: 0,
            share_publish_links: false,
            session_spend_limit_cents: 0,
            daily_spend_limit_cents: 0,
            browser_devtools: false,
            browser_pages_hidden: false,
            theme_light_slot: "built-in".to_owned(),
            theme_dark_slot: "built-in".to_owned(),
            app_font_family: "geist".to_owned(),
            usage_analytics: true,
            evidence_ledger: true,
            explore_model: String::new(),
            side_model: String::new(),
            plugin_filter: "all".to_owned(),
            plugin_sort: "popular".to_owned(),
            task_show_github: true,
            task_show_gitlab: true,
            task_show_linear: true,
            task_show_jira: true,
            remove_fillers: true,
            final_newline: false,
            trim_trailing_whitespace: false,
            save_before_turn: true,
            file: Default::default(),
        }
    }
}
