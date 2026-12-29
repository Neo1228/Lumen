//! External agent catalog: launching installed CLI agents (Claude, Codex, Gemini, ...) in a
//! terminal tab, per-agent launch settings, install hints, command-failure cards and resumable
//! Claude/Codex sessions for the workspace.
//!
//! Detection and session scanning run on workers ([`Job`]) and are applied from `tick`; the UI
//! thread only reads the stored rows and spawns the chosen CLI through
//! [`State::open_terminal_program`].

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::{Lines, TextField};
use lumen_input::{Chord, ChordKey, KeyInput};
use serde::{Deserialize, Serialize};

use crate::AgentPermission;
use crate::State;
use crate::agent_hibernate::{AgentLaunchRecord, HibernateState};
use crate::agent_launch_detect::{AgentCliSpec, AgentCliStatus, detect_clis};
use crate::agent_launch_plan::{LaunchChoices, PostStartRun, permission_of};
use crate::agent_launch_sessions::{AgentSessionEntry, discover_agent_sessions};
use crate::composer_field::field::edit_field_key;
use crate::status::StatusMessage;
use crate::types::PickerKind;
use crate::util::{home_dir, split_tokens};
use lumen_agents::failure::{FailureAction, FailureKind};

/// File in the data directory that keeps per-agent launch settings.
pub const AGENT_CATALOG_FILE: &str = "agent_catalog.json";
/// Larger files are treated as damaged.
const MAX_FILE_BYTES: u64 = 128 * 1024;
/// Longest text stored in one settings field.
const MAX_FIELD_CHARS: usize = 4_000;
/// Longest model id stored for an external agent.
const MAX_MODEL_CHARS: usize = 120;
/// Last non-empty terminal lines shown on a failed launch card.
const FAILURE_TAIL_LINES: usize = 3;
/// A non-zero exit inside this window is a quick failure and raises a card.
pub const QUICK_FAILURE_WINDOW: Duration = Duration::from_secs(10);

/// The row, resolved executable and parsed environment a launch starts from.
type LaunchTarget = (AgentCli, String, Vec<(String, String)>);

/// One installed-or-missing agent CLI with its saved launch settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCli {
    pub id: &'static str,
    pub name: &'static str,
    pub program: &'static str,
    pub install_hint: &'static str,
    pub homepage: &'static str,
    pub models: &'static [&'static str],
    pub model_flag: Option<&'static str>,
    /// The catalog entry: launch mode, permission presets, icon, resume and update data.
    pub spec: &'static AgentCliSpec,
    pub status: AgentCliStatus,
    /// Program to run instead of the detected one, with leading arguments (`npx @openai/codex`).
    pub command: String,
    /// Extra arguments, parsed shell-like (`--verbose --mode plan`).
    pub args: String,
    /// Extra environment variables, one `KEY=VALUE` per line.
    pub env: String,
    /// Default prompt passed on launch; empty leaves the CLI at its own prompt.
    pub prompt: String,
    /// Chosen model, or empty for the CLI's default.
    pub model: String,
}

impl AgentCli {
    fn from_spec(spec: &'static AgentCliSpec, prefs: Option<&AgentPrefs>) -> Self {
        let prefs = prefs.cloned().unwrap_or_default();
        Self {
            id: spec.id,
            name: spec.label,
            program: spec.primary_command(),
            install_hint: spec
                .install_command(lumen_agents::Platform::current())
                .unwrap_or(spec.homepage),
            homepage: spec.homepage,
            models: spec.models,
            model_flag: spec.model_flag,
            spec,
            status: AgentCliStatus::Checking,
            command: prefs.command,
            args: prefs.args,
            env: prefs.env,
            prompt: prefs.prompt,
            model: prefs.model,
        }
    }

    fn prefs(&self) -> AgentPrefs {
        AgentPrefs {
            command: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            prompt: self.prompt.clone(),
            model: self.model.clone(),
        }
    }

    /// Installed version text (`"2.1.0"`) when detection reported one; empty otherwise.
    pub fn version_detail(&self) -> String {
        self.status.version().unwrap_or_default().to_owned()
    }

    /// Suggested model values with a `Default` entry first, for the catalog chips.
    pub fn model_options(&self) -> Vec<(&str, &str)> {
        let mut out = vec![("Default", "")];
        for model in self.models {
            out.push((model, model));
        }
        out
    }
}

/// Settings edited in the catalog for one field of an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentField {
    Command,
    Args,
    Env,
    Prompt,
}

impl AgentField {
    pub const ALL: [Self; 4] = [Self::Command, Self::Args, Self::Env, Self::Prompt];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Command => "Command",
            Self::Args => "Arguments",
            Self::Env => "Environment",
            Self::Prompt => "Default prompt",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Args => "args",
            Self::Env => "env",
            Self::Prompt => "prompt",
        }
    }

    pub const fn placeholder(self) -> &'static str {
        match self {
            Self::Command => "/opt/bin/claude",
            Self::Args => "--verbose --mode plan",
            Self::Env => "ANTHROPIC_API_KEY=…",
            Self::Prompt => "",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Command => "Run this instead of the detected program.",
            Self::Args => "Extra arguments passed before the model and prompt.",
            Self::Env => "One KEY=VALUE per line.",
            Self::Prompt => "Sent to the CLI on launch. Leave empty to start at its own prompt.",
        }
    }
}

