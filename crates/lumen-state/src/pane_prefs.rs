//! Defaults edited in the Agents, Chat, Git, Automations panes: what permission an agent CLI
//! launches with, which CLI is the default, folder trust, chat resume, account switching and the
//! pull request defaults. They live in `pane_prefs.json` beside `preferences.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::State;

/// Render a chord for comparison with the configured kill-switch chord.
fn chord_to_text(chord: lumen_input::Chord) -> String {
    let mut parts = Vec::new();
    if chord.mods.cmd {
        parts.push("cmd");
    }
    if chord.mods.alt {
        parts.push("alt");
    }
    if chord.mods.shift {
        parts.push("shift");
    }
    let key = match chord.key {
        lumen_input::ChordKey::Left => "left".to_owned(),
        lumen_input::ChordKey::Right => "right".to_owned(),
        lumen_input::ChordKey::Up => "arrowup".to_owned(),
        lumen_input::ChordKey::Down => "arrowdown".to_owned(),
        lumen_input::ChordKey::Home => "home".to_owned(),
        lumen_input::ChordKey::End => "end".to_owned(),
        lumen_input::ChordKey::PageUp => "pageup".to_owned(),
        lumen_input::ChordKey::PageDown => "pagedown".to_owned(),
        lumen_input::ChordKey::Backspace => "delete".to_owned(),
        lumen_input::ChordKey::Delete => "delete".to_owned(),
        lumen_input::ChordKey::Enter => "return".to_owned(),
        lumen_input::ChordKey::Insert => "insert".to_owned(),
        lumen_input::ChordKey::F(n) => format!("f{n}"),
        lumen_input::ChordKey::Char(ch) => ch.to_string(),
    };
    parts.push(&key);
    parts.join("+")
}

const FILE: &str = "pane_prefs.json";
const MAX_BYTES: u64 = 64 * 1024;
const TEMPLATE_MAX: usize = 80;

/// Branch name templates offered in Settings (empty is the branch prefix).
pub const BRANCH_TEMPLATES: [&str; 4] = ["", "{user}/{name}", "{date}-{name}", "feature/{name}"];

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

const fn catalog_permission(mode: AgentPermission) -> lumen_agents::launch::Permission {
    match mode {
        AgentPermission::Ask => lumen_agents::launch::Permission::Manual,
        AgentPermission::Auto => lumen_agents::launch::Permission::Auto,
        AgentPermission::Full => lumen_agents::launch::Permission::Yolo,
    }
}

/// Arguments (and environment) that put `agent` in `mode`, from the catalog. Empty when the CLI
/// has no such mode.
#[must_use]
pub fn permission_flags(
    agent: &str,
    mode: AgentPermission,
) -> (Vec<&'static str>, Vec<(&'static str, &'static str)>) {
    let Some(spec) = lumen_agents::spec(agent) else {
        return (Vec::new(), Vec::new());
    };
    let (args, env) = lumen_agents::launch::permission_preset(spec, catalog_permission(mode));
    (args.to_vec(), env.to_vec())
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
    pub terminal_gpu: u8,
    pub terminal_contrast: u8,
    pub terminal_bold_bright: bool,
    pub terminal_inline_images: bool,
    pub terminal_image_previews: bool,
    pub terminal_scroll_normal_x100: u16,
    pub terminal_scroll_fast_x100: u16,
    pub terminal_scroll_tui_x100: u16,
    pub terminal_scrollback_custom: bool,
    pub http1_compat: bool,
    pub http_proxy_url: String,
    pub http_proxy_bypass: String,
    pub mcp_share_process: bool,
    pub terminal_scroll_on_input: bool,
    pub terminal_right_click_paste: bool,
    pub terminal_focus_follows_mouse: bool,
    pub terminal_trim_indent_copy: bool,
    pub terminal_allow_osc52: bool,
    pub terminal_predict_remote: u8,
    pub terminal_predicted_style: u8,
    pub terminal_max_running: u32,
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
    /// Inline validation or import error shown in the open browser dialog.
    pub browser_dialog_error: String,
    /// Whether the Add remote host dialog is open.
    pub remote_dialog_open: bool,
    /// Named browser session profiles beyond the built-in Default profile.
    pub browser_profiles: Vec<String>,
    /// Remembered site permission decisions: origin -> Allow/Block/Ask.
    pub browser_site_permissions: BTreeMap<String, String>,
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
    /// Signed in for sharing (local account flag; sign-out gates publishing).
    pub share_signed_in: bool,
    /// Appearance theme slots, editor themes and interface font.
    pub theme_light_slot: String,
    pub theme_dark_slot: String,
    pub app_font_family: String,
    pub app_icon: u8,
    /// Usage pane: show the Usage Analytics summary.
    pub usage_analytics: bool,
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
}

