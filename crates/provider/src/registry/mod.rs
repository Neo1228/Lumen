//! Provider registry: model discovery, dispatch, retry, key rotation and fallback.

mod breaker;
mod retry;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::emit::{cancelled_message, is_cancelled};
use crate::http::{BODY_RECV_TIMEOUT, CONNECT_TIMEOUT, new_agent, streaming_agent};
use crate::types::{ChatEvent, ChatRequest, Effort, ModelSpec, ProviderError};
use crate::{anthropic, claude, codex, config, gemini, native, ollama, openai};

use self::retry::{
    DEFAULT_MAX_ATTEMPTS_PER_PAIR, FailureKind, RetryPlan, classify_error, delay_before_retry,
    is_auth_message, parse_retry_base_ms, random_unit, sleep_with_cancel,
};

pub(crate) fn select_fallback<'a>(
    models: &'a [ModelSpec],
    provider: &str,
    model: &str,
) -> Option<&'a ModelSpec> {
    let usable =
        |spec: &&ModelSpec| spec.available && !(spec.provider == provider && spec.id == model);
    models
        .iter()
        .filter(usable)
        .find(|spec| spec.provider == provider)
        .or_else(|| models.iter().find(usable))
}

struct EmitState<'a> {
    emit: &'a mut dyn FnMut(ChatEvent),
    output_emitted: bool,
    buffered_error: Option<String>,
    pricing: crate::model_table::ModelPricing,
}

impl EmitState<'_> {
    fn handle(&mut self, event: ChatEvent) {
        match event {
            ChatEvent::Error(message) => {
                // Keep the most recent failure, but never let a stale-credential 401/403 from a
                // rotated key mask the real cause (a 500 from the next key).
                let keep_old = self
                    .buffered_error
                    .as_deref()
                    .is_some_and(|old| !is_auth_message(old) && is_auth_message(&message));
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
    opengateway_keys: Vec<String>,
    opengateway_bases: Vec<String>,
    anthropic_keys: Vec<String>,
    anthropic_base: String,
    gemini_keys: Vec<String>,
    gemini_base: String,
    codex_path: Option<PathBuf>,
    claude_path: Option<PathBuf>,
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
fn discover_acp_agents() -> Vec<crate::agentproto::catalog::ResolvedAgent> {
    let custom = crate::agentproto::catalog::load_custom(&config::lumen_data_dir());
    crate::agentproto::catalog::resolve(&custom, &|name| {
        let path = std::path::Path::new(name);
        if path.is_absolute() {
            path.is_file().then(|| path.to_path_buf())
        } else {
            config::find_on_path(name)
        }
    })
}

fn acp_model(agent: &crate::agentproto::catalog::ResolvedAgent) -> ModelSpec {
    ModelSpec {
        provider: agent.provider.clone(),
        provider_label: agent.label.clone(),
        id: "default".to_string(),
        label: format!("{} (ACP)", agent.label),
        efforts: vec![Effort::Medium],
        available: true,
        note: String::new(),
        agentic: true,
    }
}

impl ProviderRegistry {
    pub fn discover() -> Self {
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
        models.extend(codex::models(&codex_path));

        let claude_path = config::find_on_path("claude");
        models.extend(claude::models(&claude_path));

        let acp_agents = discover_acp_agents();
        models.extend(
            acp_agents
                .iter()
                .filter(|a| a.agent.is_some())
                .map(acp_model),
        );

        models.extend(ollama::models());
        models.extend(anthropic::models());
        models.extend(gemini::models());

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

        Self {
            models: deduped,
            preferred_key: AtomicUsize::new(0),
            rejected_keys: keys.iter().map(|_| AtomicBool::new(false)).collect(),
            retry_base_ms: parse_retry_base_ms(
                std::env::var("LUMEN_PROVIDER_RETRY_BASE_MS")
                    .ok()
                    .as_deref(),
            ),
            opengateway_keys: keys,
            opengateway_bases: bases,
            anthropic_keys: config::direct_api_keys("anthropic"),
            anthropic_base: config::direct_api_base("anthropic"),
            gemini_keys: config::direct_api_keys("gemini"),
            gemini_base: config::direct_api_base("gemini"),
            codex_path,
            claude_path,
            acp_agents,
            agent,
            stream_agent: streaming_agent(),
            breaker: breaker::Breaker::default(),
        }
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
        crate::fake::install(&provider, &model, responder);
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
        out.push(("Ollama (local)", "http://127.0.0.1:11434".to_owned(), true));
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
        self.send_inner(request, emit, true)
    }

    fn send_inner(
        &self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
        allow_fallback: bool,
    ) -> Result<(), ProviderError> {
        if is_cancelled(request) {
            emit(ChatEvent::Error(cancelled_message()));
            return Err(ProviderError::Cancelled);
        }
        let Some(spec) = self.find(&request.provider, &request.model) else {
            let err = ProviderError::UnknownModel {
                provider: request.provider.clone(),
                model: request.model.clone(),
                reason: "model not found in registry".to_string(),
            };
            emit(ChatEvent::Error(err.to_string()));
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
            emit(ChatEvent::Error(err.to_string()));
            return Err(err);
        }

        let pricing = spec.model_info().pricing;
        let (result, output_emitted, buffered_error) = {
            let mut state = EmitState {
                emit,
                output_emitted: false,
                buffered_error: None,
                pricing,
            };
            let result = self.dispatch(request, &mut state);
            (result, state.output_emitted, state.buffered_error.take())
        };

        let Err(err) = result else {
            return Ok(());
        };
        if is_cancelled(request) || matches!(err, ProviderError::Cancelled) {
            let message = buffered_error.unwrap_or_else(cancelled_message);
            emit(ChatEvent::Error(message));
            return Err(ProviderError::Cancelled);
        }

        let retryable_provider = matches!(
            request.provider.as_str(),
            "opengateway" | "lumen-native" | "anthropic" | "gemini"
        );
        if allow_fallback && retryable_provider && !output_emitted {
            let fallback = select_fallback(&self.models, &request.provider, &request.model)
                .map(|candidate| (candidate.provider.clone(), candidate.id.clone()));
            if let Some((provider, model)) = fallback {
                emit(ChatEvent::Status(format!(
                    "Primary failed; falling back to {provider}/{model}"
                )));
                let mut fallback_request = request.clone();
                fallback_request.provider = provider;
                fallback_request.model = model;
                return self.send_inner(&fallback_request, emit, false);
            }
        }

        let message = buffered_error.unwrap_or_else(|| err.to_string());
        emit(ChatEvent::Error(message));
        Err(err)
    }

    fn dispatch(
        &self,
        request: &ChatRequest,
        state: &mut EmitState<'_>,
    ) -> Result<(), ProviderError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(result) = crate::fake::dispatch(request, &mut |event| state.handle(event)) {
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
                ollama::send_ollama(&self.agent, request, &mut forward)
            }
            "anthropic" => {
                let Some(key) = self.anthropic_keys.first() else {
                    return Err(ProviderError::MissingKey("anthropic".to_string()));
                };
                let mut forward = |event| state.handle(event);
                anthropic::send_anthropic_at(
                    &self.stream_agent,
                    &self.anthropic_base,
                    key,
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
                    key,
                    request,
                    &mut forward,
                )
            }
            other => Err(ProviderError::UnsupportedProvider(other.to_string())),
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
                    native::send_native(&self.stream_agent, base, key, request, &mut forward)
                } else {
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