/// A launched agent that exited non-zero quickly, shown as a card until dismissed or retried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFailure {
    pub agent_id: String,
    pub name: String,
    /// `exited with code 1` or `killed by …`.
    pub summary: String,
    /// The command line that ran.
    pub command: String,
    /// Last output lines from the terminal, when any.
    pub output: String,
    /// What went wrong, from the exit status and the captured output.
    pub kind: FailureKind,
    /// What the card offers besides retry (install, sign in, trust the folder).
    pub actions: Vec<FailureAction>,
    /// The output captured at the failure (bounded), for the Copy button.
    pub full_output: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct AgentPrefs {
    /// Program (and leading arguments) to run instead of the detected one.
    command: String,
    args: String,
    env: String,
    prompt: String,
    model: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct AgentCatalogFile {
    agents: BTreeMap<String, AgentPrefs>,
}

#[derive(Clone, Debug)]
struct LaunchRequest {
    permission: Option<AgentPermission>,
    agent_id: String,
    model: Option<String>,
    prompt: Option<String>,
}

#[derive(Clone, Debug)]
struct LaunchTrack {
    agent_id: String,
    name: String,
    command: String,
    started: Instant,
    process_id: Option<u32>,
}

/// Catalog, detection, session scan, editing and failure state.
pub(crate) struct AgentLaunchState {
    pub(crate) data_dir: PathBuf,
    pub(crate) prefs: crate::pane_prefs::PanePrefs,
    clis: Vec<AgentCli>,
    pub(crate) catalog_open: bool,
    detect_job: Option<Job<Vec<(&'static str, AgentCliStatus)>>>,
    pub(crate) detecting: bool,
    expanded: Option<String>,
    editing: Option<(String, AgentField)>,
    edit_field: TextField,
    catalog_scroll: f32,
    pub(crate) list: crate::agent_session_list::SessionList,
    sessions: Vec<AgentSessionEntry>,
    sessions_loading: bool,
    sessions_job: Option<Job<Vec<AgentSessionEntry>>>,
    sessions_workspace: Option<PathBuf>,
    /// Test override for the home directory session files live under.
    sessions_home: Option<PathBuf>,
    track: Option<LaunchTrack>,
    last_request: Option<LaunchRequest>,
    pub(crate) failure: Option<AgentFailure>,
    /// Catalog id of the agent CLI running in the terminal pane, for the workspace card glyph.
    pub(crate) running: Option<&'static str>,
    /// A prompt waiting for the started TUI's composer, then pasted and submitted.
    pub(crate) post_start: Option<PostStartRun>,
    /// The launch in progress must not change what the window shows.
    pub(crate) background: bool,
    pub(crate) hibernate: HibernateState,
    pub(crate) maintain: crate::agent_maintain::MaintainState,
    pub(crate) registry: crate::agent_registry::RegistryState,
    /// A launch held because the agent's executable changed.
    pub(crate) changed: Option<crate::agent_change::AgentChange>,
    /// Test override of the PATH detection searches.
    #[cfg(test)]
    pub(crate) detect_path_override: Option<String>,
}

impl std::fmt::Debug for AgentLaunchState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentLaunchState")
            .field("clis", &self.clis.len())
            .field("catalog_open", &self.catalog_open)
            .field("detecting", &self.detecting)
            .field("sessions", &self.sessions.len())
            .field("failure", &self.failure.is_some())
            .finish_non_exhaustive()
    }
}

impl AgentLaunchState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let file = load_catalog_file(&data_dir.join(AGENT_CATALOG_FILE));
        let clis = lumen_agents::AGENTS
            .iter()
            .map(|spec| AgentCli::from_spec(spec, saved_prefs(&file, spec)))
            .collect();
        Self {
            data_dir: data_dir.to_path_buf(),
            prefs: crate::pane_prefs::PanePrefs::load(data_dir),
            clis,
            catalog_open: false,
            detect_job: None,
            detecting: false,
            expanded: None,
            editing: None,
            edit_field: TextField::new(Lines::Single).with_limit(MAX_FIELD_CHARS),
            catalog_scroll: 0.0,
            list: crate::agent_session_list::SessionList::default(),
            sessions: Vec::new(),
            sessions_loading: false,
            sessions_job: None,
            sessions_workspace: None,
            sessions_home: None,
            track: None,
            last_request: None,
            failure: None,
            running: None,
            post_start: None,
            background: false,
            hibernate: HibernateState::default(),
            maintain: crate::agent_maintain::MaintainState::new(data_dir),
            registry: crate::agent_registry::RegistryState::default(),
            changed: None,
            #[cfg(test)]
            detect_path_override: None,
        }
    }

    /// Catalog id of the agent CLI most recently started in the terminal pane.
    pub(crate) fn running_cli(&self) -> Option<&'static str> {
        self.running
    }

    /// The home folder session scans and folder trust use (tests point it at a temp folder).
    pub(crate) fn sessions_home(&self) -> Option<PathBuf> {
        self.sessions_home.clone()
    }
}

fn load_catalog_file(path: &Path) -> AgentCatalogFile {
    match crate::persist::read_capped_at(path, MAX_FILE_BYTES) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
            lumen_core::fsutil::preserve_corrupt(path);
            AgentCatalogFile::default()
        }),
        Err(_) => AgentCatalogFile::default(),
    }
}

/// The saved settings of `spec`; an id an earlier version saved (`cursor-agent`) still counts.
fn saved_prefs<'a>(file: &'a AgentCatalogFile, spec: &AgentCliSpec) -> Option<&'a AgentPrefs> {
    file.agents.get(spec.id).or_else(|| {
        spec.legacy_ids
            .iter()
            .find_map(|legacy| file.agents.get(*legacy))
    })
}

/// Parse the `KEY=VALUE` environment text. Blank lines are skipped; a malformed line is an error.
pub(crate) fn parse_env(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(crate::i18n::tr_args(
                "state.msg.environment_line_line_expected_key_value",
                &[(
                    "line",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(index + 1))),
                )],
            ));
        };
        let key = key.trim();
        let mut chars = key.chars();
        let valid = chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if !valid {
            return Err(crate::i18n::tr_args(
                "state.msg.environment_line_line_invalid_variable_name_key",
                &[
                    (
                        "line",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(index + 1))),
                    ),
                    (
                        "key",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(key))),
                    ),
                ],
            ));
        }
        let value = value.trim();
        if value.contains('\0') {
            return Err(crate::i18n::tr_args(
                "state.msg.environment_line_line_value_contains_nul",
                &[(
                    "line",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(index + 1))),
                )],
            ));
        }
        out.push((key.to_owned(), value.to_owned()));
    }
    Ok(out)
}

