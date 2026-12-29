//! Provider registry: model discovery, dispatch, retry, key rotation and fallback.

mod breaker;
mod recorder;
#[cfg(test)]
mod recorder_tests;
mod retry;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use lumen_common::admin_policy::AdminPolicy;
use lumen_common::secrets::Secret;

use crate::emit::{cancelled_message, is_cancelled};
use crate::http::{BODY_RECV_TIMEOUT, CONNECT_TIMEOUT, new_agent, streaming_agent};
use crate::native::Vault;
use crate::native::gate::{self, Gates, Watch};
use crate::types::{
    ChatEvent, ChatRequest, Effort, Failure, FailureCause, ModelSpec, ProviderError,
};
use crate::{
    anthropic, claude, codex, config, discovery, gemini, native, ollama, openai, openai_compat,
};

pub(crate) use self::retry::{
    FailureKind, classify_error, delay_before_retry, random_unit as retry_jitter, sleep_with_cancel,
};

/// First retry delay, from `LUMEN_PROVIDER_RETRY_BASE_MS` or the default.
pub(crate) fn retry_base_ms() -> u64 {
    parse_retry_base_ms(
        lumen_common::proc::login_env::var("LUMEN_PROVIDER_RETRY_BASE_MS")
            .ok()
            .as_deref(),
    )
}

use self::retry::{DEFAULT_MAX_ATTEMPTS_PER_PAIR, RetryPlan, parse_retry_base_ms, random_unit};

fn env_base(name: &str) -> Option<String> {
    lumen_common::proc::login_env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn allowed_cli(provider: &str, path: &Option<PathBuf>) -> Option<PathBuf> {
    let allowed = lumen_common::admin_policy::current()
        .check_provider(provider)
        .is_ok();
    path.clone().filter(|_| allowed)
}

struct EmitState<'a> {
    emit: &'a mut dyn FnMut(ChatEvent),
    output_emitted: bool,
    buffered_error: Option<Failure>,
    pricing: crate::model_table::ModelPricing,
}

impl EmitState<'_> {
    fn handle(&mut self, event: ChatEvent) {
        match event {
            ChatEvent::Error(message) => {
                // Keep the most recent failure, but never let a stale-credential 401/403 from a
                // rotated key mask the real cause (a 500 from the next key).
                let keep_old = self.buffered_error.as_ref().is_some_and(|old| {
                    old.cause != FailureCause::Auth && message.cause == FailureCause::Auth
                });
                if !keep_old {
                    self.buffered_error = Some(message);
                }
            }
            event @ (ChatEvent::Delta(_)
            | ChatEvent::Thought(_)
            | ChatEvent::Tool(_)
            | ChatEvent::Done { .. }) => {
                self.output_emitted = true;
                (self.emit)(event);
            }
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } if cost_usd <= 0.0 && self.pricing.is_priced() => {
                let cost_usd =
                    self.pricing
                        .cost_usd(input_tokens, cached_input_tokens, output_tokens);
                (self.emit)(ChatEvent::Usage {
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cost_usd,
                });
            }
            other => (self.emit)(other),
        }
    }
}

pub struct ProviderRegistry {
    models: Vec<ModelSpec>,
    opengateway_keys: Vec<Secret>,
    opengateway_bases: Vec<String>,
    anthropic_keys: Vec<Secret>,
    anthropic_base: String,
    gemini_keys: Vec<Secret>,
    gemini_base: String,
    openai: openai_compat::Endpoint,
    ollama_base: String,
    codex_path: Option<PathBuf>,
    claude_path: Option<PathBuf>,
    /// Where the model catalog (CLI-reported models, typed ids) is kept.
    data_dir: PathBuf,
    /// Installed ACP agents (`acp-<id>` providers).
    acp_agents: Vec<crate::agentproto::catalog::ResolvedAgent>,
    agent: ureq::Agent,
    /// Separate agent for streamed answers: per-read idle timeout, no total body budget.
    stream_agent: ureq::Agent,
    /// Index of the key that last succeeded: later requests try it first, so a known-bad key
    /// is not retried at the head of every request.
    preferred_key: AtomicUsize,
    /// Keys the gateway rejected (401/403) in this session; later requests try them last, and a
    /// success clears the mark (the key may have been fixed).
    rejected_keys: Vec<AtomicBool>,
    /// First retry delay (`LUMEN_PROVIDER_RETRY_BASE_MS`, read once at discovery).
    retry_base_ms: u64,
    /// Skips a gateway base that keeps failing (see [`breaker`]).
    breaker: breaker::Breaker,
    /// Scripted providers registered on this registry.
    #[cfg(any(test, feature = "test-support"))]
    fakes: crate::fake::Fakes,
}

