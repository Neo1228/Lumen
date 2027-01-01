//! Provider, model, effort and permission, and what the providers report.

use std::sync::Arc;

use lumen_provider::Effort;
use lumen_provider::ProviderRegistry;
use lumen_provider::{HarnessMode, Permission};

use crate::agent_options;
use crate::model_catalog;
use crate::provider_headers;

/// Provider, model, effort and permission, and what the providers report.
pub(crate) struct ModelChoice {
    pub(crate) providers: Arc<ProviderRegistry>,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) effort: Effort,
    /// What agents may do without asking.
    pub(crate) permission: Permission,
    pub(crate) model_catalog: model_catalog::ModelCatalogState,
    pub(crate) agent_options: agent_options::AgentOptionsState,
    /// The login shell's answer this window last read keys and logins after
    /// (`lumen_common::proc::login_env::generation`).
    login_env_seen: u64,
    /// The model was chosen for the person, so a failed login probe may move it.
    pub(crate) model_auto: bool,
    /// The person picked the entry without tools; do not move it at the next start.
    pub(crate) chat_only_picked: bool,
    /// Last response headers from a provider turn (rate limit, retry, request id).
    pub(crate) provider_headers: provider_headers::ProviderHeadersState,
}

impl ModelChoice {
    pub(crate) fn new(providers: Arc<ProviderRegistry>, login_env_seen: u64) -> Self {
        Self {
            providers,
            provider: String::new(),
            model: String::new(),
            effort: Effort::High,
            permission: Permission::default(),
            model_catalog: model_catalog::ModelCatalogState::default(),
            agent_options: agent_options::AgentOptionsState::default(),
            login_env_seen,
            model_auto: false,
            chat_only_picked: false,
            provider_headers: provider_headers::ProviderHeadersState::default(),
        }
    }

    /// The mode a turn started now runs in.
    pub(crate) const fn mode(&self) -> HarnessMode {
        self.permission.mode()
    }

    /// True once per answer of the login shell (`login_env::generation`), recording it.
    pub(crate) fn login_env_changed(&mut self, generation: u64) -> bool {
        if generation == self.login_env_seen {
            return false;
        }
        self.login_env_seen = generation;
        true
    }

    #[cfg(test)]
    pub(crate) fn login_env_seen(&self) -> u64 {
        self.login_env_seen
    }

    /// Behave as if a newer answer had not been read yet.
    #[cfg(test)]
    pub(crate) fn forget_login_env(&mut self) {
        self.login_env_seen = self.login_env_seen.wrapping_sub(1);
    }
}