impl Default for PanePrefs {
    fn default() -> Self {
        Self {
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
            terminal_gpu: 0,
            terminal_contrast: 0,
            terminal_bold_bright: true,
            terminal_inline_images: true,
            terminal_image_previews: true,
            terminal_scroll_normal_x100: 115,
            terminal_scroll_fast_x100: 500,
            terminal_scroll_tui_x100: 100,
            terminal_scrollback_custom: false,
            http1_compat: false,
            http_proxy_url: String::new(),
            http_proxy_bypass: String::new(),
            mcp_share_process: true,
            terminal_scroll_on_input: true,
            terminal_right_click_paste: false,
            terminal_focus_follows_mouse: false,
            terminal_trim_indent_copy: true,
            terminal_allow_osc52: true,
            terminal_predict_remote: 0,
            terminal_predicted_style: 0,
            terminal_max_running: 12,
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
            browser_profiles: Vec::new(),
            browser_site_permissions: BTreeMap::new(),
            browser_remote_workspaces: 0,
            browser_ssh_workspaces: 0,
            mobile_machine_name: String::new(),
            mobile_emulator_enabled: true,
            mobile_emulator_open: 0,
            mobile_emulator_device: String::new(),
            share_allow_publish: false,
            share_destination: 0,
            share_publish_links: false,
            share_signed_in: false,
            theme_light_slot: "built-in".to_owned(),
            theme_dark_slot: "built-in".to_owned(),
            app_font_family: "geist".to_owned(),
            app_icon: 0,
            usage_analytics: true,
            plugin_filter: "all".to_owned(),
            plugin_sort: "popular".to_owned(),
            task_show_github: true,
            task_show_gitlab: true,
            task_show_linear: true,
            task_show_jira: true,
            remove_fillers: true,
            final_newline: false,
            trim_trailing_whitespace: false,
        }
    }
}

impl PanePrefs {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut prefs: Self = match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                lumen_core::fsutil::preserve_corrupt(&path);
                Self::from_json_keeping_valid_fields(&text)
            }),
            Err(_) => Self::default(),
        };
        prefs.migrate_agent_ids();
        lumen_provider::set_shared_processes(prefs.mcp_share_process);
        prefs.apply_browser_runtime();
        prefs.apply_http_proxy();
        prefs.sync_emulator_settings(dir);
        prefs
    }

    /// What the `lumen emulator` commands read from the data directory.
    pub(crate) fn emulator_settings(&self) -> lumen_platform::emulator::EmulatorSettings {
        lumen_platform::emulator::EmulatorSettings {
            enabled: self.mobile_emulator_enabled,
            opening: lumen_platform::emulator::OpeningMode::from_index(self.mobile_emulator_open),
            default_device: self.mobile_emulator_device.clone(),
        }
    }

    /// Mirror the emulator switches to `dir`, so the CLI (another process) follows Settings.
    /// Writes only when the file would change.
    pub(crate) fn sync_emulator_settings(&self, dir: &Path) {
        let wanted = self.emulator_settings();
        if lumen_platform::emulator::EmulatorSettings::load(dir) != wanted {
            let _ = wanted.save(dir);
        }
    }

    /// Hand the proxy settings to the shared HTTP client helper, so every agent built from now on
    /// goes through it. An invalid URL leaves no proxy (never a stale one).
    pub(crate) fn apply_http_proxy(&self) {
        // An invalid URL is rejected when typed (see `set_http_proxy_url`); a hand-edited file
        // simply yields a direct connection.
        let _ = lumen_common::net_proxy::configure(&self.http_proxy_url, &self.http_proxy_bypass);
    }

    /// Rebuild the prefs from a file that does not parse as a whole: every field that is valid on
    /// its own is kept, so one bad value does not reset the other ~70 settings.
    fn from_json_keeping_valid_fields(text: &str) -> Self {
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str::<serde_json::Value>(text)
        else {
            return Self::default();
        };
        let Ok(serde_json::Value::Object(mut merged)) = serde_json::to_value(Self::default())
        else {
            return Self::default();
        };
        for (key, value) in file {
            let Some(slot) = merged.get_mut(&key) else {
                continue;
            };
            let previous = std::mem::replace(slot, value);
            let broken =
                serde_json::from_value::<Self>(serde_json::Value::Object(merged.clone())).is_err();
            if let (true, Some(slot)) = (broken, merged.get_mut(&key)) {
                *slot = previous;
            }
        }
        serde_json::from_value(serde_json::Value::Object(merged)).unwrap_or_default()
    }

    /// Map agent ids an earlier version saved (`cursor-agent`) to the catalog's current ids.
    fn migrate_agent_ids(&mut self) {
        let canon = |id: &str| lumen_agents::canonical_id(id).to_owned();
        self.default_agent = canon(&self.default_agent);
        self.disabled_agents = self.disabled_agents.iter().map(|id| canon(id)).collect();
        self.permission_overrides = std::mem::take(&mut self.permission_overrides)
            .into_iter()
            .map(|(id, mode)| (canon(&id), mode))
            .collect();
        self.agent_surfaces = std::mem::take(&mut self.agent_surfaces)
            .into_iter()
            .map(|(id, surface)| (canon(&id), surface))
            .collect();
    }

    /// Push the browser settings that live outside the panel: which profile new browsers launch
    /// with (shared Default, or one per worktree).
    fn apply_browser_runtime(&self) {
        lumen_integrations::browser::set_shared_profile(self.browser_profile_new_tabs == 0);
    }

    fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_atomic(&dir.join(FILE), text).map_err(|err| err.to_string())
    }

    /// The permission `agent` launches with.
    #[must_use]
    pub fn permission_for(&self, agent: &str) -> AgentPermission {
        self.permission_overrides
            .get(lumen_agents::canonical_id(agent))
            .copied()
            .unwrap_or(self.permission)
    }

    #[must_use]
    pub fn agent_enabled(&self, agent: &str) -> bool {
        !self
            .disabled_agents
            .contains(lumen_agents::canonical_id(agent))
    }

    /// A new branch name from the template; `None` when no template is set.
    #[must_use]
    pub fn branch_from_template(&self, name: &str, date: &str, user: &str) -> Option<String> {
        let template = self.branch_template.trim();
        if template.is_empty() {
            return None;
        }
        Some(
            template
                .replace("{name}", name)
                .replace("{date}", date)
                .replace("{user}", user),
        )
    }
}