impl std::fmt::Debug for ProviderRegistry {
    /// Counts only: the gateway keys are secrets and never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRegistry")
            .field("models", &self.models.len())
            .field("opengateway_keys", &self.opengateway_keys.len())
            .field("opengateway_bases", &self.opengateway_bases)
            .field("anthropic_keys", &self.anthropic_keys.len())
            .field("gemini_keys", &self.gemini_keys.len())
            .field("codex", &self.codex_path.is_some())
            .field("claude", &self.claude_path.is_some())
            .field("retry_base_ms", &self.retry_base_ms)
            .finish_non_exhaustive()
    }
}

/// Built-in and user-configured ACP agents that are installed on this machine.
fn discover_acp_agents(data_dir: &Path) -> Vec<crate::agentproto::catalog::ResolvedAgent> {
    let custom = crate::agentproto::catalog::load_custom(data_dir);
    crate::agentproto::catalog::resolve(&custom, &|name| {
        let path = Path::new(name);
        if path.is_absolute() {
            path.is_file().then(|| path.to_path_buf())
        } else {
            config::find_on_path(name)
        }
    })
}

/// A turn that may not be joined again ends the agent kept from it.
fn stop_held(request: &ChatRequest) {
    let Some(slot) = &request.agent_session else {
        return;
    };
    if let Some(link) = slot.host().filter(|link| link.reattach) {
        link.host.stop(&link.key);
        slot.set_held(false);
    }
}

/// The agent's own default, then every model it listed in an earlier session.
fn acp_models(
    agent: &crate::agentproto::catalog::ResolvedAgent,
    catalog: &discovery::Catalog,
) -> Vec<ModelSpec> {
    let spec = |id: &str, label: String| ModelSpec {
        provider: agent.provider.clone(),
        provider_label: agent.label.clone(),
        id: id.to_string(),
        label,
        efforts: vec![Effort::Medium],
        available: true,
        note: String::new(),
        agentic: true,
    };
    let mut models = vec![spec("default", format!("{} (ACP)", agent.label))];
    models.extend(
        catalog
            .models(&agent.provider)
            .iter()
            .filter(|model| model.id != "default")
            .map(|model| spec(&model.id, format!("{} · {}", model.label, agent.label))),
    );
    models
}

/// A typed model id as a row of `provider`, shaped like the provider's other models.
fn custom_spec(like: &ModelSpec, id: &str) -> ModelSpec {
    ModelSpec {
        id: id.to_string(),
        label: id.to_string(),
        note: String::new(),
        available: true,
        ..like.clone()
    }
}

impl ProviderRegistry {
    /// Discover with the catalog of Lumen's data directory.
    pub fn discover() -> Self {
        Self::discover_in(&config::lumen_data_dir())
    }

