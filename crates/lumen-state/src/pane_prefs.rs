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

/// Arguments (and environment) that put `agent` in `mode`. Empty when the CLI has no such mode.
#[must_use]
pub fn permission_flags(
    agent: &str,
    mode: AgentPermission,
) -> (Vec<&'static str>, Vec<(&'static str, &'static str)>) {
    use AgentPermission::{Ask, Auto, Full};
    let args: &[&str] = match (agent, mode) {
        (_, Ask) => &[],
        ("claude", Auto) => &["--permission-mode", "acceptEdits"],
        ("claude", Full) => &["--dangerously-skip-permissions"],
        ("codex", Auto) => &["--full-auto"],
        ("codex", Full) => &["--dangerously-bypass-approvals-and-sandbox"],
        ("gemini", Auto) => &["--approval-mode", "auto_edit"],
        ("gemini", Full) => &["--yolo"],
        ("cursor-agent", Full) => &["--force"],
        ("copilot", Full) => &["--allow-all-tools"],
        ("droid", Auto) => &["--auto", "medium"],
        ("droid", Full) => &["--skip-permissions-unsafe"],
        ("aider", Auto | Full) => &["--yes-always"],
        ("amp", Full) => &["--dangerously-allow-all"],
        _ => &[],
    };
    let env: Vec<(&str, &str)> = match (agent, mode) {
        ("goose", Auto | Full) => vec![("GOOSE_MODE", "auto")],
        _ => Vec::new(),
    };
    (args.to_vec(), env)
}

/// True when the CLI has a launch flag for `mode` (Ask is always available).
#[must_use]
pub fn supports_permission(agent: &str, mode: AgentPermission) -> bool {
    let (args, env) = permission_flags(agent, mode);
    mode == AgentPermission::Ask || !args.is_empty() || !env.is_empty()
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
    /// Agent CLIs hidden from launch.
    pub disabled_agents: BTreeSet<String>,
    /// Pre-accept the "trust this folder" prompt of Claude and Codex for launched folders.
    pub trust_folders: bool,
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
    pub browser_remote_workspaces: u8,
    pub browser_ssh_workspaces: u8,
    pub mobile_show_button: bool,
    pub mobile_machine_name: String,
    pub mobile_terminal_size: u8,
    pub mobile_emulator_enabled: bool,
    pub mobile_emulator_open: u8,
    pub mobile_copy_android: bool,
    pub share_allow_publish: bool,
    pub share_show_skills_button: bool,
    /// Sharing pane: destination index into `DestinationKind::ALL`.
    pub share_destination: u8,
    pub share_artifact_links: bool,
    pub share_show_artifacts_button: bool,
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
            disabled_agents: BTreeSet::new(),
            trust_folders: false,
            resume_running_chats: true,
            continue_after_limit: false,
            auto_switch_account: false,
            pr_draft: false,
            branch_template: String::new(),
            show_automations_button: true,
            terminal_shell_mode: "system".to_owned(),
            terminal_gpu: 0,
            terminal_contrast: 0,
            terminal_bold_bright: true,
            terminal_inline_images: true,
            terminal_image_previews: true,
            terminal_scroll_normal_x100: 115,
            terminal_scroll_fast_x100: 500,
            terminal_scroll_tui_x100: 100,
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
            browser_memory_minutes: 1,
            browser_user_agent: 0,
            browser_link_routing: 0,
            browser_modifier_shift: true,
            browser_open_background: false,
            browser_open_placement: 0,
            browser_plain_click: 0,
            browser_middle_click: 0,
            browser_localhost_labels: true,
            browser_profile_new_tabs: 0,
            browser_remote_workspaces: 0,
            browser_ssh_workspaces: 0,
            mobile_show_button: false,
            mobile_machine_name: String::new(),
            mobile_terminal_size: 0,
            mobile_emulator_enabled: false,
            mobile_emulator_open: 0,
            mobile_copy_android: true,
            share_allow_publish: false,
            share_show_skills_button: false,
            share_destination: 0,
            share_artifact_links: true,
            share_show_artifacts_button: false,
            plugin_filter: "all".to_owned(),
            plugin_sort: "popular".to_owned(),
            task_show_github: true,
            task_show_gitlab: true,
            task_show_linear: true,
            task_show_jira: true,
            remove_fillers: false,
            final_newline: false,
            trim_trailing_whitespace: false,
        }
    }
}

