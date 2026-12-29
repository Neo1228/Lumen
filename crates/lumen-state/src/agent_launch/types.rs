//! Launcher rows, edit fields, failures and the state `State` holds for them.

use super::*;

/// The row, resolved executable and parsed environment a launch starts from.
pub(super) type LaunchTarget = (AgentCli, String, Vec<(String, String)>);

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
    pub spec: &'static AgentSpec,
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
    pub(super) fn from_spec(spec: &'static AgentSpec, prefs: Option<&AgentPrefs>) -> Self {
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

    pub(super) fn prefs(&self) -> AgentPrefs {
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
pub(super) struct AgentPrefs {
    /// Program (and leading arguments) to run instead of the detected one.
    pub(super) command: String,
    pub(super) args: String,
    pub(super) env: String,
    pub(super) prompt: String,
    pub(super) model: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct AgentCatalogFile {
    pub(super) agents: BTreeMap<String, AgentPrefs>,
}

#[derive(Clone, Debug)]
pub(super) struct LaunchRequest {
    pub(super) permission: Option<AgentPermission>,
    pub(super) agent_id: String,
    pub(super) model: Option<String>,
    pub(super) prompt: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct LaunchTrack {
    pub(super) agent_id: String,
    pub(super) name: String,
    pub(super) command: String,
    pub(super) started: Instant,
    pub(super) process_id: Option<u32>,
}

/// Catalog, detection, session scan, editing and failure state.
pub(crate) struct AgentLaunchState {
    pub(crate) data_dir: PathBuf,
    pub(crate) prefs: crate::pane_prefs::PanePrefs,
    pub(super) clis: Vec<AgentCli>,
    pub(crate) catalog_open: bool,
    pub(super) detect_job: Option<Job<Vec<(&'static str, AgentCliStatus)>>>,
    pub(crate) detecting: bool,
    pub(super) expanded: Option<String>,
    pub(super) editing: Option<(String, AgentField)>,
    pub(super) edit_field: TextField,
    pub(super) catalog_scroll: f32,
    pub(crate) list: crate::agent_session_list::SessionList,
    pub(super) sessions: Vec<AgentSessionEntry>,
    pub(super) sessions_loading: bool,
    pub(super) sessions_job: Option<Job<Vec<AgentSessionEntry>>>,
    pub(super) sessions_workspace: Option<PathBuf>,
    /// Test override for the home directory session files live under.
    pub(super) sessions_home: Option<PathBuf>,
    pub(super) track: Option<LaunchTrack>,
    pub(super) last_request: Option<LaunchRequest>,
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

pub(super) fn load_catalog_file(path: &Path) -> AgentCatalogFile {
    match crate::persist::read_capped_at(path, MAX_FILE_BYTES) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
            lumen_core::fsutil::preserve_corrupt(path);
            AgentCatalogFile::default()
        }),
        Err(_) => AgentCatalogFile::default(),
    }
}

/// The saved settings of `spec`; an id an earlier version saved (`cursor-agent`) still counts.
pub(super) fn saved_prefs<'a>(
    file: &'a AgentCatalogFile,
    spec: &AgentSpec,
) -> Option<&'a AgentPrefs> {
    file.agents.get(spec.id).or_else(|| {
        spec.legacy_ids
            .iter()
            .find_map(|legacy| file.agents.get(*legacy))
    })
}