    /// Discover what this machine offers. CLI model lists come from the catalog cached in
    /// `data_dir`; [`Self::refresh_catalog`] brings it up to date.
    pub fn discover_in(data_dir: &Path) -> Self {
        let catalog = discovery::load(data_dir);
        let agent = new_agent(|config| {
            config
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .timeout_recv_body(Some(BODY_RECV_TIMEOUT))
        });
        let keys = config::opengateway_keys();
        let bases = config::opengateway_bases();
        let has_key = !keys.is_empty();

        let mut models: Vec<ModelSpec> = Vec::new();
        let note = if has_key {
            String::new()
        } else {
            "OPENGATEWAY_API_KEY not found in environment or ~/.omp/agent/.env".to_string()
        };
        let mut opengateway_models: Vec<ModelSpec> = Vec::new();
        for (id, label) in config::opengateway_models() {
            opengateway_models.push(ModelSpec {
                provider: "opengateway".to_string(),
                provider_label: "OpenGateway".to_string(),
                id,
                label,
                efforts: Effort::for_provider("opengateway"),
                available: has_key,
                note: note.clone(),
                agentic: false,
            });
        }
        models.extend(opengateway_models.iter().cloned());
        models.extend(native::native_models(&opengateway_models));

        let codex_path = config::find_on_path("codex");
        models.extend(codex::models(
            &codex_path,
            catalog.models(codex::PROVIDER_ID),
        ));

        let claude_path = config::find_on_path("claude");
        models.extend(claude::models(
            &claude_path,
            catalog.models(claude::PROVIDER_ID),
        ));

        let acp_agents = discover_acp_agents(data_dir);
        models.extend(
            acp_agents
                .iter()
                .filter(|a| a.agent.is_some())
                .flat_map(|a| acp_models(a, &catalog)),
        );

        let ollama_base = config::ollama_base();
        let policy = lumen_common::admin_policy::current();
        if policy.check_provider("ollama").is_ok() && policy.check_base_url(&ollama_base).is_ok() {
            models.extend(ollama::models(&ollama_base));
        }
        models.extend(anthropic::models());
        models.extend(gemini::models());
        let openai = openai_compat::endpoint();
        models.extend(openai_compat::models(
            &openai,
            config::openai_models(),
            &catalog,
        ));

        // Ids the user typed keep their place in the list.
        for (provider, ids) in &catalog.custom {
            let Some(like) = models
                .iter()
                .find(|spec| &spec.provider == provider && spec.available)
                .cloned()
            else {
                continue;
            };
            models.extend(ids.iter().map(|id| custom_spec(&like, id)));
        }

        let mut deduped: Vec<ModelSpec> = Vec::with_capacity(models.len());
        for spec in models {
            if deduped
                .iter()
                .any(|existing| existing.provider == spec.provider && existing.id == spec.id)
            {
                continue;
            }
            deduped.push(spec);
        }

        let mut registry = Self {
            models: deduped,
            preferred_key: AtomicUsize::new(0),
            rejected_keys: keys.iter().map(|_| AtomicBool::new(false)).collect(),
            retry_base_ms: parse_retry_base_ms(
                lumen_common::proc::login_env::var("LUMEN_PROVIDER_RETRY_BASE_MS")
                    .ok()
                    .as_deref(),
            ),
            opengateway_keys: keys,
            opengateway_bases: bases,
            anthropic_keys: config::direct_api_keys("anthropic"),
            anthropic_base: config::direct_api_base("anthropic"),
            gemini_keys: config::direct_api_keys("gemini"),
            gemini_base: config::direct_api_base("gemini"),
            openai,
            ollama_base,
            codex_path,
            claude_path,
            data_dir: data_dir.to_path_buf(),
            acp_agents,
            agent,
            stream_agent: streaming_agent(),
            breaker: breaker::Breaker::default(),
            #[cfg(any(test, feature = "test-support"))]
            fakes: crate::fake::Fakes::default(),
        };
        registry.restrict(&lumen_common::admin_policy::current());
        registry
    }

    pub fn models(&self) -> &[ModelSpec] {
        &self.models
    }

    /// Register an in-process fake model for tests. Not compiled into release builds.
    #[cfg(any(test, feature = "test-support"))]
    pub fn add_fake_model(&mut self, spec: ModelSpec, responder: crate::FakeResponder) {
        let provider = spec.provider.clone();
        let model = spec.id.clone();
        if !self
            .models
            .iter()
            .any(|existing| existing.provider == provider && existing.id == model)
        {
            self.models.push(spec);
        }
        self.fakes.install(&provider, &model, responder);
    }

    /// Ask the installed CLIs and endpoints for their models and commands when the cached answer
    /// is stale. Blocks for seconds, so call it off the UI thread; `true` means discovering
    /// again would show something new.
    pub fn refresh_catalog(&self) -> bool {
        discovery::refresh(
            &self.data_dir,
            &discovery::Sources {
                claude: allowed_cli("claude-cli", &self.claude_path),
                codex: allowed_cli("codex-cli", &self.codex_path),
                openai: self.openai_for_discovery().then(|| {
                    (
                        self.openai.base.clone(),
                        self.openai
                            .keys
                            .first()
                            .map(|key| key.expose().to_owned())
                            .unwrap_or_default(),
                    )
                }),
            },
        )
    }