/// True when `text` can be a branch name template: printable, no spaces, no `..`, not ending in `/`.
#[must_use]
pub fn valid_branch_template(text: &str) -> bool {
    let text = text.trim();
    text.is_empty()
        || (text.chars().count() <= TEMPLATE_MAX
            && text.contains("{name}")
            && !text.contains("..")
            && !text.starts_with(['/', '-'])
            && !text.ends_with(['/', '.'])
            && text.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '{' | '}')
            }))
}

/// Record that `folder` is trusted for `agent` (any of the nine agents with a trust prompt)
/// under `home`. Existing entries stay untouched.
pub fn pre_trust_folder(home: &Path, agent: &str, folder: &Path) -> Result<(), String> {
    let Some(spec) = lumen_agents::spec(agent) else {
        return Ok(());
    };
    let ctx = lumen_agents::trust::TrustContext {
        home,
        env: &[],
        platform: lumen_agents::Platform::current(),
        now_secs: lumen_core::timeutil::now_secs(),
    };
    lumen_agents::trust::grant_for(spec, folder, &ctx)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

impl State {
    #[must_use]
    pub fn pane_prefs(&self) -> &PanePrefs {
        &self.agent_launch.prefs
    }

    fn save_pane_prefs(&mut self) {
        let dir = self.agent_launch.data_dir.clone();
        if let Err(err) = self.agent_launch.prefs.save(&dir) {
            self.status = crate::status::StatusMessage::error(err);
        }
    }

    pub(crate) fn edit_pane_prefs(&mut self, edit: impl FnOnce(&mut PanePrefs)) {
        edit(&mut self.agent_launch.prefs);
        lumen_provider::set_shared_processes(self.agent_launch.prefs.mcp_share_process);
        self.agent_launch.prefs.apply_http_proxy();
        let data_dir = self.agent_launch.data_dir.clone();
        self.agent_launch.prefs.sync_emulator_settings(&data_dir);
        self.agent_launch.prefs.apply_browser_runtime();
        self.save_pane_prefs();
    }

    /// The agent CLI new agents start as: the chosen default when installed and enabled, else the
    /// first installed enabled one.
    #[must_use]
    pub fn default_agent_id(&self) -> Option<&str> {
        let prefs = &self.agent_launch.prefs;
        let usable = |cli: &&crate::AgentCli| cli.status.installed() && prefs.agent_enabled(cli.id);
        self.agent_clis()
            .iter()
            .filter(usable)
            .find(|cli| cli.id == prefs.default_agent)
            .or_else(|| self.agent_clis().iter().find(usable))
            .map(|cli| cli.id)
    }

    pub fn set_default_agent(&mut self, id: &str) {
        let id = id.to_owned();
        self.edit_pane_prefs(|p| p.default_agent = id);
    }

    pub fn set_agent_permission_default(&mut self, mode: AgentPermission) {
        // Choosing for all agents clears the marked exceptions.
        self.edit_pane_prefs(|p| {
            p.permission = mode;
            p.permission_overrides.clear();
        });
    }

    /// Override one agent; the same mode as the default removes the override.
    pub fn set_agent_permission_override(&mut self, agent: &str, mode: AgentPermission) {
        let agent = agent.to_owned();
        self.edit_pane_prefs(|p| {
            if mode == p.permission {
                p.permission_overrides.remove(&agent);
            } else {
                p.permission_overrides.insert(agent, mode);
            }
        });
    }

    pub fn set_agent_enabled(&mut self, agent: &str, on: bool) {
        let agent = agent.to_owned();
        self.edit_pane_prefs(|p| {
            if on {
                p.disabled_agents.remove(&agent);
            } else {
                p.disabled_agents.insert(agent);
            }
        });
    }

    pub fn set_trust_folders(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.trust_folders = on);
    }

    pub fn set_resume_running_chats(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.resume_running_chats = on);
    }

    pub fn set_continue_after_limit(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.continue_after_limit = on);
    }

    pub fn set_auto_switch_account(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.auto_switch_account = on);
    }

    pub fn set_remove_fillers(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.remove_fillers = on);
    }

    pub fn set_final_newline(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.final_newline = on);
    }

    pub fn set_trim_trailing_whitespace(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.trim_trailing_whitespace = on);
    }

    /// Apply the save-time text rules to the open buffer as one undoable edit.
    pub(crate) fn tidy_editor_text_for_save(&mut self) {
        let prefs = &self.agent_launch.prefs;
        let (final_newline, trim) = (prefs.final_newline, prefs.trim_trailing_whitespace);
        let eol = self.settings_ui.prefs.editor_end_of_line;
        if !final_newline && !trim && eol == crate::settings::EditorEndOfLine::Auto {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let tidy = tidy_text(&editor.text, final_newline, trim);
        let tidy = convert_eol(&tidy, eol);
        if tidy != editor.text {
            self.edit_buffer(|field| field.replace_all(&tidy));
        }
    }

    pub fn set_pr_draft(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.pr_draft = on);
    }

    pub fn set_show_automations_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_automations_button = on);
    }

    pub fn set_show_tasks_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_tasks_button = on);
    }

    pub fn set_show_artifacts_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_artifacts_button = on);
    }

    pub fn set_show_skills_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_skills_button = on);
    }

    pub fn set_show_plugins_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_plugins_button = on);
    }

    pub fn set_show_mobile_button(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_mobile_button = on);
    }

    pub fn toggle_rail_auto_hide(&mut self) {
        let next = !self.pane_prefs().rail_auto_hide;
        self.edit_pane_prefs(|p| p.rail_auto_hide = next);
    }

    pub fn set_show_titlebar_app_name(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.show_titlebar_app_name = on);
    }

    pub fn set_status_usage_remaining(&mut self, on: bool) {
        self.set_pref(|p| p.status_usage_remaining = on);
    }
    pub fn set_status_show_usage(&mut self, on: bool) {
        self.set_pref(|p| p.status_show_usage = on);
    }
    pub fn set_status_show_resources(&mut self, on: bool) {
        self.set_pref(|p| p.status_show_resources = on);
    }
    /// Settings › Terminal › Floating terminal: turn the whole feature on or off. Turning it off
    /// minimizes an open panel (its shell keeps running).
    pub fn set_floating_terminal_enabled(&mut self, on: bool) {
        self.set_pref(|p| p.floating_terminal_enabled = on);
        if !on {
            self.close_floating_terminal();
        }
    }
    pub fn set_floating_terminal_status_button(&mut self, on: bool) {
        self.set_pref(|p| p.floating_terminal_status_button = on);
    }
    pub fn set_status_bar_visible(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.status_bar_visible = on);
    }

    /// Choose a template by its index in [`BRANCH_TEMPLATES`].
    pub fn set_branch_template_choice(&mut self, index: usize) {
        if let Some(template) = BRANCH_TEMPLATES.get(index) {
            self.set_branch_template(template);
        }
    }

    /// Choose how new worktree branches are named; one of [`BRANCH_TEMPLATES`] or empty.
    pub fn set_branch_template(&mut self, template: &str) {
        if !valid_branch_template(template) {
            self.status = crate::status::StatusMessage::error(crate::i18n::tr(
                "state.msg.not_a_valid_branch_template",
            ));
            return;
        }
        let value = template.trim().to_owned();
        self.edit_pane_prefs(|p| p.branch_template = value);
    }

    /// With "resume running chats" on, send the prompt again of the active chat's turn that the
    /// last quit cut off. Other chats keep the interrupted note and `/retry`.
    pub(crate) fn resume_interrupted_active_turn(&mut self) {
        if self.headless || !self.agent_launch.prefs.resume_running_chats {
            return;
        }
        let cut_off = self
            .active_session()
            .and_then(|session| session.messages.last())
            .is_some_and(|msg| msg.error && msg.text.ends_with(crate::chat::INTERRUPTED_NOTE));
        // Without a usable model the turn would only add a second error: keep the note.
        let ready = self
            .providers
            .find(&self.provider, &self.model)
            .is_some_and(|spec| spec.available);
        if cut_off && ready {
            self.retry_last_turn();
        }
    }
}

