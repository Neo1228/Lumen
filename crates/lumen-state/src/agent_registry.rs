//! Browsing the public ACP registry from the agent catalog, and adding an agent from it.
//!
//! The list is read only when the user asks. A row shows the exact command before Add writes it
//! to `acp_agents.json`; the chat model list then offers the agent. The rules are in
//! `lumen_agents::registry`.

use std::path::PathBuf;
use std::sync::Arc;

use lumen_agents::registry::{self, Entry, Plan};
use lumen_core::jobs::{Job, JobPoll};
use lumen_provider::ProviderRegistry;

use crate::State;
use crate::i18n::Arg;
use crate::status::StatusMessage;

/// Whether a registry agent can be added here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryStatus {
    Available,
    /// Added at this version of the registry.
    Added,
    /// Added at an older version.
    Update,
    /// `npx` or `uvx` is missing.
    NeedsTool(&'static str),
    /// Offered as a download only; the program is not installed.
    NeedsInstall,
    Unsupported,
    /// The administrator does not allow it.
    Blocked(String),
}

/// One agent of the registry as the catalog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub license: String,
    pub link: Option<String>,
    /// The command Add would save; empty when it cannot be added.
    pub command: String,
    pub status: RegistryStatus,
}

type Found = Result<Vec<(Entry, Plan)>, String>;

pub(crate) struct RegistryState {
    pub(crate) url: String,
    job: Option<Job<Found>>,
    found: Option<Found>,
    rows: Vec<RegistryRow>,
    /// Test override of the `PATH` programs are looked for on.
    pub(crate) path_var: Option<String>,
}

impl Default for RegistryState {
    fn default() -> Self {
        Self {
            url: registry::REGISTRY_URL.to_owned(),
            job: None,
            found: None,
            rows: Vec::new(),
            path_var: None,
        }
    }
}

fn load(url: &str, path_var: Option<String>) -> Found {
    let path_var = path_var.map_or_else(
        || lumen_common::proc::login_env::var_os("PATH").unwrap_or_default(),
        std::ffi::OsString::from,
    );
    let find =
        |name: &str| -> Option<PathBuf> { lumen_common::proc::find_on_path(name, &path_var) };
    Ok(registry::fetch(url)?
        .into_iter()
        .map(|entry| {
            let plan = registry::plan(&entry, &find);
            (entry, plan)
        })
        .collect())
}

impl State {
    /// A registry fetch is running.
    pub fn agent_registry_loading(&self) -> bool {
        self.fleet.agent_launch.registry.job.is_some()
    }

    /// The registry was read (or the reading failed) since Lumen started.
    pub fn agent_registry_browsed(&self) -> bool {
        self.fleet.agent_launch.registry.found.is_some()
    }

    /// Why the registry could not be read.
    pub fn agent_registry_error(&self) -> Option<&str> {
        self.fleet
            .agent_launch
            .registry
            .found
            .as_ref()
            .and_then(|found| found.as_ref().err())
            .map(String::as_str)
    }

    pub fn agent_registry_rows(&self) -> &[RegistryRow] {
        &self.fleet.agent_launch.registry.rows
    }

    /// Read the registry off the UI thread.
    pub fn browse_agent_registry(&mut self) {
        let registry = &mut self.fleet.agent_launch.registry;
        if registry.job.is_some() {
            return;
        }
        let (url, path_var) = (registry.url.clone(), registry.path_var.clone());
        registry.job = Some(Job::spawn(move || load(&url, path_var)));
    }