impl PanePrefs {
    pub(crate) fn load(dir: &Path) -> Self {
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

    /// The permission `agent` launches with.
    #[must_use]
    pub fn permission_for(&self, agent: &str) -> AgentPermission {
        self.permission_overrides
            .get(agent)
            .copied()
            .unwrap_or(self.permission)
    }

    #[must_use]
    pub fn agent_enabled(&self, agent: &str) -> bool {
        !self.disabled_agents.contains(agent)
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

/// Record that `folder` is trusted for Claude (`<home>/.claude.json`) and Codex
/// (`<home>/.codex/config.toml`). Existing entries stay untouched.
pub fn pre_trust_folder(home: &Path, agent: &str, folder: &Path) -> Result<(), String> {
    let key = folder.to_string_lossy().into_owned();
    match agent {
        "claude" => {
            let path = home.join(".claude.json");
            let mut root: serde_json::Value = match std::fs::read_to_string(&path) {
                Ok(text) => serde_json::from_str(&text).map_err(|err| err.to_string())?,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
                Err(err) => return Err(err.to_string()),
            };
            let projects = root
                .as_object_mut()
                .ok_or("not an object")?
                .entry("projects")
                .or_insert_with(|| serde_json::json!({}));
            let entry = projects
                .as_object_mut()
                .ok_or("projects is not an object")?
                .entry(key)
                .or_insert_with(|| serde_json::json!({}));
            let entry = entry.as_object_mut().ok_or("project is not an object")?;
            if entry
                .get("hasTrustDialogAccepted")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            {
                return Ok(());
            }
            entry.insert("hasTrustDialogAccepted".into(), true.into());
            let text = serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?;
            lumen_core::fsutil::write_atomic(&path, text).map_err(|err| err.to_string())
        }
        "codex" => {
            let path = home.join(".codex").join("config.toml");
            let mut text = std::fs::read_to_string(&path).unwrap_or_default();
            let header = format!("[projects.{}]", toml_key(&key));
            if text.contains(&header) {
                return Ok(());
            }
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!("\n{header}\ntrust_level = \"trusted\"\n"));
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            }
            lumen_core::fsutil::write_atomic(&path, text).map_err(|err| err.to_string())
        }
        _ => Ok(()),
    }
}

fn toml_key(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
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

    fn edit_pane_prefs(&mut self, edit: impl FnOnce(&mut PanePrefs)) {
        edit(&mut self.agent_launch.prefs);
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

    /// Permission flags and environment `agent` launches with, minus what the user's own
    /// arguments already set.
    pub(crate) fn permission_launch(
        &self,
        agent: &str,
        user_args: &[String],
    ) -> (Vec<String>, Vec<(String, String)>) {
        let mode = self.agent_launch.prefs.permission_for(agent);
        let (args, env) = permission_flags(agent, mode);
        let present = args
            .iter()
            .filter(|arg| arg.starts_with("--"))
            .any(|flag| user_args.iter().any(|a| a == flag));
        let args = if present {
            Vec::new()
        } else {
            args.into_iter().map(str::to_owned).collect()
        };
        let env = env
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        (args, env)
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

    /// Pre-accept the trust prompt for the folder an agent starts in, when the switch is on.
    pub(crate) fn pre_trust_for_launch(&self, agent: &str) {
        if !self.agent_launch.prefs.trust_folders {
            return;
        }
        let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
            return;
        };
        let _ = pre_trust_folder(&home, agent, &self.cwd);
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
            let step = if which == 0 { 5 } else { 25 };
            *field = if up {
                (*field + step).min(1000)
            } else {
                (*field).saturating_sub(step).max(25)
            };
        });
    }
    pub fn reset_terminal_scroll_speed(&mut self) {
        self.set_pref(|p| {
            p.terminal_scroll_normal_x100 = 115;
            p.terminal_scroll_fast_x100 = 500;
            p.terminal_scroll_tui_x100 = 100;
        });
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
    }
    pub fn set_terminal_predicted_style(&mut self, index: u8) {
        self.set_pref(|p| p.terminal_predicted_style = index.min(2));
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
    }
    pub fn set_browser_memory_saver(&mut self, on: bool) {
        self.set_pref(|p| p.browser_memory_saver = on);
    }
    pub fn set_browser_memory_minutes(&mut self, index: u8) {
        self.set_pref(|p| p.browser_memory_minutes = index.min(3));
    }
    pub fn set_browser_user_agent(&mut self, index: u8) {
        self.set_pref(|p| p.browser_user_agent = index.min(2));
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
        self.set_pref(|p| p.browser_plain_click = index.min(1));
    }
    pub fn set_browser_middle_click(&mut self, index: u8) {
        self.set_pref(|p| p.browser_middle_click = index.min(1));
    }
    pub fn set_browser_localhost_labels(&mut self, on: bool) {
        self.set_pref(|p| p.browser_localhost_labels = on);
    }
    pub fn set_browser_profile_new_tabs(&mut self, index: u8) {
        self.set_pref(|p| p.browser_profile_new_tabs = index.min(1));
    }
    pub fn set_browser_remote_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_remote_workspaces = index.min(1));
    }
    pub fn set_browser_ssh_workspaces(&mut self, index: u8) {
        self.set_pref(|p| p.browser_ssh_workspaces = index.min(1));
    }
    pub fn set_mobile_show_button(&mut self, on: bool) {
        self.set_pref(|p| p.mobile_show_button = on);
    }
    pub fn set_mobile_machine_name(&mut self, name: String) {
        self.set_pref(|p| p.mobile_machine_name = name);
    }
    pub fn set_mobile_terminal_size(&mut self, index: u8) {
        self.set_pref(|p| p.mobile_terminal_size = index.min(2));
    }
    pub fn set_mobile_emulator_enabled(&mut self, on: bool) {
        self.set_pref(|p| p.mobile_emulator_enabled = on);
    }
    pub fn set_mobile_emulator_open(&mut self, index: u8) {
        self.set_pref(|p| p.mobile_emulator_open = index.min(1));
    }
    pub fn set_mobile_copy_android(&mut self, on: bool) {
        self.set_pref(|p| p.mobile_copy_android = on);
    }
    pub fn set_share_allow_publish(&mut self, on: bool) {
        self.set_pref(|p| p.share_allow_publish = on);
    }
    pub fn set_share_show_skills_button(&mut self, on: bool) {
        self.set_pref(|p| p.share_show_skills_button = on);
    }
    pub fn set_share_destination(&mut self, index: u8) {
        self.set_pref(|p| p.share_destination = index.min(3));
    }
    pub fn set_share_artifact_links(&mut self, on: bool) {
        self.set_pref(|p| p.share_artifact_links = on);
    }
    pub fn set_share_show_artifacts_button(&mut self, on: bool) {
        self.set_pref(|p| p.share_show_artifacts_button = on);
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
            _ => p.task_show_jira = on,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_trims_and_ends_with_newline() {
        assert_eq!(tidy_text("a  \nb\t", true, true), "a\nb\n");
        assert_eq!(tidy_text("a  ", false, false), "a  ");
        assert_eq!(tidy_text("a \r\nb", false, true), "a\r\nb");
        assert_eq!(tidy_text("", true, true), "");
    }

    #[test]
    fn ymd_formats_known_dates() {
        assert_eq!(ymd(0), "19700101");
        assert_eq!(ymd(1_709_164_800), "20240229");
    }

    #[test]
    fn full_access_flags_per_agent() {
        assert_eq!(
            permission_flags("claude", AgentPermission::Full).0,
            ["--dangerously-skip-permissions"]
        );
        assert!(
            permission_flags("claude", AgentPermission::Ask)
                .0
                .is_empty()
        );
        assert!(supports_permission("codex", AgentPermission::Auto));
        assert!(!supports_permission("opencode", AgentPermission::Full));
    }

    #[test]
    fn default_override_rules() {
        let mut prefs = PanePrefs::default();
        assert_eq!(prefs.permission_for("claude"), AgentPermission::Ask);
        prefs
            .permission_overrides
            .insert("claude".into(), AgentPermission::Full);
        assert_eq!(prefs.permission_for("claude"), AgentPermission::Full);
        assert_eq!(prefs.permission_for("codex"), AgentPermission::Ask);
    }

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
    fn agent_tool_switches_and_kill_switch_chord_work() {
        use lumen_input::{Chord, ChordKey, ChordMods};
        let dir = std::env::temp_dir().join(format!(
            "lumen-agent-tools-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = State::new_with_data_dir(dir.clone());
        let defaults = lumen_computer::ToolSettings::load(&dir);
        assert!(defaults.browser_use);
        assert!(!defaults.computer_use);
        state.set_browser_agent_use(false);
        assert!(!lumen_computer::ToolSettings::load(&dir).browser_use);
        state.set_computer_use(true);
        state.set_computer_ask_each_action(false);
        let saved = lumen_computer::ToolSettings::load(&dir);
        assert!(saved.computer_use);
        assert!(!saved.computer_ask_each_action);
        assert_eq!(
            saved.computer_kill_chord,
            lumen_computer::DEFAULT_KILL_CHORD
        );
        assert!(!state.computer_kill_switch_engaged());
        let chord = Chord {
            key: ChordKey::Char('.'),
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        };
        assert!(state.computer_kill_switch_chord(chord));
        assert!(state.computer_kill_switch_engaged());
        state.release_computer_kill_switch();
        assert!(!state.computer_kill_switch_engaged());
        let other = Chord {
            key: ChordKey::Char('k'),
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        };
        assert!(!state.computer_kill_switch_chord(other));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