    /// Whether to ask the OpenAI-compatible endpoint for its models.
    fn openai_for_discovery(&self) -> bool {
        let policy = lumen_common::admin_policy::current();
        self.openai.connected()
            && policy.check_provider(openai_compat::PROVIDER_ID).is_ok()
            && policy.check_base_url(&self.openai.base).is_ok()
    }

    /// One row per connected provider, the shape a typed model id would take.
    #[must_use]
    pub fn custom_model_targets(&self, id: &str) -> Vec<ModelSpec> {
        if !discovery::is_model_id(id) {
            return Vec::new();
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for spec in &self.models {
            // `lumen-native` mirrors the gateway's ids, and ACP agents choose their own.
            if !spec.available
                || spec.provider == "lumen-native"
                || spec.provider.starts_with("acp-")
                || seen.contains(&spec.provider.as_str())
            {
                continue;
            }
            seen.push(&spec.provider);
            if self.find(&spec.provider, id).is_none() {
                out.push(custom_spec(spec, id));
            }
        }
        if self.openai.connected()
            && !seen.contains(&openai_compat::PROVIDER_ID)
            && let Some(spec) = openai_compat::models(
                &self.openai,
                Some(vec![(id.to_string(), id.to_string())]),
                &discovery::Catalog::default(),
            )
            .pop()
        {
            out.push(spec);
        }
        out
    }

    /// This registry plus the typed model `id` of `provider`, which is kept for later runs.
    /// `None` when the provider is not connected, the id is not a model id or it cannot be saved.
    #[must_use]
    pub fn with_custom_model(&self, provider: &str, id: &str) -> Option<Self> {
        let spec = self
            .custom_model_targets(id)
            .into_iter()
            .find(|spec| spec.provider == provider)?;
        discovery::add_custom(&self.data_dir, provider, id).ok()?;
        let mut models = self.models.clone();
        models.push(spec);
        Some(Self {
            models,
            opengateway_keys: self.opengateway_keys.clone(),
            opengateway_bases: self.opengateway_bases.clone(),
            anthropic_keys: self.anthropic_keys.clone(),
            anthropic_base: self.anthropic_base.clone(),
            gemini_keys: self.gemini_keys.clone(),
            gemini_base: self.gemini_base.clone(),
            openai: self.openai.clone(),
            ollama_base: self.ollama_base.clone(),
            codex_path: self.codex_path.clone(),
            claude_path: self.claude_path.clone(),
            data_dir: self.data_dir.clone(),
            acp_agents: self.acp_agents.clone(),
            agent: self.agent.clone(),
            stream_agent: self.stream_agent.clone(),
            preferred_key: AtomicUsize::new(self.preferred_key.load(Ordering::Relaxed)),
            rejected_keys: self
                .rejected_keys
                .iter()
                .map(|flag| AtomicBool::new(flag.load(Ordering::Relaxed)))
                .collect(),
            retry_base_ms: self.retry_base_ms,
            breaker: breaker::Breaker::default(),
            #[cfg(any(test, feature = "test-support"))]
            fakes: crate::fake::Fakes::default(),
        })
    }

    pub fn find(&self, provider: &str, model: &str) -> Option<&ModelSpec> {
        self.models
            .iter()
            .find(|spec| spec.provider == provider && spec.id == model)
    }

    pub fn default_model(&self) -> Option<&ModelSpec> {
        let usable = |spec: &&ModelSpec| spec.available;
        ["claude-cli", "codex-cli"]
            .iter()
            .find_map(|cli| {
                self.models
                    .iter()
                    .filter(usable)
                    .find(|spec| spec.provider == *cli)
            })
            .or_else(|| self.models.iter().find(|spec| usable(spec) && spec.agentic))
            .or_else(|| self.models.iter().find(usable))
    }

    /// Drop models a test does not want the machine it runs on to offer.
    #[cfg(any(test, feature = "test-support"))]
    pub fn retain_models(&mut self, keep: impl FnMut(&ModelSpec) -> bool) {
        self.models.retain(keep);
    }

    /// Every network endpoint Lumen can contact with the current configuration, with whether
    /// credentials for it are configured. SetPanesC43: shown in Settings > Privacy.
    #[must_use]
    pub fn network_endpoints(&self) -> Vec<(&'static str, String, bool)> {
        let mut out: Vec<(&'static str, String, bool)> = Vec::new();
        let gateway_active = !self.opengateway_keys.is_empty();
        for base in &self.opengateway_bases {
            out.push(("OpenGateway", base.clone(), gateway_active));
        }
        if !self.anthropic_keys.is_empty() {
            out.push(("Anthropic API", self.anthropic_base.clone(), true));
        }
        if !self.gemini_keys.is_empty() {
            out.push(("Gemini API", self.gemini_base.clone(), true));
        }
        if self.openai.connected() {
            out.push(("OpenAI-compatible API", self.openai.base.clone(), true));
        }
        out.push(("Ollama", self.ollama_base.clone(), true));
        if self.codex_path.is_some() {
            out.push(("Codex CLI", "local process (own account)".to_owned(), true));
        }
        if self.claude_path.is_some() {
            out.push(("Claude CLI", "local process (own account)".to_owned(), true));
        }
        for acp in self.acp_agents.iter().filter(|a| a.agent.is_some()) {
            out.push((
                "ACP agent",
                format!("{} ({})", acp.label, acp.command),
                true,
            ));
        }
        out
    }

    /// Endpoint and keys for dictation transcription through the active provider's
    /// configuration. An explicit endpoint overrides the provider default.
    pub fn transcription_target(
        &self,
        provider: &str,
        endpoint_override: &str,
    ) -> Result<crate::TranscriptionTarget, String> {
        crate::audio::resolve_target(
            provider,
            endpoint_override,
            &self.opengateway_bases,
            &self.opengateway_keys,
            &self.anthropic_keys,
            &self.gemini_keys,
        )
    }

    pub fn send(
        &self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<(), ProviderError> {
        self.send_inner(request, emit)
    }

    fn send_inner(
        &self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<(), ProviderError> {
        if is_cancelled(request) {
            emit(ChatEvent::Error(cancelled_message().into()));
            return Err(ProviderError::Cancelled);
        }
        // The one gate every turn passes: the chat, subagents' parent, bots, the CLI and IPC.
        let policy = lumen_common::admin_policy::current();
        if let Err(reason) = self.check_policy(&policy, request) {
            stop_held(request);
            emit(ChatEvent::Error(reason.clone().into()));
            return Err(ProviderError::Other(reason));
        }
        let screened;
        let request = if policy.restricts_tools() && crate::admin::is_agent_cli(&request.provider) {
            screened = crate::admin::screened(&policy, request);
            &screened
        } else {
            request
        };
        let Some(spec) = self.find(&request.provider, &request.model) else {
            let err = ProviderError::UnknownModel {
                provider: request.provider.clone(),
                model: request.model.clone(),
                reason: "model not found in registry".to_string(),
            };
            stop_held(request);
            emit(ChatEvent::Error(Failure::from(&err)));
            return Err(err);
        };
        if !spec.available {
            let reason = if spec.note.is_empty() {
                "model is unavailable".to_string()
            } else {
                spec.note.clone()
            };
            let err = ProviderError::UnknownModel {
                provider: request.provider.clone(),
                model: request.model.clone(),
                reason,
            };
            stop_held(request);
            emit(ChatEvent::Error(Failure::from(&err)));
            return Err(err);
        }

        let pricing = spec.model_info().pricing;
        // An agent CLI runs its own tools: the workspace's gates and the protected files are
        // applied around it. Claude Code also takes the gates through its hook protocol; the
        // others only show the calls they ask about.
        let gates = (crate::admin::is_agent_cli(&request.provider) && !request.side)
            .then(|| std::sync::Arc::new(Gates::load(&request.cwd, &request.extra_roots)));
        let screening;
        let request = match &gates {
            Some(gates) if gates.screens_calls() && request.provider != "claude-cli" => {
                screening = gate::screening(std::sync::Arc::clone(gates), request);
                &screening
            }
            _ => request,
        };
        let mut watch = gates.as_deref().map(Gates::watch);
        // A hosted turn may end in a later run: the protected files as they are now go with it.
        let hosted = request
            .agent_session
            .as_deref()
            .and_then(|slot| slot.host().map(|link| (slot, link.reattach)));
        if let Some((slot, false)) = hosted {
            slot.set_guard(watch.as_ref().and_then(Watch::export));
        }
        let mut guarded = |event: ChatEvent| {
            // Asked before the turn ends, while there is still a chat to ask in.
            if matches!(event, ChatEvent::Done { .. } | ChatEvent::Error(_))
                // An agent CLI is never handed a secret, so there is none to mask.
                && let Some(reverted) = watch.take().and_then(|fresh| {
                    // A turn joined again is judged against the files as they were when it began.
                    let began = match hosted {
                        Some((slot, true)) => slot.guard().and_then(|text| Watch::import(&text)),
                        _ => None,
                    };
                    began.unwrap_or(fresh).settle(
                        &request.provider,
                        None,
                        request.approval.as_ref(),
                        &Vault::default(),
                    )
                })
            {
                emit(ChatEvent::Status(reverted.note.trim().to_owned()));
            }
            emit(event);
        };
        let (result, buffered_error) = {
            let mut state = EmitState {
                emit: &mut guarded,
                output_emitted: false,
                buffered_error: None,
                pricing,
            };
            let result = self.dispatch(request, &mut state);
            (result, state.buffered_error.take())
        };

        let Err(err) = result else {
            return Ok(());
        };
        if is_cancelled(request) || matches!(err, ProviderError::Cancelled) {
            let message = buffered_error.unwrap_or_else(|| cancelled_message().into());
            guarded(ChatEvent::Error(message));
            return Err(ProviderError::Cancelled);
        }

        // Never answer from a model the person did not pick: show the error and let them choose.
        let message = buffered_error.unwrap_or_else(|| Failure::from(&err));
        guarded(ChatEvent::Error(message));
        Err(err)
    }

    /// Whether the administrator allows this turn: its provider, mode and endpoint.
    fn check_policy(&self, policy: &AdminPolicy, request: &ChatRequest) -> Result<(), String> {
        let provider = request.provider.as_str();
        policy.check_provider(provider)?;
        policy.check_mode(request.mode.as_str())?;
        let base = match provider {
            "opengateway" | "lumen-native" => {
                return self
                    .opengateway_bases
                    .iter()
                    .try_for_each(|base| policy.check_base_url(base));
            }
            "anthropic" => Some(self.anthropic_base.clone()),
            "gemini" => Some(self.gemini_base.clone()),
            "ollama" => Some(self.ollama_base.clone()),
            openai_compat::PROVIDER_ID => Some(self.openai.base.clone()),
            // The CLIs read these from the environment Lumen hands them.
            "claude-cli" => env_base("ANTHROPIC_BASE_URL"),
            "codex-cli" => env_base("OPENAI_BASE_URL"),
            _ => None,
        };
        base.map_or(Ok(()), |base| policy.check_base_url(&base))
    }

    /// Show what the administrator has blocked as unavailable, and never offer a blocked base.
    fn restrict(&mut self, policy: &AdminPolicy) {
        if !policy.is_managed() {
            return;
        }
        self.opengateway_bases
            .retain(|base| policy.check_base_url(base).is_ok());
        let bases = [
            ("anthropic", &self.anthropic_base),
            ("gemini", &self.gemini_base),
            ("ollama", &self.ollama_base),
            (openai_compat::PROVIDER_ID, &self.openai.base),
        ];
        let no_gateway = self.opengateway_bases.is_empty() && policy.restricts_base_urls();
        for spec in &mut self.models {
            let provider = spec.provider.as_str();
            let base = bases.iter().find(|(id, _)| *id == provider);
            let gateway = matches!(provider, "opengateway" | "lumen-native");
            if policy.check_provider(provider).is_err()
                || (gateway && no_gateway)
                || base.is_some_and(|(_, base)| policy.check_base_url(base).is_err())
            {
                spec.available = false;
                spec.note = "blocked by your administrator".to_string();
            }
        }
    }

    fn dispatch(
        &self,
        request: &ChatRequest,
        state: &mut EmitState<'_>,
    ) -> Result<(), ProviderError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(result) = self
            .fakes
            .dispatch(request, &mut |event| state.handle(event))
        {
            return result;
        }
        match request.provider.as_str() {
            "opengateway" => self.send_rotating(request, state, false),
            "lumen-native" => self.send_rotating(request, state, true),
            "codex-cli" => match &self.codex_path {
                Some(path) => {
                    let mut forward = |event| state.handle(event);
                    codex::send_codex(path, request, &mut forward)
                }
                None => Err(ProviderError::UnknownModel {
                    provider: request.provider.clone(),
                    model: request.model.clone(),
                    reason: "codex executable not found on PATH".to_string(),
                }),
            },
            "claude-cli" => match &self.claude_path {
                Some(path) => {
                    let mut forward = |event| state.handle(event);
                    claude::send_claude(path, request, &mut forward)
                }
                None => Err(ProviderError::UnknownModel {
                    provider: request.provider.clone(),
                    model: request.model.clone(),
                    reason: "claude executable not found on PATH".to_string(),
                }),
            },
            provider if provider.starts_with("acp-") => {
                match self
                    .acp_agents
                    .iter()
                    .find(|acp| acp.provider == provider)
                    .and_then(|acp| acp.agent.as_ref())
                {
                    Some(agent) => {
                        let mut forward = |event| state.handle(event);
                        crate::agentproto::acp::send_acp(agent, request, &mut forward)
                    }
                    None => Err(ProviderError::UnknownModel {
                        provider: request.provider.clone(),
                        model: request.model.clone(),
                        reason: "ACP agent executable not found".to_string(),
                    }),
                }
            }
            "ollama" => {
                let mut forward = |event| state.handle(event);
                ollama::send_ollama(&self.agent, &self.ollama_base, request, &mut forward)
            }
            openai_compat::PROVIDER_ID => self.send_openai(request, state),
            "anthropic" => {
                let Some(key) = self.anthropic_keys.first() else {
                    return Err(ProviderError::MissingKey("anthropic".to_string()));
                };
                let mut forward = |event| state.handle(event);
                anthropic::send_anthropic_at(
                    &self.stream_agent,
                    &self.anthropic_base,
                    key.expose(),
                    request,
                    &mut forward,
                )
            }
            "gemini" => {
                let Some(key) = self.gemini_keys.first() else {
                    return Err(ProviderError::MissingKey("gemini".to_string()));
                };
                let mut forward = |event| state.handle(event);
                gemini::send_gemini_at(
                    &self.stream_agent,
                    &self.gemini_base,
                    key.expose(),
                    request,
                    &mut forward,
                )
            }
            other => Err(ProviderError::UnsupportedProvider(other.to_string())),
        }
    }

    /// One turn against the OpenAI-compatible endpoint, through the agent loop. A rejected key
    /// moves to the next one; a model that refuses `reasoning_effort` is asked again without it.
    fn send_openai(
        &self,
        request: &ChatRequest,
        state: &mut EmitState<'_>,
    ) -> Result<(), ProviderError> {
        if !self.openai.connected() {
            return Err(ProviderError::MissingKey("openai".to_string()));
        }
        let keyless = [Secret::default()];
        let keys = if self.openai.keys.is_empty() {
            &keyless[..]
        } else {
            &self.openai.keys[..]
        };
        let mut request = request.clone();
        let mut key = 0;
        loop {
            let Some(secret) = keys.get(key) else {
                return Err(ProviderError::MissingKey("openai".to_string()));
            };
            state.buffered_error = None;
            let result = {
                let mut forward = |event| state.handle(event);
                native::send_native(
                    &self.stream_agent,
                    &self.openai.base,
                    secret.expose(),
                    &request,
                    &mut forward,
                )
            };
            let Err(err) = result else {
                return Ok(());
            };
            if matches!(err, ProviderError::Cancelled) || state.output_emitted {
                return Err(err);
            }
            if request.effort != Effort::Medium && err.to_string().contains("reasoning") {
                request.effort = Effort::Medium;
            } else if classify_error(&err) == FailureKind::Auth && key + 1 < keys.len() {
                key += 1;
            } else {
                return Err(err);
            }
        }
    }

    fn send_rotating(
        &self,
        request: &ChatRequest,
        state: &mut EmitState<'_>,
        native_mode: bool,
    ) -> Result<(), ProviderError> {
        if self.opengateway_keys.is_empty() {
            return Err(ProviderError::MissingKey("opengateway".to_string()));
        }
        let base_ms = self.retry_base_ms;
        let mut plan = RetryPlan::new(
            self.opengateway_keys.len(),
            self.opengateway_bases.len(),
            DEFAULT_MAX_ATTEMPTS_PER_PAIR,
        );
        for (key, rejected) in self.rejected_keys.iter().enumerate() {
            if rejected.load(Ordering::Relaxed) {
                plan.demote_key(key);
            }
        }
        plan.start_at_key(self.preferred_key.load(Ordering::Relaxed));
        let capacity = plan.total_capacity();
        let mut last_err: Option<ProviderError> = None;
        let mut retries: u32 = 0;

        while let Some((key_index, base_index)) = plan.next_target() {
            if is_cancelled(request) {
                return Err(ProviderError::Cancelled);
            }
            let (Some(key), Some(base)) = (
                self.opengateway_keys.get(key_index),
                self.opengateway_bases.get(base_index),
            ) else {
                break;
            };
            if let Err(wait) = self.breaker.allow(base, std::time::Instant::now()) {
                // The base has been failing: do not send it another request until its cooldown ends.
                last_err.get_or_insert_with(|| {
                    ProviderError::Other(format!(
                        "gateway {base} is failing repeatedly; paused for {}s before trying it again",
                        wait.as_secs() + 1
                    ))
                });
                if !plan.advance(key_index, base_index, FailureKind::Transient) {
                    break;
                }
                continue;
            }
            let result = {
                let mut forward = |event| state.handle(event);
                if native_mode {
                    let key = key.expose();
                    native::send_native(&self.stream_agent, base, key, request, &mut forward)
                } else {
                    let key = key.expose();
                    openai::send_opengateway(&self.stream_agent, base, key, request, &mut forward)
                }
            };
            match result {
                Ok(()) => {
                    self.breaker.record_success(base);
                    self.preferred_key.store(key_index, Ordering::Relaxed);
                    if let Some(flag) = self.rejected_keys.get(key_index) {
                        flag.store(false, Ordering::Relaxed);
                    }
                    return Ok(());
                }
                Err(err) => {
                    if matches!(err, ProviderError::Cancelled)
                        || is_cancelled(request)
                        || state.output_emitted
                    {
                        return Err(err);
                    }
                    let kind = classify_error(&err);
                    if kind == FailureKind::Transient {
                        self.breaker.record_failure(base, std::time::Instant::now());
                    }
                    let retry_after = err.retry_after();
                    if kind == FailureKind::Auth
                        && let Some(flag) = self.rejected_keys.get(key_index)
                    {
                        flag.store(true, Ordering::Relaxed);
                    }
                    // Report the cause, not the last credential tried: a stale-key 401 never
                    // replaces an earlier failure of another kind.
                    let masks_cause = kind == FailureKind::Auth
                        && last_err
                            .as_ref()
                            .is_some_and(|old| classify_error(old) != FailureKind::Auth);
                    if !masks_cause {
                        last_err = Some(err);
                    }
                    if !plan.advance(key_index, base_index, kind) {
                        break;
                    }
                    retries = retries.saturating_add(1);
                    let next_attempt = retries.saturating_add(1);
                    let status = if kind == FailureKind::Auth {
                        format!("Rotating credential; retrying ({next_attempt}/{capacity})…")
                    } else {
                        format!("Retrying ({next_attempt}/{capacity})…")
                    };
                    state.handle(ChatEvent::Status(status));
                    let delay = delay_before_retry(
                        retries.saturating_sub(1),
                        base_ms,
                        retry_after,
                        random_unit(),
                    );
                    if !delay.is_zero() && !sleep_with_cancel(delay, &request.cancel) {
                        return Err(ProviderError::Cancelled);
                    }
                }
            }
        }

        match last_err {
            Some(err) => Err(err),
            None => Err(ProviderError::MissingKey("opengateway".to_string())),
        }
    }
}