    pub(crate) fn poll_agent_registry(&mut self) -> bool {
        let Some(job) = self.fleet.agent_launch.registry.job.as_ref() else {
            return false;
        };
        let found = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(found) => found,
            JobPoll::Lost => Err("the registry reader stopped".to_owned()),
        };
        self.fleet.agent_launch.registry.job = None;
        self.fleet.agent_launch.registry.found = Some(found);
        self.rebuild_registry_rows();
        true
    }

    pub(crate) fn rebuild_registry_rows(&mut self) {
        let added = registry::added(&self.host.data_dir);
        let policy = lumen_common::admin_policy::current();
        let Some(Ok(found)) = &self.fleet.agent_launch.registry.found else {
            self.fleet.agent_launch.registry.rows.clear();
            return;
        };
        self.fleet.agent_launch.registry.rows = found
            .iter()
            .map(|(entry, plan)| {
                let command = match plan {
                    Plan::Ready(launch) => launch.line(),
                    _ => String::new(),
                };
                let blocked = policy
                    .check_provider(&registry::provider_id(&entry.id))
                    .err();
                let status = match (added.get(&entry.id), blocked, plan) {
                    (_, Some(why), _) => RegistryStatus::Blocked(why),
                    (Some(version), None, Plan::Ready(_)) if *version != entry.version => {
                        RegistryStatus::Update
                    }
                    (Some(_), None, _) => RegistryStatus::Added,
                    (None, None, Plan::Ready(_)) => RegistryStatus::Available,
                    (None, None, Plan::NeedsTool(tool)) => RegistryStatus::NeedsTool(tool),
                    (None, None, Plan::NeedsInstall(_)) => RegistryStatus::NeedsInstall,
                    (None, None, Plan::Unsupported) => RegistryStatus::Unsupported,
                };
                RegistryRow {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    version: entry.version.clone(),
                    description: entry.description.clone(),
                    license: entry.license.clone(),
                    link: entry.link.clone(),
                    command,
                    status,
                }
            })
            .collect();
    }

    /// Scene seed: the catalog with the registry list in `document`, without reading the network.
    /// Only the installed agent keeps a row, so the picture is about the registry section.
    pub(crate) fn scene_agent_registry(&mut self, document: &str) {
        self.seed_agent_cli("claude", "2.1.0");
        self.keep_installed_agent_clis();
        self.seed_agent_registry(document);
    }

    /// Open the catalog with the registry list in `document` and the launcher rows as they are.
    fn seed_agent_registry(&mut self, document: &str) {
        let find = |name: &str| (name == "npx").then(|| PathBuf::from("npx"));
        let found = registry::parse(document).map(|entries| {
            entries
                .into_iter()
                .map(|entry| {
                    let plan = registry::plan(&entry, &find);
                    (entry, plan)
                })
                .collect()
        });
        self.fleet.agent_launch.catalog_open = true;
        self.fleet.agent_launch.registry.found = Some(found);
        self.rebuild_registry_rows();
    }

    /// The whole catalog, install cards included, with the registry list in `document`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_agent_registry_for_test(&mut self, document: &str) {
        self.seed_agent_registry(document);
    }

    /// Save the agent `id` of the registry, or move it to the registry's version.
    pub fn add_registry_agent(&mut self, id: &str) -> bool {
        let Some(Ok(found)) = &self.fleet.agent_launch.registry.found else {
            return false;
        };
        let Some((entry, Plan::Ready(launch))) = found.iter().find(|(entry, _)| entry.id == id)
        else {
            return false;
        };
        let name = entry.name.clone();
        match registry::add(&self.host.data_dir, entry, launch) {
            Ok(()) => {
                self.registry_changed("agents.registry.added_msg", &name);
                true
            }
            Err(why) => {
                self.status = StatusMessage::error(why);
                false
            }
        }
    }

    /// Remove an agent that was added from the registry.
    pub fn remove_registry_agent(&mut self, id: &str) -> bool {
        let name = self
            .fleet
            .agent_launch
            .registry
            .rows
            .iter()
            .find(|row| row.id == id)
            .map_or_else(|| id.to_owned(), |row| row.name.clone());
        match registry::remove(&self.host.data_dir, id) {
            Ok(()) => {
                self.registry_changed("agents.registry.removed_msg", &name);
                true
            }
            Err(why) => {
                self.status = StatusMessage::error(why);
                false
            }
        }
    }

    fn registry_changed(&mut self, message: &str, name: &str) {
        self.rebuild_registry_rows();
        self.models.providers = Arc::new(ProviderRegistry::discover_in(&self.host.data_dir));
        self.status =
            StatusMessage::info(crate::i18n::tr_args(message, &[("name", Arg::Str(name))]));
    }
}