/// Normalize env text (trim lines, drop blank) for storage.
fn normalize_env(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Give a terminal agent the other repositories of the task, with its own flag. Agents without
/// one start in the working directory only.
fn add_task_roots(agent: &str, args: &mut Vec<String>, roots: &[PathBuf]) {
    let flag = match agent {
        "claude" | "codex" => "--add-dir",
        "gemini" => "--include-directories",
        _ => return,
    };
    // Options must come before a `--` that precedes the prompt.
    let at = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    let flags: Vec<String> = roots
        .iter()
        .flat_map(|root| [flag.to_owned(), root.to_string_lossy().into_owned()])
        .collect();
    args.splice(at..at, flags);
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_./=:".contains(ch))
    {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

fn format_command(program: &str, args: &[String]) -> String {
    let mut parts = vec![quote_arg(program)];
    parts.extend(args.iter().map(|arg| quote_arg(arg)));
    parts.join(" ")
}

/// Hash the installed agents in the background, so a later launch does not wait for it.
fn warm_agent_digests(statuses: &[(&'static str, AgentCliStatus)]) {
    let paths: Vec<PathBuf> = statuses
        .iter()
        .filter_map(|(_, status)| status.path().map(PathBuf::from))
        .collect();
    if paths.is_empty() {
        return;
    }
    // Without the thread the launch hashes for itself.
    let _ = std::thread::Builder::new()
        .name("lumen-agent-hash".to_owned())
        .spawn(move || paths.iter().for_each(|path| lumen_agents::pins::warm(path)));
}

impl State {
    /// The catalog rows, in catalog order.
    pub fn agent_clis(&self) -> &[AgentCli] {
        &self.fleet.agent_launch.clis
    }

    pub fn agent_cli(&self, id: &str) -> Option<&AgentCli> {
        let id = lumen_agents::canonical_id(id);
        self.fleet.agent_launch.clis.iter().find(|row| row.id == id)
    }

    pub fn agent_catalog_open(&self) -> bool {
        self.fleet.agent_launch.catalog_open
    }

    pub fn agent_detection_running(&self) -> bool {
        self.fleet.agent_launch.detecting
    }

    /// A CLI detection, session scan or conversation lookup is running, or a prompt waits for
    /// its composer: something only a poll notices finishing.
    pub(crate) fn agent_launch_pending(&self) -> bool {
        self.fleet.agent_launch.detect_job.is_some()
            || self.fleet.agent_launch.sessions_job.is_some()
            || self.fleet.agent_launch.post_start.is_some()
            || self.fleet.agent_launch.hibernate.scan.is_some()
            || self.fleet.agent_launch.maintain.pending()
            || self.agent_registry_loading()
    }

    pub fn agent_expanded(&self) -> Option<&str> {
        self.fleet.agent_launch.expanded.as_deref()
    }

    pub fn agent_sessions(&self) -> &[AgentSessionEntry] {
        &self.fleet.agent_launch.sessions
    }

    pub fn agent_sessions_loading(&self) -> bool {
        self.fleet.agent_launch.sessions_loading
    }

    pub fn agent_failure(&self) -> Option<&AgentFailure> {
        self.fleet.agent_launch.failure.as_ref()
    }

    /// The settings field being edited: `(agent id, field, buffer)`. The IME preedit follows it.
    pub fn agent_editing(&self) -> Option<(&str, AgentField, &str)> {
        self.fleet.agent_launch.editing.as_ref().map(|(id, field)| {
            (
                id.as_str(),
                *field,
                self.fleet.agent_launch.edit_field.text(),
            )
        })
    }

    /// The editing state of the active catalog field, when it is `field`.
    pub(crate) fn agent_edit_field(&self, field: AgentField) -> Option<&TextField> {
        let (_, active) = self.fleet.agent_launch.editing.as_ref()?;
        (*active == field).then_some(&self.fleet.agent_launch.edit_field)
    }

    pub(crate) fn agent_edit_field_mut(&mut self, field: AgentField) -> Option<&mut TextField> {
        let active = self
            .fleet
            .agent_launch
            .editing
            .as_ref()
            .map(|(_, field)| *field)?;
        if active != field {
            return None;
        }
        Some(&mut self.fleet.agent_launch.edit_field)
    }

    pub fn agent_editing_active(&self) -> bool {
        self.fleet.agent_launch.editing.is_some()
    }

    /// Scroll offset of the catalog overlay's list, in pixels.
    pub fn agent_catalog_scroll(&self) -> f32 {
        self.fleet.agent_launch.catalog_scroll
    }

    /// Put the catalog list at `offset` pixels.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_agent_catalog_scroll_for_test(&mut self, offset: f32) {
        self.fleet.agent_launch.catalog_scroll = offset;
    }

    /// Wheel over the catalog overlay: scroll the list and keep the event from the page behind it.
    pub(crate) fn agent_catalog_wheel(&mut self, delta: f32) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        // Room for every catalog row and every registry row; the view clamps to what it shows.
        let max = 14_000.0;
        self.fleet.agent_launch.catalog_scroll =
            (self.fleet.agent_launch.catalog_scroll - delta).clamp(0.0, max);
        true
    }

    /// Open the launcher overlay: start detection when it has not run and rescan workspace sessions.
    pub fn open_agent_catalog(&mut self) {
        self.fleet.agent_launch.catalog_open = true;
        self.fleet.agent_launch.expanded = None;
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
        self.fleet.agent_launch.catalog_scroll = 0.0;
        self.palette.picker = PickerKind::None;
        self.chats.searching = false;
        if self.fleet.agent_launch.detect_job.is_none()
            && !self
                .fleet
                .agent_launch
                .clis
                .iter()
                .any(|row| row.status.installed())
        {
            self.refresh_agent_clis();
        }
        self.refresh_agent_sessions();
    }

    pub fn close_agent_catalog(&mut self) {
        self.fleet.agent_launch.catalog_open = false;
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
        self.fleet.agent_launch.expanded = None;
        self.fleet.agent_launch.catalog_scroll = 0.0;
    }

    /// Take the saved per-agent settings from disk again, keeping what detection found.
    pub(crate) fn reload_catalog(&mut self) {
        let file = load_catalog_file(&self.fleet.agent_launch.data_dir.join(AGENT_CATALOG_FILE));
        for row in &mut self.fleet.agent_launch.clis {
            let status = row.status.clone();
            *row = AgentCli::from_spec(row.spec, saved_prefs(&file, row.spec));
            row.status = status;
        }
    }

    /// Start (or restart) detection of every catalog CLI off the UI thread.
    pub fn refresh_agent_clis(&mut self) {
        for row in &mut self.fleet.agent_launch.clis {
            row.status = AgentCliStatus::Checking;
        }
        self.fleet.agent_launch.detecting = true;
        #[cfg(test)]
        if let Some(path) = self.fleet.agent_launch.detect_path_override.clone() {
            self.fleet.agent_launch.detect_job = Some(Job::spawn(move || {
                let found =
                    crate::agent_launch_detect::detect_clis_in(&path, &[], Duration::from_secs(30));
                lumen_agents::plugin::all_specs()
                    .iter()
                    .map(|spec| spec.id)
                    .zip(found)
                    .collect()
            }));
            return;
        }
        let specs: Vec<&'static AgentCliSpec> = self
            .fleet
            .agent_launch
            .clis
            .iter()
            .map(|row| row.spec)
            .collect();
        self.fleet.agent_launch.detect_job = Some(Job::spawn(move || detect_clis(&specs)));
    }

    /// Make the catalog rows match the agents plugins contribute: add rows for new entries,
    /// drop rows of removed ones, and detect the new programs. Returns true when rows changed.
    pub(crate) fn sync_plugin_agent_rows(
        &mut self,
        entries: &[lumen_agents::plugin::PluginAgent],
    ) -> bool {
        let holder = self.fleet.agent_launch.data_dir.display().to_string();
        if !lumen_agents::plugin::set_plugin_agents(&holder, entries)
            && self
                .fleet
                .agent_launch
                .clis
                .iter()
                .filter(|row| row.id.starts_with("plugin/"))
                .count()
                == entries.len()
        {
            return false;
        }
        let file = load_catalog_file(&self.fleet.agent_launch.data_dir.join(AGENT_CATALOG_FILE));
        let wanted = lumen_agents::plugin::plugin_specs_of(&holder);
        let mut rows: Vec<AgentCli> = std::mem::take(&mut self.fleet.agent_launch.clis)
            .into_iter()
            .filter(|row| !row.id.starts_with("plugin/"))
            .collect();
        let before = rows.len();
        for spec in wanted {
            rows.push(AgentCli::from_spec(spec, file.agents.get(spec.id)));
        }
        let added = rows.len() > before;
        self.fleet.agent_launch.clis = rows;
        if added || self.fleet.agent_launch.detect_job.is_some() {
            self.refresh_agent_clis();
        }
        true
    }

    /// Start (or restart) the Claude/Codex session scan for the current workspace.
    pub fn refresh_agent_sessions(&mut self) {
        let home = self
            .fleet
            .agent_launch
            .sessions_home
            .clone()
            .or_else(home_dir);
        let Some(home) = home else {
            self.fleet.agent_launch.sessions.clear();
            self.fleet.agent_launch.sessions_loading = false;
            self.fleet.agent_launch.sessions_job = None;
            return;
        };
        let workspace = self.ws.cwd.clone();
        if self.fleet.agent_launch.sessions_workspace.as_ref() != Some(&workspace) {
            // Another workspace lists other sessions: start at its newest.
            self.fleet.agent_launch.list.rewind();
        }
        self.fleet.agent_launch.sessions_workspace = Some(workspace.clone());
        self.fleet.agent_launch.sessions_loading = true;
        self.fleet.agent_launch.sessions_job = Some(Job::spawn(move || {
            discover_agent_sessions(&home, &workspace)
        }));
    }

    /// Expand or collapse the settings panel of one agent row.
    pub fn toggle_agent_expanded(&mut self, id: &str) {
        if self.fleet.agent_launch.expanded.as_deref() == Some(id) {
            self.fleet.agent_launch.expanded = None;
            if self
                .fleet
                .agent_launch
                .editing
                .as_ref()
                .is_some_and(|(editing, _)| editing == id)
            {
                self.fleet.agent_launch.editing = None;
                self.fleet.agent_launch.edit_field.set_text("");
            }
        } else {
            self.fleet.agent_launch.expanded = Some(id.to_owned());
        }
    }

    /// Begin editing one settings field; the value starts in a buffer committed by Enter.
    pub fn begin_agent_edit(&mut self, id: &str, field: AgentField) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        if row.id != id {
            return;
        }
        let value = match field {
            AgentField::Command => row.command.clone(),
            AgentField::Args => row.args.clone(),
            AgentField::Env => row.env.clone(),
            AgentField::Prompt => row.prompt.clone(),
        };
        self.fleet.agent_launch.editing = Some((id.to_owned(), field));
        self.fleet.agent_launch.edit_field.set_text(&value);
        self.fleet.agent_launch.edit_field.move_doc_end(false);
        self.fleet.agent_launch.expanded = Some(id.to_owned());
    }

    pub fn cancel_agent_edit(&mut self) {
        self.fleet.agent_launch.editing = None;
        self.fleet.agent_launch.edit_field.set_text("");
    }

    /// Commit the edited buffer through the field's setter. On a validation error the editor
    /// stays open so the text can be fixed.
    pub(crate) fn commit_agent_edit(&mut self) -> bool {
        let Some((id, field)) = self.fleet.agent_launch.editing.clone() else {
            return true;
        };
        let text = self.fleet.agent_launch.edit_field.text().to_owned();
        let ok = match field {
            AgentField::Command => self.set_agent_command(&id, &text),
            AgentField::Args => self.set_agent_args(&id, &text),
            AgentField::Env => self.set_agent_env(&id, &text),
            AgentField::Prompt => self.set_agent_prompt(&id, &text),
        };
        if ok {
            self.fleet.agent_launch.editing = None;
            self.fleet.agent_launch.edit_field.set_text("");
        }
        ok
    }

    fn save_agent_catalog(&mut self) -> bool {
        let mut file = AgentCatalogFile::default();
        for row in &self.fleet.agent_launch.clis {
            let prefs = row.prefs();
            if prefs != AgentPrefs::default() {
                file.agents.insert(row.id.to_owned(), prefs);
            }
        }
        let text = match serde_json::to_string_pretty(&file) {
            Ok(text) => text,
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_save_agent_settings_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return false;
            }
        };
        let dir = &self.fleet.agent_launch.data_dir;
        if let Err(err) = fs::create_dir_all(dir)
            .map_err(|err| err.to_string())
            .and_then(|()| {
                lumen_core::fsutil::write_atomic(&dir.join(AGENT_CATALOG_FILE), text)
                    .map_err(|err| err.to_string())
            })
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_agent_settings_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return false;
        }
        true
    }

    /// Save the program to run instead of the detected one (empty goes back to detection). The
    /// first word is the program; the rest are arguments that come before everything else.
    pub fn set_agent_command(&mut self, id: &str, command: &str) -> bool {
        let trimmed = command
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        if trimmed.contains('\0') || trimmed.contains('\n') {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.the_command_must_be_one_line_of_text",
            ));
            return false;
        }
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.command = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.name_command_saved",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Save extra launch arguments for one agent.
    pub fn set_agent_args(&mut self, id: &str, args: &str) -> bool {
        let trimmed = args
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.args = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.name_arguments_arg0",
            &[
                (
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                ),
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(if self.agent_cli(id).is_some_and(|row| row.args.is_empty()) {
                            "default".to_owned()
                        } else {
                            "saved".to_owned()
                        }),
                    )),
                ),
            ],
        ));
        true
    }

    /// Save environment lines (`KEY=VALUE` per line); malformed input is refused.
    pub fn set_agent_env(&mut self, id: &str, env: &str) -> bool {
        if let Err(err) = parse_env(env) {
            self.status = StatusMessage::error(err);
            return false;
        }
        let normalized = normalize_env(env)
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.env = normalized;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.name_environment_saved",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Save the default prompt sent on launch.
    pub fn set_agent_prompt(&mut self, id: &str, prompt: &str) -> bool {
        let trimmed = prompt
            .trim()
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.prompt = trimmed;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.name_default_prompt_arg0",
            &[
                (
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                ),
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(if self.agent_cli(id).is_some_and(|row| row.prompt.is_empty()) {
                            "none".to_owned()
                        } else {
                            "saved".to_owned()
                        }),
                    )),
                ),
            ],
        ));
        true
    }

    /// Choose the model passed to launches of this agent (empty = the CLI's default).
    pub fn set_agent_model(&mut self, id: &str, model: &str) -> bool {
        let model = model
            .trim()
            .chars()
            .take(MAX_MODEL_CHARS)
            .collect::<String>();
        let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        else {
            return false;
        };
        row.model = model;
        let name = row.name;
        if !self.save_agent_catalog() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.name_model_saved",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        ));
        true
    }

    /// Copy the install command of a missing agent.
    pub fn copy_agent_install_hint(&mut self, id: &str) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        let hint = row.install_hint.to_owned();
        let name = row.name;
        let ok = self.clipboard_set(&hint);
        self.status = StatusMessage::from(if ok {
            crate::i18n::tr_args(
                "state.msg.copied_name_install_command",
                &[(
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                )],
            )
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Open the project page of an agent in the system browser.
    pub fn open_agent_homepage(&mut self, id: &str) {
        let Some(row) = self.agent_cli(id) else {
            return;
        };
        let url = row.homepage;
        if !crate::os::open_in_browser(url) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_open_url",
                &[(
                    "url",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&url)),
                )],
            ));
        }
    }

    pub fn dismiss_agent_failure(&mut self) {
        self.fleet.agent_launch.failure = None;
    }

    /// Retry the agent launch that produced the failure card.
    pub fn retry_agent_launch(&mut self) -> bool {
        let Some(request) = self.fleet.agent_launch.last_request.clone() else {
            self.fleet.agent_launch.failure = None;
            return false;
        };
        self.fleet.agent_launch.failure = None;
        self.launch_agent_with(
            &request.agent_id,
            request.model.as_deref(),
            request.permission,
            request.prompt.as_deref(),
        )
    }

    /// Launch an installed CLI agent in the terminal tab with its saved arguments, environment,
    /// model and default prompt.
    pub fn launch_agent_cli(&mut self, id: &str) -> bool {
        self.launch_agent_cli_with(id, None, None)
    }

    /// [`Self::launch_agent_cli`] with a per-launch model and prompt override.
    pub fn launch_agent_cli_with(
        &mut self,
        id: &str,
        model_override: Option<&str>,
        prompt_override: Option<&str>,
    ) -> bool {
        self.launch_agent_with(id, model_override, None, prompt_override)
    }

    /// Start a saved preset: the agent with its instructions, and the model and permission mode
    /// when the preset names them. The administrator policy still limits the mode.
    pub fn launch_agent_preset(
        &mut self,
        id: &str,
        model: &str,
        permission: Option<AgentPermission>,
        instructions: &str,
    ) -> bool {
        self.launch_agent_with(id, Some(model), permission, Some(instructions))
    }

    fn launch_agent_with(
        &mut self,
        id: &str,
        model_override: Option<&str>,
        permission_override: Option<AgentPermission>,
        prompt_override: Option<&str>,
    ) -> bool {
        let Some((row, program, env)) = self.launch_target(id) else {
            return false;
        };
        self.pre_trust_for_launch(&row, &env);
        let model = model_override
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_owned)
            .or_else(|| (!row.model.trim().is_empty()).then(|| row.model.trim().to_owned()));
        let prompt = prompt_override
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .map(str::to_owned)
            .or_else(|| (!row.prompt.trim().is_empty()).then(|| row.prompt.trim().to_owned()));
        let args = split_tokens(&row.args);
        let prefix: Vec<String> = split_tokens(&row.command).into_iter().skip(1).collect();
        let planned = self.plan_agent_launch(
            &row,
            &LaunchChoices {
                program: &program,
                prefix_args: &prefix,
                user_args: &args,
                env: &env,
                model: model.as_deref(),
                prompt: prompt.as_deref(),
                resume: None,
                permission: permission_override,
            },
        );
        self.fleet.agent_launch.last_request = Some(LaunchRequest {
            agent_id: row.id.to_owned(),
            model: model_override.map(str::to_owned),
            prompt: prompt_override.map(str::to_owned),
            permission: permission_override,
        });
        let mut planned = planned;
        add_task_roots(
            row.id,
            &mut planned.args,
            &self.task_extra_roots(&self.ws.cwd),
        );
        let ok = self.spawn_agent_program(&row, planned, row.name, true);
        if ok {
            let permission = permission_of(
                permission_override
                    .unwrap_or_else(|| self.fleet.agent_launch.prefs.permission_for(row.id)),
            );
            self.register_tab_agent(AgentLaunchRecord {
                agent: row.spec.id,
                user_args: args,
                user_env: env,
                model,
                permission,
                session: None,
            });
        }
        ok
    }

    /// Resume a past session in the terminal with the agent's own resume form
    /// (`claude --resume <id>`, `codex resume <id>`, ...).
    pub fn resume_agent_session(&mut self, agent: &str, session_id: &str) -> bool {
        self.resume_or_fork_agent_session(agent, session_id, false)
    }

    /// Start a copy of a past session in a new terminal tab (`claude --resume <id>
    /// --fork-session`, `codex fork <id>`). False when the agent cannot fork.
    pub fn fork_agent_session(&mut self, agent: &str, session_id: &str) -> bool {
        self.resume_or_fork_agent_session(agent, session_id, true)
    }

    fn resume_or_fork_agent_session(&mut self, agent: &str, session_id: &str, fork: bool) -> bool {
        let Some((row, program, env)) = self.launch_target(agent) else {
            return false;
        };
        let args = split_tokens(&row.args);
        let prefix: Vec<String> = split_tokens(&row.command).into_iter().skip(1).collect();
        let model = (!row.model.trim().is_empty()).then(|| row.model.trim().to_owned());
        let resume = lumen_agents::launch::ResumeTarget {
            id: session_id,
            transcript_path: None,
        };
        let planned = self.plan_agent_launch(
            &row,
            &LaunchChoices {
                program: &program,
                prefix_args: &prefix,
                user_args: &args,
                env: &env,
                model: model.as_deref(),
                prompt: None,
                resume: Some(resume),
                permission: None,
            },
        );
        let mut planned = planned;
        if fork {
            match row.id {
                "claude" => planned.args.push("--fork-session".to_owned()),
                "codex" => {
                    let Some(at) = planned.args.iter().position(|arg| arg == "resume") else {
                        return false;
                    };
                    planned.args[at] = "fork".to_owned();
                }
                _ => return false,
            }
        }
        let title = format!("{} {}", row.name, if fork { "fork" } else { "resume" });
        self.fleet.agent_launch.last_request = None;
        add_task_roots(
            row.id,
            &mut planned.args,
            &self.task_extra_roots(&self.ws.cwd),
        );
        let ok = self.spawn_agent_program(&row, planned, &title, false);
        if ok {
            let permission = permission_of(self.fleet.agent_launch.prefs.permission_for(row.id));
            let session = lumen_agents::sleep::SessionRef {
                id: session_id.to_owned(),
                transcript_path: None,
            };
            self.register_tab_agent(AgentLaunchRecord {
                agent: row.spec.id,
                user_args: args,
                user_env: env,
                model,
                permission,
                // A fork is a new conversation; its id is found from the agent's files later.
                session: (!fork).then_some(session),
            });
        }
        ok
    }

    /// Start again the launch that waited for a changed executable to be allowed; false when
    /// it cannot be repeated (a resumed session).
    pub(crate) fn repeat_held_launch(&mut self, agent_id: &str) -> bool {
        let Some(request) = self
            .fleet
            .agent_launch
            .last_request
            .clone()
            .filter(|request| request.agent_id == agent_id)
        else {
            return false;
        };
        self.launch_agent_with(
            &request.agent_id,
            request.model.as_deref(),
            request.permission,
            request.prompt.as_deref(),
        )
    }

    /// The catalog row, its resolved executable and its parsed environment, or a status error
    /// when the agent is unknown, missing, turned off or has a malformed environment.
    pub(crate) fn launch_target(&mut self, id: &str) -> Option<LaunchTarget> {
        let Some(row) = self.agent_cli(id).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.unknown_agent_id",
                &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
            ));
            return None;
        };
        let overridden = split_tokens(&row.command);
        let program = match overridden.split_first() {
            Some((first, _)) => Some(first.clone()),
            None => row.status.path().map(str::to_owned),
        };
        let Some(program) = program else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.arg0_isn_t_installed_arg1",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(row.name))),
                    ),
                    (
                        "arg1",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(row.install_hint))),
                    ),
                ],
            ));
            return None;
        };
        if !self.fleet.agent_launch.prefs.agent_enabled(row.id) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.agent_is_turned_off_in_settings",
                &[("name", crate::i18n::Arg::Str(row.name))],
            ));
            return None;
        }
        match parse_env(&row.env) {
            Ok(mut env) => {
                // The chosen managed sign-in applies unless the agent's own environment names
                // the same folder variable.
                for (key, value) in self.cli_account_env(row.id) {
                    if !env.iter().any(|(existing, _)| *existing == key) {
                        env.push((key, value));
                    }
                }
                Some((row, program, env))
            }
            Err(err) => {
                self.status = StatusMessage::error(err);
                None
            }
        }
    }

    fn spawn_agent_program(
        &mut self,
        row: &AgentCli,
        planned: lumen_agents::launch::LaunchPlan,
        title: &str,
        track_failure: bool,
    ) -> bool {
        if let Some(reason) = &planned.refused {
            self.status = StatusMessage::error(reason.clone());
            return false;
        }
        if self.hold_changed_agent(row.id, row.name, &planned.program) {
            return false;
        }
        let command = format_command(row.program, &planned.args);
        self.fleet.agent_launch.failure = None;
        self.fleet.agent_launch.post_start = None;
        self.begin_agent_run();
        if let Err(err) =
            self.open_terminal_program(&planned.program, &planned.args, &planned.env, title)
        {
            self.fleet.agent_launch.hibernate.pending_run = None;
            if track_failure {
                let observation = lumen_agents::failure::Observation {
                    spawn_error: Some(&err),
                    spawn_not_found: err.contains("No such file") || err.contains("not found"),
                    ..Default::default()
                };
                let classified = lumen_agents::failure::classify(
                    Some(row.spec),
                    lumen_agents::Platform::current(),
                    &observation,
                );
                self.fleet.agent_launch.failure = Some(AgentFailure {
                    agent_id: row.id.to_owned(),
                    name: row.name.to_owned(),
                    summary: crate::i18n::tr_with("korean.msg.could_not_start_2", &[("err", &err)]),
                    command,
                    output: String::new(),
                    kind: classified.kind,
                    actions: classified.actions,
                    full_output: String::new(),
                });
            }
            return false;
        }
        let background = self.fleet.agent_launch.background;
        if !background {
            self.fleet.agent_launch.running =
                crate::agent_launch_detect::agent_spec(row.id).map(|spec| spec.id);
        }
        let process_id = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.process_id());
        // The quick-failure watch follows the terminal on screen.
        if track_failure && !background {
            self.fleet.agent_launch.track = Some(LaunchTrack {
                agent_id: row.id.to_owned(),
                name: row.name.to_owned(),
                command,
                started: Instant::now(),
                process_id,
            });
        }
        if let Some(post) = planned.post_start {
            let hidden_run = self
                .fleet
                .agent_launch
                .hibernate
                .spawned_run
                .filter(|_| background);
            self.fleet.agent_launch.post_start =
                Some(PostStartRun::new(post, process_id, hidden_run));
        }
        if !background {
            self.close_agent_catalog();
        }
        true
    }

    /// Start a CLI agent in a terminal tab of `folder` and leave the window as it is: the shown
    /// workspace, tab and focus stay, and another folder's tab waits with its other terminals.
    pub(crate) fn launch_agent_cli_in_background(
        &mut self,
        folder: &Path,
        id: &str,
        prompt: &str,
    ) -> bool {
        self.sync_terminal_pane();
        let elsewhere = folder != self.ws.cwd;
        // Another folder has its own splits; only the primary pane exists in every one.
        let group = if elsewhere {
            lumen_core::dock::PRIMARY_GROUP
        } else {
            self.terms.term.group
        };
        let shown = elsewhere.then(|| {
            let mut pane = self
                .terms
                .parked_terminals
                .workspaces
                .get_mut(&crate::persist::ws_key(folder))
                .and_then(|panes| panes.remove(&group))
                .unwrap_or_default();
            pane.group = group;
            (
                std::mem::replace(&mut self.terms.term, pane),
                std::mem::replace(&mut self.ws.cwd, folder.to_path_buf()),
                self.terms.terminal_error.take(),
            )
        });
        let active = self.terms.term.active_tab_index();
        let tabs = self.terms.term.tab_count();
        let had_session = self.terms.term.session.is_some();
        self.fleet.agent_launch.background = true;
        let started = self.launch_agent_cli_with(id, None, Some(prompt));
        self.fleet.agent_launch.background = false;
        // A new tab was opened beside a live one: the one that was shown stays shown.
        if had_session && self.terms.term.tab_count() > tabs {
            self.terms.term.show_stashed_tab(active);
        }
        if let Some((pane, cwd, error)) = shown {
            let filled = std::mem::replace(&mut self.terms.term, pane);
            self.ws.cwd = cwd;
            self.terms.terminal_error = error;
            if filled.session.is_some() || !filled.tabs.is_empty() {
                self.terms
                    .parked_terminals
                    .workspaces
                    .entry(crate::persist::ws_key(folder))
                    .or_default()
                    .insert(group, filled);
            }
        }
        started
    }

    /// Apply finished detection and session scans, and watch a launched agent for a quick
    /// non-zero exit. Called from `tick`.
    pub(crate) fn poll_agent_launch(&mut self) -> bool {
        let mut changed = self.poll_agent_maintain();
        changed |= self.poll_agent_registry();
        if let Some(job) = self.fleet.agent_launch.detect_job.as_ref() {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(statuses) => {
                    self.fleet.agent_launch.detect_job = None;
                    self.fleet.agent_launch.detecting = false;
                    warm_agent_digests(&statuses);
                    for (id, status) in statuses {
                        if let Some(row) = self
                            .fleet
                            .agent_launch
                            .clis
                            .iter_mut()
                            .find(|row| row.id == id)
                        {
                            row.status = status;
                        }
                    }
                    changed = true;
                }
                JobPoll::Lost => {
                    self.fleet.agent_launch.detect_job = None;
                    self.fleet.agent_launch.detecting = false;
                    for row in &mut self.fleet.agent_launch.clis {
                        row.status = AgentCliStatus::Missing;
                    }
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.agent_cli_detection_failed",
                    ));
                    changed = true;
                }
            }
        }
        if let Some(job) = self.fleet.agent_launch.sessions_job.as_ref() {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(sessions) => {
                    self.fleet.agent_launch.sessions_job = None;
                    self.fleet.agent_launch.sessions = sessions;
                    self.fleet.agent_launch.sessions_loading = false;
                    changed = true;
                }
                JobPoll::Lost => {
                    self.fleet.agent_launch.sessions_job = None;
                    self.fleet.agent_launch.sessions_loading = false;
                    changed = true;
                }
            }
        }
        let sessions_tab =
            self.layout.inspector_open && self.inspector_tab() == crate::InspectorTab::Agents;
        if (self.fleet.agent_launch.catalog_open || sessions_tab)
            && self.fleet.agent_launch.sessions_job.is_none()
            && self.fleet.agent_launch.sessions_workspace.as_deref() != Some(self.ws.cwd.as_path())
        {
            self.refresh_agent_sessions();
            changed = true;
        }
        if self.poll_agent_track() {
            changed = true;
        }
        if self.poll_post_start() {
            changed = true;
        }
        if self.poll_agent_hibernation() {
            changed = true;
        }
        changed
    }

    fn poll_agent_track(&mut self) -> bool {
        let Some(track) = self.fleet.agent_launch.track.clone() else {
            return false;
        };
        if let Some(exit) = self.terminal_exit_info().cloned() {
            self.fleet.agent_launch.track = None;
            let failed = exit.code != 0 || exit.signal.is_some();
            if failed && track.started.elapsed() <= QUICK_FAILURE_WINDOW {
                let output = self.terminal_output_tail();
                let full_output = self.terminal_output_full();
                let summary = exit.describe();
                let observation = lumen_agents::failure::Observation {
                    exit_code: i32::try_from(exit.code).ok(),
                    signal: exit.signal.as_ref().map(|_| 1),
                    output: &full_output,
                    ..Default::default()
                };
                let classified = lumen_agents::failure::classify(
                    crate::agent_launch_detect::agent_spec(&track.agent_id),
                    lumen_agents::Platform::current(),
                    &observation,
                );
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.arg0_failed_summary",
                    &[
                        (
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(track.name))),
                        ),
                        (
                            "summary",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&summary)),
                        ),
                    ],
                ));
                self.fleet.agent_launch.failure = Some(AgentFailure {
                    agent_id: track.agent_id,
                    name: track.name,
                    summary,
                    command: track.command,
                    output,
                    kind: classified.kind,
                    actions: classified.actions,
                    full_output,
                });
                return true;
            }
            return false;
        }
        let current_pid = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.process_id());
        let missing = self.terms.term.session.is_none();
        let replaced = track.process_id.is_some() && current_pid != track.process_id;
        if missing || replaced {
            self.fleet.agent_launch.track = None;
            return true;
        }
        false
    }

    /// Last non-empty terminal output lines for the failure card.
    fn terminal_output_tail(&self) -> String {
        let Some((lines, ..)) = self.terminal_screen() else {
            return String::new();
        };
        let tail: Vec<&str> = lines
            .iter()
            .rev()
            .filter(|line| !line.trim().is_empty())
            .take(FAILURE_TAIL_LINES)
            .map(|line| line.trim_end())
            .collect();
        tail.into_iter().rev().collect::<Vec<_>>().join("\n")
    }

    /// Route keys while the catalog overlay is open: editing fields, Escape to close, Tab between
    /// fields. Returns false when the overlay is closed.
    pub(crate) fn agent_catalog_key(&mut self, key: &KeyInput) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        if let Some((id, field)) = self.fleet.agent_launch.editing.clone() {
            self.agent_edit_key(&id, field, key);
            return true;
        }
        if matches!(key, KeyInput::Escape) {
            self.close_agent_catalog();
        }
        true
    }

    fn agent_edit_key(&mut self, id: &str, field: AgentField, key: &KeyInput) {
        match key {
            KeyInput::Enter => {
                if self.fleet.agent_launch.edit_field.preedit().is_empty() {
                    self.commit_agent_edit();
                }
            }
            KeyInput::Escape => self.cancel_agent_edit(),
            KeyInput::Tab | KeyInput::BackTab
                if self.fleet.agent_launch.edit_field.preedit().is_empty()
                    && self.commit_agent_edit() =>
            {
                let at = AgentField::ALL
                    .iter()
                    .position(|candidate| *candidate == field)
                    .unwrap_or(0);
                let count = AgentField::ALL.len();
                let next = if matches!(key, KeyInput::Tab) {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                };
                self.begin_agent_edit(id, AgentField::ALL[next]);
            }
            _ => {
                edit_field_key(&mut self.fleet.agent_launch.edit_field, key);
            }
        }
    }

    /// Chords while the catalog overlay is open: paste into an edited field; everything else is
    /// swallowed so shortcuts do not act on the page behind the modal.
    pub(crate) fn agent_catalog_chord(&mut self, chord: Chord) -> bool {
        if !self.fleet.agent_launch.catalog_open {
            return false;
        }
        if self.fleet.agent_launch.editing.is_some() {
            let mods = chord.mods;
            match chord.key {
                ChordKey::Char('v') if mods.cmd => {
                    if let Some(text) = self.host.clipboard.text() {
                        let line: String = text
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        self.fleet.agent_launch.edit_field.insert(&line);
                    }
                    return true;
                }
                ChordKey::Backspace if mods.cmd => {
                    self.fleet.agent_launch.edit_field.set_text("");
                    return true;
                }
                ChordKey::Backspace if mods.alt => {
                    self.fleet.agent_launch.edit_field.delete_word_back();
                    return true;
                }
                ChordKey::Char('a') if mods.cmd => {
                    self.fleet.agent_launch.edit_field.select_all();
                    return true;
                }
                ChordKey::Char('c') if mods.cmd => {
                    if let Some(text) = self.fleet.agent_launch.edit_field.copy().map(str::to_owned)
                    {
                        self.clipboard_set(&text);
                    }
                    return true;
                }
                ChordKey::Char('x') if mods.cmd => {
                    if let Some(text) = self.fleet.agent_launch.edit_field.copy().map(str::to_owned)
                    {
                        self.clipboard_set(&text);
                        self.fleet.agent_launch.edit_field.cut();
                    }
                    return true;
                }
                ChordKey::Left | ChordKey::Right | ChordKey::Home | ChordKey::End => {
                    let shift = mods.shift;
                    let right = matches!(chord.key, ChordKey::Right | ChordKey::End);
                    let line = matches!(chord.key, ChordKey::Home | ChordKey::End);
                    match (mods.cmd, mods.alt, line, right) {
                        (true, _, _, true) => {
                            self.fleet.agent_launch.edit_field.move_line_end(shift)
                        }
                        (true, _, _, false) => {
                            self.fleet.agent_launch.edit_field.move_line_start(shift)
                        }
                        (_, true, _, true) => {
                            self.fleet.agent_launch.edit_field.move_word_right(shift)
                        }
                        (_, true, _, false) => {
                            self.fleet.agent_launch.edit_field.move_word_left(shift)
                        }
                        (_, _, _, true) => self.fleet.agent_launch.edit_field.move_right(shift),
                        (_, _, _, false) => self.fleet.agent_launch.edit_field.move_left(shift),
                    }
                    return true;
                }
                _ => {}
            }
        }
        true
    }

    /// Seed an installed agent for deterministic scenes (no CLI probe).
    pub(crate) fn seed_agent_cli(&mut self, id: &str, version: &str) {
        if let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        {
            row.status = AgentCliStatus::Installed {
                path: format!("/usr/local/bin/{id}"),
                version: Some(version.to_owned()),
            };
        }
    }

    /// Scenes about another part of the catalog list only the seeded agents.
    pub(crate) fn keep_installed_agent_clis(&mut self) {
        self.fleet
            .agent_launch
            .clis
            .retain(|cli| cli.status.installed());
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Replace the detection status of one agent (view/state tests without real CLIs).
    pub fn set_agent_cli_status_for_test(&mut self, id: &str, status: AgentCliStatus) {
        if let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        {
            row.status = status;
        }
    }

    /// Hand the list its sessions: scenes and tests never scan the account's home.
    pub(crate) fn set_agent_sessions_for_scene(&mut self, sessions: Vec<AgentSessionEntry>) {
        self.fleet.agent_launch.sessions = sessions;
        self.fleet.agent_launch.sessions_job = None;
        self.fleet.agent_launch.sessions_loading = false;
        self.fleet.agent_launch.sessions_workspace = Some(self.ws.cwd.clone());
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Point session discovery at a test home instead of the account's home.
    pub fn set_agent_sessions_home_for_test(&mut self, home: PathBuf) {
        self.fleet.agent_launch.sessions_home = Some(home);
    }

    #[cfg(test)]
    #[cfg(unix)]
    /// Backdate the active launch so a slow-exit failure path can be tested without sleeping.
    pub(crate) fn backdate_agent_launch_for_test(&mut self, age: Duration) {
        if let Some(track) = self.fleet.agent_launch.track.as_mut() {
            track.started = Instant::now() - age;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_parsing_accepts_pairs_and_rejects_malformed_lines() {
        let parsed = parse_env(" A=1\n\nB = two words \nC=").expect("valid env");
        assert_eq!(
            parsed,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), String::new()),
            ]
        );
        assert!(parse_env("NO_EQUALS").is_err());
        assert!(parse_env("1BAD=x").is_err());
        assert!(parse_env("BAD-NAME=x").is_err());
        assert!(parse_env("X=bad\0value").is_err());
    }

    #[test]
    fn shell_metacharacters_stay_inside_single_argv_tokens() {
        let args = split_tokens("--flag $(touch pwned) 'a; rm -rf /' ;");
        assert_eq!(args, ["--flag", "$(touch", "pwned)", "a; rm -rf /", ";"]);
        assert_eq!(
            format_command("claude", &["a'; rm -rf /; echo '".into()]),
            "claude 'a'\\''; rm -rf /; echo '\\'''"
        );
    }
}
