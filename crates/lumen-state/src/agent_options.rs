//! The models and speed an ACP agent offers before a chat starts. Starting an agent is slow and
//! runs its program, so only the person's own action on that agent does it: opening its models
//! or choosing it. The answer is cached for a day, or until the program changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lumen_core::jobs::{Job, JobPoll};
use lumen_provider::{ACP_PREFIX, AgentCalls, ProviderRegistry};

use crate::State;

/// What a finished listing hands back.
struct Listing {
    /// The registry with the agent's models, when they changed.
    registry: Option<ProviderRegistry>,
    failed: bool,
}

#[derive(Default)]
pub(crate) struct AgentOptionsState {
    /// Agents being asked, by provider. A scene's placeholder has no job.
    jobs: BTreeMap<String, Option<Job<Listing>>>,
    /// Agents whose last listing failed.
    failed: BTreeSet<String>,
    /// The agents started for a listing or a rename, so that closing ends them.
    pub(crate) calls: AgentCalls,
    /// A scene's fast switch.
    scene_fast: Option<bool>,
}

/// The line the model picker shows about the agent's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentOptionsLine {
    Loading(String),
    Failed(String),
}

impl State {
    /// The person opened or chose `provider`: ask its agent what a session would offer, unless
    /// the cached answer still holds. What a plugin does is no act of the person.
    pub(crate) fn list_agent_options(&mut self, provider: &str) {
        if !provider.starts_with(ACP_PREFIX)
            || self.host.scene_fixed
            || self.ext.plugin_host.acting
            || self.models.agent_options.jobs.contains_key(provider)
        {
            return;
        }
        self.models.agent_options.failed.remove(provider);
        if !self.models.providers.agent_options_due(provider) {
            return;
        }
        let registry = Arc::clone(&self.models.providers);
        let data_dir = self.host.data_dir.clone();
        let asked = provider.to_owned();
        let chat = self.active_session().map(|session| session.id.as_str());
        let folder = self.turn_folder(chat.unwrap_or_default());
        let calls = self.models.agent_options.calls.clone();
        let job = Job::spawn(move || {
            let changed = registry.list_agent_options(&asked, &folder, &calls);
            Listing {
                registry: (changed == Some(true)).then(|| ProviderRegistry::discover_in(&data_dir)),
                failed: changed.is_none(),
            }
        });
        self.models
            .agent_options
            .jobs
            .insert(provider.to_owned(), Some(job));
    }

    /// The loading or failure line of the agent whose models the picker is about.
    #[must_use]
    pub fn agent_options_line(&self) -> Option<AgentOptionsLine> {
        let filter = self.transcript.chat_extras.provider_filter.as_deref();
        let provider = filter.unwrap_or(&self.models.provider);
        let label = || {
            self.models
                .providers
                .models()
                .iter()
                .find(|spec| spec.provider == provider)
                .map_or_else(|| provider.to_owned(), |spec| spec.provider_label.clone())
        };
        let state = &self.models.agent_options;
        if state.jobs.contains_key(provider) {
            Some(AgentOptionsLine::Loading(label()))
        } else {
            state
                .failed
                .contains(provider)
                .then(|| AgentOptionsLine::Failed(label()))
        }
    }

    /// The fast switch of the selected agent: `None` when it offers no speed option.
    #[must_use]
    pub fn fast_switch(&self) -> Option<bool> {
        self.models
            .agent_options
            .scene_fast
            .or_else(|| lumen_provider::fast_switch(&self.models.provider))
    }

    /// Run the selected agent fast, or not, from the next turn on.
    pub fn set_fast_switch(&mut self, fast: bool) {
        let provider = &self.models.provider;
        if let Err(err) = lumen_provider::set_fast_switch(&self.host.data_dir, provider, fast) {
            self.status = crate::status::StatusMessage::error(lumen_i18n::error_text::localize(
                &err.to_string(),
            ));
        }
    }

    /// The model picker with the fast switch and a list still loading, for the view suites.
    pub(crate) fn scene_agent_options(&mut self, loading: bool) {
        let state = &mut self.models.agent_options;
        state.scene_fast = Some(true);
        if loading {
            state.jobs.insert(self.models.provider.clone(), None);
        }
    }

    pub(crate) fn agent_options_pending(&self) -> bool {
        self.models.agent_options.jobs.values().any(Option::is_some)
    }

    /// Take in finished listings. `true` when the screen needs a redraw.
    pub(crate) fn poll_agent_options(&mut self) -> bool {
        let mut finished = Vec::new();
        for (provider, job) in &self.models.agent_options.jobs {
            match job.as_ref().map(Job::poll) {
                Some(JobPoll::Done(listing)) => finished.push((provider.clone(), Some(listing))),
                Some(JobPoll::Lost) => finished.push((provider.clone(), None)),
                Some(JobPoll::Pending) | None => {}
            }
        }
        let changed = !finished.is_empty();
        for (provider, listing) in finished {
            self.models.agent_options.jobs.remove(&provider);
            if listing.as_ref().is_none_or(|listing| listing.failed) {
                self.models.agent_options.failed.insert(provider);
            }
            if let Some(registry) = listing.and_then(|listing| listing.registry) {
                self.models.providers = Arc::new(registry);
                self.ensure_valid_model();
            }
        }
        changed
    }
}