/// `text` with trailing blanks stripped from every line and a final line break added.
#[must_use]
pub(crate) fn tidy_text(text: &str, final_newline: bool, trim: bool) -> String {
    let mut out = if trim {
        let mut joined = String::with_capacity(text.len());
        let mut lines = text.split('\n').peekable();
        while let Some(line) = lines.next() {
            let body = line.strip_suffix('\r');
            let kept = body.unwrap_or(line).trim_end_matches([' ', '\t']);
            joined.push_str(kept);
            if body.is_some() {
                joined.push('\r');
            }
            if lines.peek().is_some() {
                joined.push('\n');
            }
        }
        joined
    } else {
        text.to_owned()
    };
    if final_newline && !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Rewrite line endings for an explicit `LF` or `CRLF` choice; `Auto` keeps the text.
#[must_use]
pub(crate) fn convert_eol(text: &str, mode: crate::settings::EditorEndOfLine) -> String {
    match mode {
        crate::settings::EditorEndOfLine::Auto => text.to_owned(),
        crate::settings::EditorEndOfLine::Lf => text.replace("\r\n", "\n"),
        crate::settings::EditorEndOfLine::Crlf => text.replace("\r\n", "\n").replace('\n', "\r\n"),
    }
}

/// `YYYYMMDD` (UTC) of a Unix time in seconds, for branch name templates.
#[must_use]
pub(crate) fn ymd(unix: u64) -> String {
    let days = (unix / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

// --- Settings panes A setters -------------------------------------------------------------
impl State {
    fn set_pref<F: FnOnce(&mut PanePrefs)>(&mut self, edit: F) {
        self.edit_pane_prefs(edit);
    }

    pub fn set_terminal_shell_mode(&mut self, custom: bool) {
        self.set_pref(|p| {
            p.terminal_shell_mode = if custom { "custom" } else { "system" }.to_owned()
        });
    }
    pub fn set_terminal_gpu(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_gpu = index.min(2));
    }
    pub fn set_terminal_contrast(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_contrast = index.min(2));
    }
    pub fn set_terminal_bold_bright(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_bold_bright = on);
    }
    pub fn set_terminal_inline_images(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_inline_images = on);
    }
    pub fn set_terminal_image_previews(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_image_previews = on);
    }
    pub fn step_terminal_scroll_speed(&mut self, which: u8, up: bool) {
        self.set_pref(|p| {
            let field = match which {
                0 => &mut p.terminal_scroll_normal_x100,
                1 => &mut p.terminal_scroll_fast_x100,
                _ => &mut p.terminal_scroll_tui_x100,
            };
            let (min, max, step) = match which {
                0 => (50, 300, 5),
                1 => (100, 1000, 50),
                _ => (100, 1000, 100),
            };
            *field = if up {
                (*field + step).min(max)
            } else {
                (*field).saturating_sub(step).max(min)
            };
        });
    }
    pub fn set_terminal_scroll_speed(&mut self, which: u8, x100: u16) {
        self.set_pref(|p| {
            let (min, max) = if which == 0 { (50, 300) } else { (100, 1000) };
            let field = match which {
                0 => &mut p.terminal_scroll_normal_x100,
                1 => &mut p.terminal_scroll_fast_x100,
                _ => &mut p.terminal_scroll_tui_x100,
            };
            *field = x100.clamp(min, max);
        });
    }
    pub fn reset_terminal_scroll_speed(&mut self) {
        self.set_pref(|p| {
            p.terminal_scroll_normal_x100 = 115;
            p.terminal_scroll_fast_x100 = 500;
            p.terminal_scroll_tui_x100 = 100;
        });
    }
    pub fn set_appearance_reduce_effects(&mut self, on: bool) {
        self.set_pref(|p| p.appearance_reduce_effects = on);
    }
    /// Save the proxy URL; `false` (with an error in the status line) when it is not a valid
    /// http, https or socks proxy URL.
    pub fn set_http_proxy_url(&mut self, value: &str) -> bool {
        if lumen_common::net_proxy::validate_url(value).is_err() {
            self.status = crate::status::StatusMessage::error(crate::i18n::tr(
                "settings_b.proxy.url_invalid",
            ));
            return false;
        }
        self.set_pref(|p| p.http_proxy_url = value.trim().to_owned());
        true
    }
    pub fn set_http_proxy_bypass(&mut self, value: &str) {
        self.set_pref(|p| p.http_proxy_bypass = value.trim().to_owned());
    }
    pub fn set_mcp_share_process(&mut self, on: bool) {
        self.set_pref(|p| p.mcp_share_process = on);
    }
    pub fn set_terminal_scroll_on_input(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_scroll_on_input = on);
    }
    pub fn set_terminal_right_click_paste(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_right_click_paste = on);
    }
    pub fn set_terminal_focus_follows_mouse(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_focus_follows_mouse = on);
    }
    pub fn set_terminal_trim_indent_copy(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_trim_indent_copy = on);
    }
    pub fn set_terminal_allow_osc52(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_allow_osc52 = on);
    }
    pub fn set_terminal_predict_remote(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_predict_remote = index.min(2));
        self.apply_terminal_preferences();
    }
    pub fn set_terminal_predicted_style(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_predicted_style = index.min(2));
        self.apply_terminal_preferences();
    }
    pub fn step_terminal_max_running(&mut self, up: bool) {
        self.set_pref(|p| {
            p.terminal_max_running = if up {
                (p.terminal_max_running + 1).min(64)
            } else {
                (p.terminal_max_running.saturating_sub(1)).max(1)
            }
        });
    }
    pub fn set_terminal_save_history(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_save_history = on);
    }
    pub fn set_terminal_option_as_alt(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_option_as_alt = index.min(3));
    }
    pub fn set_terminal_jis_yen(&mut self, on: bool) {
        self.set_pref(|p| p.terminal_jis_yen = on);
    }
    pub fn set_browser_agent_use(&mut self, on: bool) {
        self.set_pref(|p| p.browser_agent_use = on);
        self.sync_agent_tools();
    }
    pub fn set_computer_use(&mut self, on: bool) {
        self.set_pref(|p| p.computer_use = on);
        self.sync_agent_tools();
    }
    pub fn set_computer_ask_each_action(&mut self, on: bool) {
        self.set_pref(|p| p.computer_ask_each_action = on);
        self.sync_agent_tools();
    }
    /// Write the agent tool switches where the native provider tools read them.
    pub fn sync_agent_tools(&mut self) {
        let prefs = self.pane_prefs().clone();
        let settings = lumen_computer::ToolSettings {
            browser_use: prefs.browser_agent_use,
            computer_use: prefs.computer_use,
            computer_ask_each_action: prefs.computer_ask_each_action,
            computer_kill_chord: prefs.computer_kill_chord.clone(),
        };
        let dir = self.agent_launch.data_dir.clone();
        if let Err(err) = settings.save(&dir) {
            self.status = crate::status::StatusMessage::error(err);
        }
    }
    /// Engage the computer-use kill switch (sentinel file checked before every action).
    pub fn engage_computer_kill_switch(&mut self) {
        let dir = self.agent_launch.data_dir.clone();
        match lumen_computer::engage_kill_switch(&dir) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(crate::i18n::tr(
                    "state.msg.computer_use_stopped",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }
    /// Release the computer-use kill switch.
    pub fn release_computer_kill_switch(&mut self) {
        let dir = self.agent_launch.data_dir.clone();
        match lumen_computer::release_kill_switch(&dir) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(crate::i18n::tr(
                    "state.msg.computer_use_released",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }
    /// Whether the computer-use kill switch is engaged.
    pub fn computer_kill_switch_engaged(&self) -> bool {
        lumen_computer::kill_switch_engaged(&self.agent_launch.data_dir)
    }
    /// Helper programs present on PATH for the current OS.
    pub fn computer_helper_status(&self) -> Vec<(&'static str, bool)> {
        let os = lumen_computer::TargetOs::current();
        let computer = lumen_computer::Computer::new(os);
        let names: &[&'static str] = match os {
            lumen_computer::TargetOs::MacOs => &["screencapture", "osascript", "cliclick"],
            lumen_computer::TargetOs::Linux => &["grim", "import", "xdotool", "ydotool"],
            lumen_computer::TargetOs::Windows => &["powershell", "pwsh"],
        };
        names
            .iter()
            .map(|name| (*name, computer.which(name).is_some()))
            .collect()
    }
    /// Open one permission onboarding pane in System Settings (macOS deep link).
    pub fn open_computer_permission_settings(&mut self, step_id: &str) {
        let computer = lumen_computer::Computer::new(lumen_computer::TargetOs::current());
        match computer.open_permission_settings(step_id) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(crate::i18n::tr(
                    "state.msg.opened_permission_settings",
                ));
            }
            Err(err) => self.status = crate::status::StatusMessage::error(err),
        }
    }
    /// Kill-switch hotkey: engages the sentinel when computer use is on and the chord matches.
    pub fn computer_kill_switch_chord(&mut self, chord: lumen_input::Chord) -> bool {
        if !self.pane_prefs().computer_use {
            return false;
        }
        let configured = self.pane_prefs().computer_kill_chord.clone();
        let pressed = chord_to_text(chord);
        let Ok(pressed_chord) = lumen_computer::KeyChord::parse(&pressed) else {
            return false;
        };
        let Ok(wanted) = lumen_computer::KeyChord::parse(&configured) else {
            return false;
        };
        if pressed_chord.canonical() != wanted.canonical() {
            return false;
        }
        self.engage_computer_kill_switch();
        true
    }
    pub fn set_browser_zoom(&mut self, index: u8) {
        self.set_pref(|p| p.browser_zoom = index.min(6));
        self.browser_apply_default_zoom();
    }
    pub fn set_browser_memory_saver(&mut self, on: bool) {
        self.set_pref(|p| p.browser_memory_saver = on);
    }
    pub fn set_browser_memory_minutes(&mut self, index: u8) {
        self.set_pref(|p| p.browser_memory_minutes = index.min(3));
    }
    pub fn set_browser_user_agent(&mut self, index: u8) {
        self.set_pref(|p| p.browser_user_agent = index.min(2));
        self.browser_apply_identity();
    }
    pub fn set_browser_link_routing(&mut self, index: u8) {
        self.set_pref(|p| p.browser_link_routing = index.min(2));
    }
    pub fn set_browser_modifier_shift(&mut self, on: bool) {
        self.set_pref(|p| p.browser_modifier_shift = on);
    }
    pub fn set_browser_open_background(&mut self, on: bool) {
        self.set_pref(|p| p.browser_open_background = on);
    }
    pub fn set_browser_open_placement(&mut self, index: u8) {
        self.set_pref(|p| p.browser_open_placement = index.min(2));
    }
    pub fn set_browser_plain_click(&mut self, index: u8) {
        self.set_pref(|p| p.browser_plain_click = index.min(2));
    }
    pub fn set_browser_middle_click(&mut self, index: u8) {
        self.set_pref(|p| p.browser_middle_click = index.min(2));
    }
    pub fn set_browser_localhost_labels(&mut self, on: bool) {
        self.set_pref(|p| p.browser_localhost_labels = on);
    }
    pub fn set_browser_profile_new_tabs(&mut self, index: u8) {
        self.set_pref(|p| p.browser_profile_new_tabs = index.min(1));
    }

    pub fn browser_dialog_open(&mut self, kind: &str) {
        self.set_pref(|p| {
            p.browser_dialog = kind.to_owned();
            p.browser_dialog_error.clear();
        });
        let field = match kind {
            "profile" => Some(crate::SettingsField::BrowserProfileName),
            "permissions" => Some(crate::SettingsField::BrowserSiteOrigin),
            "cookies" => Some(crate::SettingsField::BrowserCookieFile),
            _ => None,
        };
        if let Some(field) = field {
            self.settings_focus_field(field);
        }
    }

    pub fn browser_dialog_close(&mut self) {
        self.set_pref(|p| {
            p.browser_dialog.clear();
            p.browser_dialog_error.clear();
        });
        self.settings_blur();
    }

    fn browser_dialog_fail(&mut self, message: String) {
        self.edit_pane_prefs(|p| p.browser_dialog_error = crate::error_text::localize(&message));
    }

    pub fn browser_profile_create(&mut self) {
        let name = self
            .settings_ui
            .text(crate::SettingsField::BrowserProfileName)
            .trim()
            .to_owned();
        if name.is_empty() {
            let msg = crate::i18n::tr("settings_a.browser.profile_name_required").to_owned();
            self.browser_dialog_fail(msg);
            return;
        }
        if name.chars().count() > 40 {
            let msg = crate::i18n::tr("settings_a.browser.profile_name_too_long").to_owned();
            self.browser_dialog_fail(msg);
            return;
        }
        let duplicate = name.eq_ignore_ascii_case("Default")
            || self
                .pane_prefs()
                .browser_profiles
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&name));
        if duplicate {
            let msg = crate::i18n::tr_args(
                "settings_a.browser.profile_name_duplicate",
                &[("name", crate::i18n::Arg::Str(&name))],
            );
            self.browser_dialog_fail(msg);
            return;
        }
        self.edit_pane_prefs(|p| {
            p.browser_profiles.push(name.clone());
            p.browser_dialog_error.clear();
        });
        self.settings_set_text(crate::SettingsField::BrowserProfileName, "");
        self.browser_dialog_close();
        self.settings_note(crate::i18n::tr_args(
            "settings_a.browser.profile_created",
            &[("name", crate::i18n::Arg::Str(&name))],
        ));
    }

    pub fn browser_profile_remove(&mut self, name: &str) {
        self.edit_pane_prefs(|p| {
            p.browser_profiles.retain(|item| item != name);
            p.browser_dialog_error.clear();
        });
        self.settings_note(crate::i18n::tr_args(
            "settings_a.browser.profile_removed",
            &[("name", crate::i18n::Arg::Str(name))],
        ));
    }

    pub fn browser_permission_add(&mut self) {
        let raw = self
            .settings_ui
            .text(crate::SettingsField::BrowserSiteOrigin)
            .trim()
            .to_owned();
        let host = raw
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let valid = !host.is_empty()
            && host.chars().count() <= 253
            && !host.starts_with('.')
            && !host.ends_with('.')
            && !host.contains("..")
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
        if !valid || (!host.contains('.') && host != "localhost" && !host.contains(':')) {
            let msg = crate::i18n::tr("settings_a.browser.site_invalid").to_owned();
            self.browser_dialog_fail(msg);
            return;
        }
        let origin = host.trim_end_matches('/').to_owned();
        self.edit_pane_prefs(|p| {
            p.browser_site_permissions
                .entry(origin)
                .or_insert_with(|| "Allow".to_owned());
            p.browser_dialog_error.clear();
        });
        self.settings_set_text(crate::SettingsField::BrowserSiteOrigin, "");
    }

    pub fn browser_permission_cycle(&mut self, origin: &str) {
        self.edit_pane_prefs(|p| {
            if let Some(decision) = p.browser_site_permissions.get_mut(origin) {
                let next = match decision.as_str() {
                    "Allow" => "Block",
                    "Block" => "Ask",
                    _ => "Allow",
                };
                *decision = next.to_owned();
            }
            p.browser_dialog_error.clear();
        });
    }

    pub fn browser_permission_remove(&mut self, origin: &str) {
        self.edit_pane_prefs(|p| {
            p.browser_site_permissions.remove(origin);
            p.browser_dialog_error.clear();
        });
    }
    pub fn set_browser_remote_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_remote_workspaces = index.min(1));
    }
    pub fn set_browser_ssh_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_ssh_workspaces = index.min(1));
    }
    pub fn set_mobile_machine_name(&mut self, name: String) {
        self.set_pref(|p| p.mobile_machine_name = name);
    }
    pub fn set_mobile_emulator_enabled(&mut self, on: bool) {
        self.set_pref(|p| p.mobile_emulator_enabled = on);
        if on {
            self.emulator_refresh();
        }
    }
    pub fn set_mobile_emulator_open(&mut self, index: u8) {
        self.set_pref(|p| p.mobile_emulator_open = index.min(2));
    }
    pub fn set_mobile_emulator_default_device(&mut self, device: &str) {
        self.set_pref(|p| p.mobile_emulator_device = device.trim().to_owned());
    }
    pub fn set_share_allow_publish(&mut self, on: bool) {
        self.set_pref(|p| p.share_allow_publish = on);
    }
    pub fn set_share_destination(&mut self, index: u8) {
        self.set_pref(|p| p.share_destination = index.min(3));
    }
    pub fn set_share_publish_links(&mut self, on: bool) {
        self.set_pref(|p| p.share_publish_links = on);
    }
    pub fn set_theme_light_slot(&mut self, slot: &'static str) {
        self.set_pref(|p| p.theme_light_slot = slot.to_owned());
    }
    pub fn set_theme_dark_slot(&mut self, slot: &'static str) {
        self.set_pref(|p| p.theme_dark_slot = slot.to_owned());
    }
    pub fn set_app_font_family(&mut self, slot: &'static str) {
        self.set_pref(|p| p.app_font_family = slot.to_owned());
    }
    pub fn set_theme_light_slot_index(&mut self, index: u8) {
        let id = self.theme_slot_id(false, index);
        self.set_pref(|p| p.theme_light_slot = id);
    }
    pub fn set_theme_dark_slot_index(&mut self, index: u8) {
        let id = self.theme_slot_id(true, index);
        self.set_pref(|p| p.theme_dark_slot = id);
    }
    pub fn set_app_icon(&mut self, index: u8) {
        self.set_pref(|p| p.app_icon = index.min(2));
    }
    pub fn set_app_font_family_index(&mut self, index: u8) {
        self.set_app_font_family(if index == 0 { "geist" } else { "system" });
    }
    pub fn set_share_signed_in(&mut self, on: bool) {
        self.set_pref(|p| p.share_signed_in = on);
    }
    pub fn set_usage_analytics(&mut self, on: bool) {
        self.set_pref(|p| p.usage_analytics = on);
    }
    pub fn reload_plugins(&mut self) {
        self.refresh_runtime_extensions_async();
        self.settings_show_note("Plugins rescanned");
    }
    pub fn set_plugin_filter(&mut self, filter: &str) {
        self.set_pref(|p| p.plugin_filter = filter.to_owned());
    }
    pub fn set_plugin_sort(&mut self, index: u8) {
        self.set_pref(|p| {
            p.plugin_sort = if index == 0 { "popular" } else { "name" }.to_owned();
        });
    }
    pub fn set_task_provider_shown(&mut self, provider: &str, on: bool) {
        self.set_pref(|p| match provider {
            "github" => p.task_show_github = on,
            "gitlab" => p.task_show_gitlab = on,
            "linear" => p.task_show_linear = on,
            "jira" => p.task_show_jira = on,
            _ => {}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_needs_name_and_safe_chars() {
        assert!(valid_branch_template(""));
        assert!(valid_branch_template("{user}/{name}"));
        assert!(!valid_branch_template("nope"));
        assert!(!valid_branch_template("a b/{name}"));
        let prefs = PanePrefs {
            branch_template: "{date}-{name}".into(),
            ..PanePrefs::default()
        };
        assert_eq!(
            prefs
                .branch_from_template("fix", "20240229", "me")
                .as_deref(),
            Some("20240229-fix")
        );
    }

    #[test]
    fn pre_trust_writes_claude_and_codex_once() {
        let home = std::env::temp_dir().join(format!("lumen-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join(".claude.json"),
            r#"{"projects":{"/other":{"x":1}},"k":2}"#,
        )
        .unwrap();
        let folder = Path::new("/work/app");
        pre_trust_folder(&home, "claude", folder).unwrap();
        pre_trust_folder(&home, "claude", folder).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(home.join(".claude.json")).unwrap())
                .unwrap();
        assert_eq!(
            json["projects"]["/work/app"]["hasTrustDialogAccepted"],
            true
        );
        assert_eq!(json["projects"]["/other"]["x"], 1);
        assert_eq!(json["k"], 2);
        pre_trust_folder(&home, "codex", folder).unwrap();
        pre_trust_folder(&home, "codex", folder).unwrap();
        let toml = std::fs::read_to_string(home.join(".codex/config.toml")).unwrap();
        assert_eq!(toml.matches("[projects.\"/work/app\"]").count(), 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn one_bad_field_keeps_the_other_fields() {
        let text =
            r#"{"terminal_max_running": 3, "permission": "bogus", "pr_draft": true, "gone": 1}"#;
        let prefs = PanePrefs::from_json_keeping_valid_fields(text);
        assert_eq!(prefs.terminal_max_running, 3);
        assert!(prefs.pr_draft);
        assert_eq!(prefs.permission, PanePrefs::default().permission);
        assert_eq!(
            PanePrefs::from_json_keeping_valid_fields("not json"),
            PanePrefs::default()
        );
    }

    #[test]
    fn proxy_url_is_validated_and_saved_trimmed() {
        let dir = lumen_core::testutil::TestDir::new("prefs-proxy");
        let mut state = State::headless_with_data_dir(dir.to_path_buf());
        assert!(!state.set_http_proxy_url("ftp://proxy:21"));
        assert!(!state.set_http_proxy_url("proxy-without-scheme"));
        assert_eq!(state.pane_prefs().http_proxy_url, "");
        assert!(state.set_http_proxy_url("  http://user:pw@proxy.local:3128 "));
        assert_eq!(
            state.pane_prefs().http_proxy_url,
            "http://user:pw@proxy.local:3128"
        );
        assert!(state.set_http_proxy_url(""), "empty clears the proxy");
        assert_eq!(state.pane_prefs().http_proxy_url, "");
    }

    #[test]
    fn scrollback_custom_follows_the_stored_rows() {
        let dir = lumen_core::testutil::TestDir::new("prefs-scrollback");
        let mut state = State::headless_with_data_dir(dir.to_path_buf());
        state.set_terminal_scrollback(10_000);
        assert!(!state.terminal_scrollback_is_custom());
        state.set_terminal_scrollback(7_777);
        assert!(
            state.terminal_scrollback_is_custom(),
            "a count that is no preset reads as Custom even without the flag"
        );
        state.set_terminal_scrollback(25_000);
        assert!(!state.terminal_scrollback_is_custom());
        state.set_terminal_scrollback_custom(true);
        assert!(state.terminal_scrollback_is_custom());
    }

    #[test]
    fn predictive_echo_settings_reach_remote_sessions_only() {
        use lumen_terminal::terminal::{PredictMode, PredictStyle};
        let dir = lumen_core::testutil::TestDir::new("prefs-predict");
        let mut state = State::headless_with_data_dir(dir.to_path_buf());
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Off, PredictStyle::Underline)
        );
        state.set_terminal_predict_remote(1);
        state.set_terminal_predicted_style(1);
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Auto, PredictStyle::Dim)
        );
        state.set_terminal_predict_remote(2);
        state.set_terminal_predicted_style(2);
        assert_eq!(
            state.terminal_prediction(),
            (PredictMode::Always, PredictStyle::Plain)
        );
        // Out-of-range indexes clamp to the last choice.
        state.set_terminal_predict_remote(9);
        assert_eq!(state.pane_prefs().terminal_predict_remote, 2);
    }
}
